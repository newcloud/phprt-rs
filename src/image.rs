//! 最小运行镜像：从已安装树按 ELF 依赖正向选出文件，裁出同源 runtime base，
//! 写出可复现的 OCI image layout tar。不调用 docker / podman 构建。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io::{Cursor, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use flate2::Compression;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::layout;
use crate::recipe::ImageSpec;

pub struct Options<'a> {
    pub root: &'a Path,
    pub target: &'a str,
    pub version: &'a str,
    pub tree: &'a Path,
    pub recipe_dir: &'a Path,
    pub image: &'a ImageSpec,
    pub runtime_base: Option<&'a str>,
    /// 本次构建使用的 OCI 构建镜像 digest；宿主构建为空。
    pub build_image: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub load: bool,
}

pub struct Output {
    pub tag: String,
    pub dir: PathBuf,
    pub image_tar: PathBuf,
    pub manifest_path: PathBuf,
    pub files: usize,
    pub image_size: u64,
    pub loaded: bool,
}

pub fn build(options: Options<'_>) -> Result<Output> {
    if options.image.entrypoint.is_empty() {
        bail!("产品 recipe 的 image 声明缺少 entrypoint");
    }
    let tag = options
        .tag
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}:{}", options.target, options.version));
    validate_tag(&tag)?;
    let tree_name = format!("{}-{}", options.target, options.version);
    let tree_abs = format!("/opt/{tree_name}");
    let tree_rel = format!("opt/{tree_name}");

    let base = resolve_base(&options)?;
    let builder_root = builder_base_root(&options)?;
    let base_glibc = glibc_version(&base.root)
        .ok_or_else(|| anyhow!("运行 base（{}）缺少可用的 glibc / 动态加载器", base.label))?;
    let builder_glibc = glibc_version(&builder_root)
        .ok_or_else(|| anyhow!("构建环境缺少可用的 glibc / 动态加载器"))?;
    if base_glibc < builder_glibc {
        bail!(
            "运行 base 的 glibc {}.{} 比构建环境 {}.{} 旧；\
             产物在镜像里会报 GLIBC 版本缺失，换同源镜像或用 --runtime-base 指定不旧于构建环境的镜像",
            base_glibc.0,
            base_glibc.1,
            builder_glibc.0,
            builder_glibc.1
        );
    }

    let mut manifest = Manifest::new(
        &base.root,
        base.label.clone(),
        options.tree,
        tree_rel.clone(),
    );

    // 入口里落在安装树内的文件（PHP CLI 是 bin/php）。
    for arg in &options.image.entrypoint {
        let rendered = render_template(arg, &tree_abs, &format!("{tree_abs}/lib/php/extensions"));
        if let Some(rel) = rendered
            .strip_prefix(&format!("{tree_abs}/"))
            .filter(|rel| !rel.is_empty())
        {
            manifest.add_tree_rel(rel, Some("entrypoint"))?;
        }
    }
    let first = render_template(
        &options.image.entrypoint[0],
        &tree_abs,
        &format!("{tree_abs}/lib/php/extensions"),
    );
    if first.starts_with(&format!("{tree_abs}/")) {
        let rel = &first[tree_abs.len() + 1..];
        if !manifest
            .tree_entries
            .contains_key(&format!("{tree_rel}/{rel}"))
        {
            bail!("入口 {first} 不在安装树里；先完成 install");
        }
    }

    // 安装树的 etc/ 是配置与证书的固定落点，整棵保留（不含开发工具）。
    let etc = options.tree.join("etc");
    if etc.is_dir() {
        let mut files = Vec::new();
        collect_files(&etc, &mut files)?;
        files.sort();
        for path in files {
            let rel = path
                .strip_prefix(options.tree)
                .context("etc 文件不在安装树内")?;
            let rel = rel.to_string_lossy().replace('\\', "/");
            manifest.add_tree_rel(&rel, None)?;
        }
    }

    let extension_dir = resolve_extension_dir(options.tree, &tree_abs);

    // image.config：只改镜像内的文件，不写回宿主安装树。
    for (dest, source) in &options.image.config {
        let path = options.recipe_dir.join(source);
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("读不到镜像配置覆盖文件 {}", path.display()))?;
        let rendered = render_template(&raw, &tree_abs, &extension_dir);
        let del = dest.trim_start_matches('/');
        let image_path = format!("{tree_rel}/{del}");
        manifest.tree_entries.insert(
            image_path,
            Entry {
                kind: EntryKind::File,
                content: Some(Content::Bytes(rendered.into_bytes())),
                mode: 0o644,
                source: "config",
                needed_by: BTreeSet::new(),
            },
        );
    }

    // 解析 etc 下 ini 里的 extension= / zend_extension=，把对应 .so 加入清单。
    manifest.add_ini_extensions(options.tree)?;

    // 必要的 /etc 文件和 /tmp。
    manifest.ensure_generated_file("etc/passwd", b"root:x:0:0:root:/root:/sbin/nologin\n")?;
    manifest.ensure_generated_file("etc/group", b"root:x:0:\n")?;

    manifest.resolve_dependencies()?;

    let files: Vec<ManifestFile> = manifest.manifest_files()?;
    let (base_tar, base_diff) = build_layer(&manifest.base_entries, &[])?;
    let (tree_tar, tree_diff) = build_layer(&manifest.tree_entries, &[("tmp", 0o1777)])?;
    let base_gz = gzip_layer(&base_tar)?;
    let tree_gz = gzip_layer(&tree_tar)?;
    let base_gz_len = base_gz.len() as u64;
    let tree_gz_len = tree_gz.len() as u64;
    let base_digest = sha256_digest(&base_gz);
    let tree_digest = sha256_digest(&tree_gz);

    let arch = oci_arch();
    let mut env: Vec<String> = options
        .image
        .env
        .iter()
        .map(|(key, value)| {
            format!(
                "{key}={}",
                render_template(value, &tree_abs, &extension_dir)
            )
        })
        .collect();
    env.sort();
    let entrypoint: Vec<String> = options
        .image
        .entrypoint
        .iter()
        .map(|arg| render_template(arg, &tree_abs, &extension_dir))
        .collect();

    let config = serde_json::json!({
        "created": "1970-01-01T00:00:00Z",
        "architecture": arch,
        "os": "linux",
        "config": {
            "Env": env,
            "Entrypoint": entrypoint,
            "WorkingDir": if options.image.workdir.is_empty() { "/" } else { options.image.workdir.as_str() },
            "Labels": {
                "org.phprt.product": options.target,
                "org.phprt.version": options.version,
            }
        },
        "rootfs": {
            "type": "layers",
            "diff_ids": [base_diff.clone(), tree_diff.clone()],
        },
        "history": [
            {"created": "1970-01-01T00:00:00Z", "created_by": "phprt base"},
            {"created": "1970-01-01T00:00:00Z", "created_by": "phprt tree"},
        ]
    });
    let config_bytes = serde_json::to_vec(&config)?;
    let manifest_blob = serde_json::json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": {
            "mediaType": "application/vnd.oci.image.config.v1+json",
            "digest": sha256_digest(&config_bytes),
            "size": config_bytes.len(),
        },
        "layers": [
            {
                "mediaType": "application/vnd.oci.image.layer.v1.tar+gzip",
                "digest": base_digest.clone(),
                "size": base_gz_len,
            },
            {
                "mediaType": "application/vnd.oci.image.layer.v1.tar+gzip",
                "digest": tree_digest.clone(),
                "size": tree_gz_len,
            }
        ]
    });
    let manifest_bytes = serde_json::to_vec(&manifest_blob)?;
    let manifest_digest = sha256_digest(&manifest_bytes);
    let index = serde_json::json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.index.v1+json",
        "manifests": [
            {
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "digest": manifest_digest,
                "size": manifest_bytes.len(),
                "annotations": {
                    "org.opencontainers.image.ref.name": tag,
                },
                "platform": {"architecture": arch, "os": "linux"}
            }
        ]
    });
    let index_bytes = serde_json::to_vec(&index)?;
    let layout_bytes = b"{\"imageLayoutVersion\":\"1.0.0\"}\n".to_vec();

    let image_tar_bytes = build_oci_tar(&[
        ("oci-layout".to_owned(), layout_bytes),
        ("index.json".to_owned(), index_bytes),
        (
            format!("blobs/sha256/{}", digest_hex(&config_bytes)),
            config_bytes,
        ),
        (
            format!("blobs/sha256/{}", digest_hex(&manifest_bytes)),
            manifest_bytes,
        ),
        (format!("blobs/sha256/{}", digest_hex(&base_gz)), base_gz),
        (format!("blobs/sha256/{}", digest_hex(&tree_gz)), tree_gz),
    ])?;

    let dir_name = dir_name_for_tag(&tag);
    let dir = layout::images_dir(options.root).join(&dir_name);
    fs::create_dir_all(&dir).with_context(|| format!("创建 {}", dir.display()))?;
    let image_tar = dir.join("image.tar");
    fs::write(&image_tar, &image_tar_bytes)
        .with_context(|| format!("写入 {}", image_tar.display()))?;
    let manifest_out = ManifestOut {
        tag: tag.clone(),
        tree: tree_abs.clone(),
        base: base.label.clone(),
        entrypoint,
        env,
        workdir: if options.image.workdir.is_empty() {
            "/".to_owned()
        } else {
            options.image.workdir.clone()
        },
        files,
        layers: vec![
            ManifestLayer {
                digest: base_digest,
                diff_id: base_diff,
                size: base_gz_len,
            },
            ManifestLayer {
                digest: tree_digest,
                diff_id: tree_diff,
                size: tree_gz_len,
            },
        ],
    };
    let manifest_path = dir.join("manifest.json");
    let manifest_body = serde_json::to_vec_pretty(&manifest_out)?;
    fs::write(&manifest_path, manifest_body)
        .with_context(|| format!("写入 {}", manifest_path.display()))?;

    let loaded = if options.load {
        load_image(&image_tar)?
    } else {
        false
    };

    Ok(Output {
        tag,
        dir,
        image_tar,
        manifest_path,
        files: manifest_out.files.len(),
        image_size: image_tar_bytes.len() as u64,
        loaded,
    })
}

fn validate_tag(tag: &str) -> Result<()> {
    if tag.is_empty() {
        bail!("--tag 不能为空");
    }
    if tag.len() > 255 {
        bail!("--tag 太长（最多 255 个字符）：{tag}");
    }
    if tag.starts_with('/') || tag.ends_with('/') || tag.contains("//") {
        bail!("--tag 的路径分隔符不合法：{tag}");
    }
    if !tag
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':'))
    {
        bail!("--tag {tag} 含非法字符；只允许字母、数字和 . _ - / :");
    }
    Ok(())
}

fn dir_name_for_tag(tag: &str) -> String {
    tag.replace(['/', ':'], "-")
}

fn oci_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

fn render_template(text: &str, tree: &str, extension_dir: &str) -> String {
    text.replace("{tree}", tree)
        .replace("{extension_dir}", extension_dir)
}

fn resolve_extension_dir(tree: &Path, tree_abs: &str) -> String {
    let root = tree.join("lib/php/extensions");
    if let Ok(entries) = fs::read_dir(&root) {
        let mut dirs: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        dirs.sort();
        if let Some(first) = dirs.first() {
            return format!("{tree_abs}/lib/php/extensions/{first}");
        }
    }
    format!("{tree_abs}/lib/php/extensions")
}

struct BaseRoot {
    root: PathBuf,
    label: String,
}
const BASE_LIB_DIRS: [&str; 6] = [
    "lib64",
    "usr/lib64",
    "lib/x86_64-linux-gnu",
    "usr/lib/x86_64-linux-gnu",
    "lib",
    "usr/lib",
];

fn resolve_base(options: &Options<'_>) -> Result<BaseRoot> {
    if let Some(query) = options.runtime_base {
        let query = query.trim();
        if query.is_empty() {
            bail!("--runtime-base 不能为空");
        }
        if query == "scratch" {
            bail!("--runtime-base scratch 没有 glibc，不能运行动态链接的 GNU/Linux 产物");
        }
        return cached_image_rootfs(query);
    }
    if let Some(digest) = options.build_image {
        return cached_image_rootfs(digest);
    }
    Ok(BaseRoot {
        root: PathBuf::from("/"),
        label: "host".to_owned(),
    })
}

fn builder_base_root(options: &Options<'_>) -> Result<PathBuf> {
    if let Some(digest) = options.build_image {
        return Ok(cached_image_rootfs(digest)?.root);
    }
    Ok(PathBuf::from("/"))
}

fn cached_image_rootfs(query: &str) -> Result<BaseRoot> {
    let store = phprt_buildimages::Store::open()
        .context("打开构建镜像缓存目录失败（运行 base 从缓存裁剪）")?;
    let image = store.resolve(query).with_context(|| {
        format!("运行 base 镜像不在本地缓存：{query}；先执行 phprt buildimages add {query}")
    })?;
    let rootfs = image.rootfs();
    if !rootfs.is_dir() {
        bail!(
            "运行 base 镜像缓存不完整（缺 rootfs）：{}；先执行 phprt buildimages add {query}",
            rootfs.display()
        );
    }
    Ok(BaseRoot {
        root: rootfs,
        label: image.digest,
    })
}

fn glibc_version(root: &Path) -> Option<(u32, u32)> {
    let lookup = BaseLookup::new(root);
    let candidates = [
        "lib64/ld-linux-x86-64.so.2",
        "lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
        "lib/ld-linux-aarch64.so.1",
    ];
    for candidate in candidates {
        let Some(found) = lookup.lookup(candidate) else {
            continue;
        };
        if !found.is_file {
            continue;
        }
        let Ok(output) = Command::new(&found.host_path).arg("--version").output() else {
            continue;
        };
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        if text.is_empty() {
            text = String::from_utf8_lossy(&output.stderr).into_owned();
        }
        let first = text.lines().next().unwrap_or("");
        for token in first.split_whitespace() {
            let token = token.trim_end_matches(['.', ',']);
            let mut parts = token.split('.');
            let (Some(major), Some(minor), None) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if let (Ok(major), Ok(minor)) = (major.parse(), minor.parse()) {
                return Some((major, minor));
            }
        }
    }
    None
}

struct BaseFound {
    image_path: String,
    host_path: PathBuf,
    is_file: bool,
    symlinks: Vec<(String, String)>,
}

struct BaseLookup {
    root: PathBuf,
}

impl BaseLookup {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    fn lookup(&self, image_path: &str) -> Option<BaseFound> {
        let mut cur: Vec<String> = Vec::new();
        let mut pending: VecDeque<String> = VecDeque::new();
        let trimmed = image_path.trim_start_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        for comp in Path::new(trimmed).components() {
            match comp {
                Component::Normal(name) => pending.push_back(name.to_string_lossy().into_owned()),
                Component::ParentDir => pending.push_back("..".to_owned()),
                Component::CurDir => {}
                Component::RootDir | Component::Prefix(_) => return None,
            }
        }
        let mut symlinks = Vec::new();
        let mut steps = 0usize;
        while let Some(comp) = pending.pop_front() {
            steps += 1;
            if steps > 512 {
                return None;
            }
            if comp == "." || comp.is_empty() {
                continue;
            }
            if comp == ".." {
                cur.pop();
                continue;
            }
            cur.push(comp);
            let host = join_rel(&self.root, &cur);
            let meta = fs::symlink_metadata(&host).ok()?;
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&host).ok()?;
                let target_text = target.to_string_lossy().into_owned();
                let symlink_path = cur.join("/");
                if !symlinks.iter().any(|(path, _)| path == &symlink_path) {
                    symlinks.push((symlink_path, target_text));
                }
                cur.pop();
                if target.is_absolute() {
                    cur.clear();
                } else {
                    // relative link: target is relative to the symlink's parent
                }
                let mut target_parts = Vec::new();
                for part in target.components() {
                    match part {
                        Component::Normal(name) => {
                            target_parts.push(name.to_string_lossy().into_owned())
                        }
                        Component::ParentDir => target_parts.push("..".to_owned()),
                        Component::CurDir => {}
                        Component::RootDir | Component::Prefix(_) => {}
                    }
                }
                for part in target_parts.into_iter().rev() {
                    pending.push_front(part);
                }
                continue;
            }
            if pending.is_empty() {
                return Some(BaseFound {
                    image_path: cur.join("/"),
                    host_path: host,
                    is_file: meta.is_file(),
                    symlinks,
                });
            }
            if !meta.is_dir() {
                return None;
            }
        }
        None
    }
}

fn join_rel(root: &Path, parts: &[String]) -> PathBuf {
    let mut path = root.to_path_buf();
    for part in parts {
        path.push(part);
    }
    path
}

fn normalize_image_path(path: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            other => out.push(other),
        }
    }
    (!out.is_empty()).then(|| out.join("/"))
}

#[derive(Clone)]
enum EntryKind {
    File,
    Symlink(String),
}

#[derive(Clone)]
enum Content {
    Host(PathBuf),
    Bytes(Vec<u8>),
}

#[derive(Clone)]
struct Entry {
    kind: EntryKind,
    content: Option<Content>,
    mode: u32,
    source: &'static str,
    needed_by: BTreeSet<String>,
}

struct Manifest {
    base_lookup: BaseLookup,
    base_label: String,
    tree_root: PathBuf,
    tree_rel: String,
    base_entries: BTreeMap<String, Entry>,
    tree_entries: BTreeMap<String, Entry>,
    queue: VecDeque<(String, bool)>,
    processed: BTreeSet<String>,
}

impl Manifest {
    fn new(base_root: &Path, base_label: String, tree_root: &Path, tree_rel: String) -> Self {
        Self {
            base_lookup: BaseLookup::new(base_root),
            base_label,
            tree_root: tree_root.to_path_buf(),
            tree_rel,
            base_entries: BTreeMap::new(),
            tree_entries: BTreeMap::new(),
            queue: VecDeque::new(),
            processed: BTreeSet::new(),
        }
    }

    fn add_tree_rel(&mut self, rel: &str, needed_by: Option<&str>) -> Result<()> {
        self.add_tree_rel_inner(rel, needed_by, 0)
    }

    fn add_tree_rel_inner(
        &mut self,
        rel: &str,
        needed_by: Option<&str>,
        depth: usize,
    ) -> Result<()> {
        if depth > 32 {
            bail!("安装树里的符号链接层级过深：{rel}");
        }
        let rel =
            normalize_image_path(rel).ok_or_else(|| anyhow!("安装树内路径为空或越界：{rel:?}"))?;
        let host = join_rel(
            &self.tree_root,
            &rel.split('/').map(str::to_owned).collect::<Vec<_>>(),
        );
        let meta = fs::symlink_metadata(&host)
            .with_context(|| format!("安装树缺少文件 {rel}（{}）", host.display()))?;
        let image_path = format!("{}/{rel}", self.tree_rel);
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&host)?;
            self.tree_entries
                .entry(image_path.clone())
                .or_insert_with(|| Entry {
                    kind: EntryKind::Symlink(target.to_string_lossy().into_owned()),
                    content: None,
                    mode: 0o777,
                    source: "tree",
                    needed_by: BTreeSet::new(),
                });
            if let Some(by) = needed_by
                && let Some(entry) = self.tree_entries.get_mut(&image_path)
            {
                entry.needed_by.insert(by.to_owned());
            }
            // 安装树里的符号链接（如 libffi.so.8 -> libffi.so.8.5.3）要连同目标
            // 文件一起进镜像；目标是相对链接，按所在目录解析后递归加入。
            let parent = Path::new(&rel).parent().unwrap_or(Path::new(""));
            let target_rel = if target.is_absolute() {
                target
                    .strip_prefix("/")
                    .ok()
                    .map(|path| path.to_string_lossy().replace('\\', "/"))
            } else if parent.as_os_str().is_empty() {
                Some(target.to_string_lossy().replace('\\', "/"))
            } else {
                Some(format!(
                    "{}/{}",
                    parent.to_string_lossy().replace('\\', "/"),
                    target.to_string_lossy().replace('\\', "/")
                ))
            };
            let Some(target_rel) = target_rel else {
                return Ok(());
            };
            let Some(target_rel) = normalize_image_path(&target_rel) else {
                return Ok(());
            };
            if self.tree_root.join(&target_rel).exists() {
                self.add_tree_rel_inner(&target_rel, needed_by, depth + 1)?;
            }
            return Ok(());
        }
        if !meta.is_file() {
            bail!("安装树里的 {rel} 不是普通文件，不能直接放进运行镜像");
        }
        let mode = file_mode(&meta);
        let inserted = if let Some(entry) = self.tree_entries.get_mut(&image_path) {
            if let Some(by) = needed_by {
                entry.needed_by.insert(by.to_owned());
            }
            false
        } else {
            let mut needed = BTreeSet::new();
            if let Some(by) = needed_by {
                needed.insert(by.to_owned());
            }
            self.tree_entries.insert(
                image_path.clone(),
                Entry {
                    kind: EntryKind::File,
                    content: Some(Content::Host(host)),
                    mode,
                    source: "tree",
                    needed_by: needed,
                },
            );
            true
        };
        if inserted {
            self.queue.push_back((image_path, true));
        }
        Ok(())
    }

    fn ensure_generated_file(&mut self, rel: &str, bytes: &[u8]) -> Result<()> {
        let image_path = format!("{}/{rel}", self.tree_rel);
        if self.tree_entries.contains_key(&image_path) {
            return Ok(());
        }
        self.tree_entries.insert(
            image_path,
            Entry {
                kind: EntryKind::File,
                content: Some(Content::Bytes(bytes.to_vec())),
                mode: 0o644,
                source: "generated",
                needed_by: BTreeSet::new(),
            },
        );
        Ok(())
    }

    fn add_ini_extensions(&mut self, tree: &Path) -> Result<()> {
        let ini_texts: Vec<(String, String)> = self
            .tree_entries
            .iter()
            .filter_map(|(image_path, entry)| {
                if !image_path.starts_with(&format!("{}/etc/", self.tree_rel))
                    || !image_path.ends_with(".ini")
                {
                    return None;
                }
                let content = entry.content.as_ref()?;
                let bytes = match content {
                    Content::Host(path) => fs::read(path).ok()?,
                    Content::Bytes(bytes) => bytes.clone(),
                };
                Some((
                    image_path.clone(),
                    String::from_utf8_lossy(&bytes).into_owned(),
                ))
            })
            .collect();
        if ini_texts.is_empty() {
            return Ok(());
        }
        let mut all_tree_files = Vec::new();
        collect_files(tree, &mut all_tree_files)?;
        all_tree_files.sort();

        let mut wanted: Vec<(String, String)> = Vec::new();
        for (ini_path, text) in &ini_texts {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                    continue;
                }
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                let key = key.trim().to_ascii_lowercase();
                if key != "extension" && key != "zend_extension" {
                    continue;
                }
                let value = value.split(';').next().unwrap_or("").trim();
                let value = value.trim_matches('"').trim_matches('\'').trim();
                if value.is_empty() {
                    continue;
                }
                let file_name = Path::new(value)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(value);
                let file_name = if file_name.ends_with(".so") {
                    file_name.to_owned()
                } else {
                    format!("{file_name}.so")
                };
                wanted.push((ini_path.clone(), file_name));
            }
        }
        for (ini_path, file_name) in wanted {
            let found = all_tree_files.iter().find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name == file_name)
            });
            let Some(found) = found else {
                bail!(
                    "镜像清单校验失败：{} 里 extension 指向的 {file_name} 在安装树里找不到",
                    ini_path
                );
            };
            let rel = found
                .strip_prefix(tree)?
                .to_string_lossy()
                .replace('\\', "/");
            self.add_tree_rel(&rel, Some(&ini_path))?;
        }
        Ok(())
    }

    fn add_base_found(&mut self, found: &BaseFound, needed_by: &str) {
        for (path, target) in &found.symlinks {
            let entry = self
                .base_entries
                .entry(path.clone())
                .or_insert_with(|| Entry {
                    kind: EntryKind::Symlink(target.clone()),
                    content: None,
                    mode: 0o777,
                    source: "base",
                    needed_by: BTreeSet::new(),
                });
            entry.needed_by.insert(needed_by.to_owned());
        }
        if !found.is_file {
            return;
        }
        let mode = fs::metadata(&found.host_path)
            .map(|meta| file_mode(&meta))
            .unwrap_or(0o644);
        let inserted = if let Some(entry) = self.base_entries.get_mut(&found.image_path) {
            entry.needed_by.insert(needed_by.to_owned());
            false
        } else {
            let mut needed = BTreeSet::new();
            needed.insert(needed_by.to_owned());
            self.base_entries.insert(
                found.image_path.clone(),
                Entry {
                    kind: EntryKind::File,
                    content: Some(Content::Host(found.host_path.clone())),
                    mode,
                    source: "base",
                    needed_by: needed,
                },
            );
            true
        };
        if inserted {
            self.queue.push_back((found.image_path.clone(), false));
        }
    }

    fn resolve_dependencies(&mut self) -> Result<()> {
        while let Some((image_path, is_tree)) = self.queue.pop_front() {
            if !self.processed.insert(image_path.clone()) {
                continue;
            }
            let content = if is_tree {
                self.tree_entries
                    .get(&image_path)
                    .and_then(|e| e.content.clone())
            } else {
                self.base_entries
                    .get(&image_path)
                    .and_then(|e| e.content.clone())
            };
            let Some(Content::Host(host_path)) = content else {
                continue;
            };
            let Some(info) = crate::elf::read(&host_path) else {
                continue;
            };
            if let Some(interp) = &info.interp {
                let interp_rel = interp.trim_start_matches('/');
                let mut search = Vec::new();
                if !interp_rel.is_empty() {
                    search.push(interp_rel.to_owned());
                    let name = Path::new(interp_rel)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or(interp_rel);
                    for dir in BASE_LIB_DIRS {
                        search.push(format!("{dir}/{name}"));
                    }
                }
                self.resolve_candidate_list(&image_path, &search, interp)?;
            }
            let mut rpaths: Vec<String> = Vec::new();
            rpaths.extend(info.rpath.iter().cloned());
            rpaths.extend(info.runpath.iter().cloned());
            for needed in info.needed {
                let mut candidates = Vec::new();
                for rpath in &rpaths {
                    let expanded = rpath
                        .replace("${ORIGIN}", &format!("/{}", parent_dir(&image_path)))
                        .replace("$ORIGIN", &format!("/{}", parent_dir(&image_path)));
                    let joined = if expanded.starts_with('/') {
                        format!("{}/{}", expanded.trim_end_matches('/'), needed)
                    } else {
                        format!("{}/{}/{}", parent_dir(&image_path), expanded, needed)
                    };
                    if let Some(normalized) = normalize_image_path(&joined) {
                        candidates.push(normalized);
                    }
                }
                if is_tree {
                    candidates.push(format!("{}/lib/phprt/{needed}", self.tree_rel));
                }
                for dir in BASE_LIB_DIRS {
                    candidates.push(format!("{dir}/{needed}"));
                }
                self.resolve_candidate_list(&image_path, &candidates, &needed)?;
            }
        }
        Ok(())
    }

    fn resolve_candidate_list(
        &mut self,
        consumer: &str,
        candidates: &[String],
        label: &str,
    ) -> Result<()> {
        for candidate in candidates {
            let image_path = candidate.trim_start_matches('/');
            let Some(image_path) = normalize_image_path(image_path) else {
                continue;
            };
            if image_path == self.tree_rel || image_path.starts_with(&format!("{}/", self.tree_rel))
            {
                if let Some(rel) = image_path.strip_prefix(&format!("{}/", self.tree_rel)) {
                    let host = join_rel(
                        &self.tree_root,
                        &rel.split('/').map(str::to_owned).collect::<Vec<_>>(),
                    );
                    if host.is_file() {
                        self.add_tree_rel(rel, Some(consumer))?;
                        return Ok(());
                    }
                }
                continue;
            }
            if let Some(found) = self.base_lookup.lookup(&image_path)
                && found.is_file
            {
                self.add_base_found(&found, consumer);
                return Ok(());
            }
        }
        bail!(
            "镜像清单校验失败：{consumer} 需要的 {label} 在安装树和运行 base（{}）里都找不到",
            self.base_label
        );
    }

    fn manifest_files(&self) -> Result<Vec<ManifestFile>> {
        let mut out = Vec::new();
        let mut all: Vec<(&String, &Entry)> = self
            .base_entries
            .iter()
            .chain(self.tree_entries.iter())
            .collect();
        all.sort_by(|a, b| a.0.cmp(b.0));
        for (path, entry) in all {
            if matches!(entry.kind, EntryKind::Symlink(_)) {
                continue;
            }
            let Some(content) = &entry.content else {
                bail!("镜像清单条目 {path} 没有内容");
            };
            let bytes = match content {
                Content::Host(host) => fs::read(host)
                    .with_context(|| format!("读不到镜像输入文件 {}", host.display()))?,
                Content::Bytes(bytes) => bytes.clone(),
            };
            out.push(ManifestFile {
                path: path.clone(),
                sha256: sha256_hex(&bytes),
                source: entry.source,
                needed_by: entry.needed_by.iter().cloned().collect(),
            });
        }
        Ok(out)
    }
}

fn parent_dir(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_mode(meta: &fs::Metadata) -> u32 {
    if meta.permissions().mode() & 0o111 != 0 {
        0o755
    } else {
        0o644
    }
}

fn collect_files(root: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !root.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(root).with_context(|| format!("读不到目录 {}", root.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn read_content(content: &Content) -> Result<Vec<u8>> {
    match content {
        Content::Host(path) => fs::read(path).with_context(|| format!("读不到 {}", path.display())),
        Content::Bytes(bytes) => Ok(bytes.clone()),
    }
}

fn build_layer(
    entries: &BTreeMap<String, Entry>,
    extra_dirs: &[(&str, u32)],
) -> Result<(Vec<u8>, String)> {
    let mut dirs: BTreeMap<String, u32> = BTreeMap::new();
    for path in entries.keys() {
        let mut current = String::new();
        let parts: Vec<&str> = path.split('/').collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !current.is_empty() {
                current.push('/');
            }
            current.push_str(part);
            dirs.insert(current.clone(), 0o755);
        }
    }
    for (path, mode) in extra_dirs {
        dirs.insert((*path).to_owned(), *mode);
        let mut current = String::new();
        let parts: Vec<&str> = path.split('/').collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !current.is_empty() {
                current.push('/');
            }
            current.push_str(part);
            dirs.insert(current.clone(), 0o755);
        }
    }

    let mut tar = tar::Builder::new(Vec::new());
    // 目录和文件按同一地图路径排序，保证可复现。
    enum Item<'a> {
        Dir(&'a str, u32),
        Entry(&'a str, &'a Entry),
    }
    let mut items: Vec<(String, Item<'_>)> = Vec::new();
    for (path, mode) in &dirs {
        items.push((path.clone(), Item::Dir(path.as_str(), *mode)));
    }
    for (path, entry) in entries {
        items.push((path.clone(), Item::Entry(path.as_str(), entry)));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, item) in items {
        match item {
            Item::Dir(path, mode) => {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Directory);
                header.set_mode(mode);
                header.set_size(0);
                header.set_uid(0);
                header.set_gid(0);
                header.set_mtime(0);
                tar.append_data(&mut header, format!("{path}/"), std::io::empty())?;
            }
            Item::Entry(path, entry) => match &entry.kind {
                EntryKind::Symlink(target) => {
                    let mut header = tar::Header::new_gnu();
                    header.set_entry_type(tar::EntryType::Symlink);
                    header.set_mode(0o777);
                    header.set_size(0);
                    header.set_uid(0);
                    header.set_gid(0);
                    header.set_mtime(0);
                    tar.append_link(&mut header, path, target)?;
                }
                EntryKind::File => {
                    let content = entry.content.as_ref().context("文件条目缺少内容")?;
                    let bytes = read_content(content)?;
                    let mut header = tar::Header::new_gnu();
                    header.set_entry_type(tar::EntryType::Regular);
                    header.set_mode(entry.mode);
                    header.set_size(bytes.len() as u64);
                    header.set_uid(0);
                    header.set_gid(0);
                    header.set_mtime(0);
                    tar.append_data(&mut header, path, Cursor::new(bytes))?;
                }
            },
        }
    }
    let bytes = tar.into_inner().context("写 tar 层失败")?;
    let diff_id = sha256_digest(&bytes);
    Ok((bytes, diff_id))
}

fn gzip_layer(tar_bytes: &[u8]) -> Result<Vec<u8>> {
    use flate2::GzBuilder;
    let mut encoder = GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), Compression::new(6));
    encoder.write_all(tar_bytes).context("写 gzip 层失败")?;
    encoder.finish().context("结束 gzip 层失败")
}

fn build_oci_tar(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut tar = tar::Builder::new(Vec::new());
    for (name, bytes) in sorted {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_mode(0o644);
        header.set_size(bytes.len() as u64);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        tar.append_data(&mut header, name, Cursor::new(bytes))?;
    }
    tar.into_inner().context("写 OCI layout tar 失败")
}

fn load_image(image_tar: &Path) -> Result<bool> {
    for tool in ["podman", "docker"] {
        let result = Command::new(tool)
            .args(["load", "-i"])
            .arg(image_tar)
            .status();
        match result {
            Ok(status) if status.success() => return Ok(true),
            Ok(status) => bail!(
                "{tool} load -i {} 失败（退出码 {:?}）",
                image_tar.display(),
                status.code()
            ),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err).with_context(|| format!("执行 {tool} load 失败")),
        }
    }
    bail!("找不到 podman 或 docker，无法 --load；去掉 --load 手动导入 image.tar")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn sha256_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(bytes))
}

fn digest_hex(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

#[derive(Serialize)]
struct ManifestFile {
    path: String,
    sha256: String,
    source: &'static str,
    needed_by: Vec<String>,
}

#[derive(Serialize)]
struct ManifestLayer {
    digest: String,
    diff_id: String,
    size: u64,
}

#[derive(Serialize)]
struct ManifestOut {
    tag: String,
    tree: String,
    base: String,
    entrypoint: Vec<String>,
    env: Vec<String>,
    workdir: String,
    files: Vec<ManifestFile>,
    layers: Vec<ManifestLayer>,
}
