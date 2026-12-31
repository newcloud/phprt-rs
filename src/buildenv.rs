//! 构建环境调度：用户级镜像缓存、实例创建、命令转发、容器内装包。
//!
//! 这里只做 phprt 入口层的判断和转发；镜像/容器本身由 `phprt-buildimages`
//! 负责。容器内的 phprt 通过 `PHPRT_IN_CONTAINER=1` 识别自己，不再递归转发。

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use phprt_buildimages::{
    ImageInfo, InstanceInfo, InstanceLock, InstanceRequest, MountSpec, Store, dir_size,
    instance_id, is_running, legacy_instance_name, lock_instance, normalize_digest, project_hash,
    short_digest, try_lock_instance, validate_instance_name,
};

use crate::host_commands;
use crate::image_family;
use crate::layout;
use crate::state::{self, BuildState, ProjectState};
use crate::{BuildimagesCmd, Cli, Cmd};

pub const IN_CONTAINER: &str = "PHPRT_IN_CONTAINER";
/// 容器里 runtime-lib 单独构建的构建环境标识（`oci:<digest>`）；产品从 state 读。
pub const BUILD_KEY: &str = "PHPRT_BUILD_KEY";

/// runtime-lib 单独构建的构建环境：容器里读转发时带的标识，宿主上是 host。
pub fn lib_build_key() -> String {
    if in_container()
        && let Ok(key) = env::var(BUILD_KEY)
        && !key.is_empty()
    {
        return key;
    }
    "host".to_owned()
}
pub const RUNTIME: &str = "youki";

pub fn in_container() -> bool {
    env::var(IN_CONTAINER).as_deref() == Ok("1")
}

pub fn signature_key(project: &ProjectState) -> String {
    project
        .build
        .as_ref()
        .map(BuildState::signature_key)
        .unwrap_or_else(|| "host".to_string())
}

pub fn run_container_exec(
    instance: &str,
    workdir: &Path,
    env_pairs: &[String],
    command: &[String],
) -> Result<()> {
    let mut env_map = std::collections::HashMap::new();
    for item in env_pairs {
        let (key, value) = item
            .split_once('=')
            .ok_or_else(|| anyhow!("--env 需要 KEY=VALUE，实际是 {item}"))?;
        env_map.insert(key.to_string(), value.to_string());
    }
    let code = phprt_buildimages::exec(instance, workdir, env_map, command.to_vec())?;
    std::process::exit(code);
}

pub fn handle_buildimages(
    cli: &Cli,
    command: &BuildimagesCmd,
    resources_root: &Path,
) -> Result<()> {
    if in_container() {
        bail!("buildimages 只能在宿主上运行");
    }
    if layout::is_global()
        && matches!(
            command,
            BuildimagesCmd::Use { .. }
                | BuildimagesCmd::Rm { .. }
                | BuildimagesCmd::RmInstance { .. }
        )
    {
        bail!("buildimages use / rm / rm-instance 只支持本地模式");
    }
    let store = Store::open()?;
    let root = canonical_or(&cli.root);
    match command {
        BuildimagesCmd::Add {
            reference,
            name,
            offline,
        } => {
            let image = store.add_image(reference, name.as_deref(), *offline)?;
            println!();
            println!("镜像      {}", image.reference);
            println!("digest    {}", image.digest);
            if !image.aliases.is_empty() {
                println!("别名      {}", image.aliases.join(", "));
            }
            println!("平台      {}", image.platform);
            println!("大小      {:.1} MB", image.size as f64 / 1024.0 / 1024.0);
            let families = image_family::load(&resources_root.join("packages/images.toml"))?;
            if let Some(family) = image_family::detect(&families, &image.rootfs())? {
                image_family::print_details(family);
            }
            println!();
            println!("下一步：");
            println!(
                "  phprt install <产品>@<系列> --image {} --instance-name <名字>",
                short_digest(&image.digest)
            );
            println!(
                "  或 phprt buildimages use <产品>@<系列> --image {} --instance-name <名字>",
                short_digest(&image.digest)
            );
            println!("  phprt buildimages list");
        }
        BuildimagesCmd::List => {
            let images = store.list()?;
            let instances = store.list_instances()?;
            let refs = all_state_refs(&root, &store);
            let mut by_digest: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for instance in &instances {
                by_digest
                    .entry(instance.image.clone())
                    .or_default()
                    .push(instance.name.clone());
            }

            if images.is_empty() {
                println!("本地还没有构建镜像。先执行 phprt buildimages add <镜像引用>");
            } else {
                println!(
                    "{:<14} {:<20} {:<10} {:<12} {:<12} {:>8}  {:<24}  refs",
                    "digest", "alias", "family", "platform", "created", "size", "instances"
                );
                let families = image_family::load(&resources_root.join("packages/images.toml"))?;
                for image in images {
                    let family = image_family::name_for(&families, &image.rootfs())?;
                    let users = by_digest
                        .get(&image.digest)
                        .map(|names| names.join(","))
                        .unwrap_or_default();
                    println!(
                        "{:<14} {:<20} {:<10} {:<12} {:<12} {:>7.1}M  {:<24}  {}",
                        short_digest(&image.digest),
                        image.aliases.join(","),
                        family,
                        image.platform,
                        image.created,
                        image.size as f64 / 1024.0 / 1024.0,
                        users,
                        image.refs.join(", ")
                    );
                }
            }

            println!();
            if instances.is_empty() {
                println!("本地还没有构建实例。");
            } else {
                println!(
                    "{:<28} {:<14} {:<36} {:<24} {:>8}  state",
                    "name", "image", "owner", "used_by", "size"
                );
                for instance in instances {
                    let used = used_by(&refs, &instance);
                    let owner = if instance.owner.is_empty() {
                        "-".to_string()
                    } else if Path::new(&instance.owner).is_dir() {
                        instance.owner.clone()
                    } else {
                        format!("{} (missing)", instance.owner)
                    };
                    let state = if is_running(&instance.id) {
                        "running"
                    } else {
                        "stopped"
                    };
                    println!(
                        "{:<28} {:<14} {:<36} {:<24} {:>7.1}M  {}",
                        instance.name,
                        short_digest(&instance.image),
                        owner,
                        used.join(","),
                        dir_size(&instance.rootfs) as f64 / 1024.0 / 1024.0,
                        state
                    );
                }
            }
        }
        BuildimagesCmd::Use {
            target,
            image,
            instance,
            instance_name,
            host,
            force,
        } => {
            let choices = *host as u8 + image.is_some() as u8 + instance.is_some() as u8;
            if choices != 1 {
                bail!("use 需要 --image / --instance / --host 三选一");
            }
            if instance_name.is_some() && image.is_none() {
                bail!("--instance-name 需要和 --image 一起用；使用已有实例用 --instance <名字>");
            }
            let identity = resolve_target(target, resources_root)?;
            let target_name = identity.target.clone();
            let series = identity.series.clone();
            let (selection, family) = if *host {
                (None, None)
            } else if let Some(name) = instance {
                let info = store.resolve_instance(name)?;
                let family = family_for_digest(&store, resources_root, &info.image)?;
                (
                    Some(BuildState {
                        mode: "oci".to_string(),
                        image: info.image,
                        image_ref: info.image_ref,
                        runtime: RUNTIME.to_string(),
                        instance: info.name,
                    }),
                    family,
                )
            } else {
                let query = image.as_deref().expect("clap 已保证");
                let info = resolve_or_pull(&store, query, false)?;
                let name = if let Some(name) = instance_name {
                    validate_instance_name(name)?;
                    name.clone()
                } else {
                    default_instance_name(&target_name, &series, &root)
                };
                validate_instance_name(&name)?;
                if let Some(existing) = store.find_instance(&name)? {
                    if existing.image != info.digest {
                        bail!(
                            "实例 {name} 已绑定镜像 {}，不能换成 {}。\n  \
                             换镜像请用另一个 --instance-name",
                            short_digest(&existing.image),
                            short_digest(&info.digest)
                        );
                    }
                } else if store.resolve(&name).is_ok() {
                    bail!("{name} 已经是镜像别名；实例名请换一个，或改用 --image {name}");
                }
                let family = family_for_digest(&store, resources_root, &info.digest)?;
                (
                    Some(BuildState {
                        mode: "oci".to_string(),
                        image: info.digest,
                        image_ref: info.reference,
                        runtime: RUNTIME.to_string(),
                        instance: name,
                    }),
                    family,
                )
            };

            let state_file = state::state_path(&root, &target_name, &series);
            let mut project = ProjectState::load(&state_file)?;
            project.check(&identity)?;
            let current = project.build.as_ref().map(BuildState::signature_key);
            let wanted = selection.as_ref().map(BuildState::signature_key);
            if !project.installed_version.is_empty() && current != wanted && !force {
                bail!(
                    "{}@{} 已经安装过；切换构建环境会让产物重编。\n  \
                     确认要换请加 --force，或先用 phprt install {}@{} --reinstall",
                    target_name,
                    series,
                    target_name,
                    series
                );
            }
            record_build_selection(&mut project, &state_file, selection)?;
            println!(
                "{}@{} 的构建环境：{}",
                target_name,
                series,
                project
                    .build
                    .as_ref()
                    .map(|build| format!("{} {}", short_digest(&build.image), build.image_ref))
                    .unwrap_or_else(|| "宿主".to_string())
            );
            if let Some(build) = &project.build
                && !build.instance.is_empty()
            {
                println!("实例      {}", build.instance);
            }
            if let Some(family) = &family {
                image_family::print_details(family);
            }
            println!("已写入 {}", state_file.display());
            println!("下一次 phprt install {}@{} 生效", target_name, series);
        }
        BuildimagesCmd::Rm { image, force } => {
            let image = store.resolve(image)?;
            let users: Vec<String> = store
                .list_instances()?
                .into_iter()
                .filter(|instance| instance.image == image.digest)
                .map(|instance| format!("{}（{}）", instance.name, instance.id))
                .collect();
            if !users.is_empty() {
                bail!(
                    "镜像 {} 仍被以下实例使用：\n  {}\n\
                     先执行 phprt buildimages rm-instance <名字>，再删除镜像",
                    short_digest(&image.digest),
                    users.join("\n  ")
                );
            }
            let refs = refs_for_digest(&root, &store, &image.digest);
            if !refs.is_empty() && !force {
                bail!(
                    "镜像 {} 仍被以下 state 引用：\n  {}\n\
                     加 --force 才删除；下次 install 会重新拉取",
                    short_digest(&image.digest),
                    refs.iter()
                        .map(StateRef::label)
                        .collect::<Vec<_>>()
                        .join("\n  ")
                );
            }
            if !refs.is_empty() {
                println!("警告：以下 state 仍引用该 digest，下次 install 会重新拉取：");
                for item in &refs {
                    println!("  {}", item.label());
                }
            }
            store.remove_image(&image)?;
            println!("已删除镜像 {}", short_digest(&image.digest));
        }
        BuildimagesCmd::RmInstance { name, force } => {
            let instance = store.resolve_instance(name)?;
            let refs = refs_for_instance(&root, &store, &instance);
            if !refs.is_empty() && !force {
                bail!(
                    "实例 {} 仍被以下 state 引用：\n  {}\n\
                     加 --force 才删除；下次命令会按镜像重建该实例",
                    instance.name,
                    refs.iter()
                        .map(StateRef::label)
                        .collect::<Vec<_>>()
                        .join("\n  ")
                );
            }
            if !refs.is_empty() {
                println!("警告：以下 state 仍指向该实例，下次命令会按镜像重建：");
                for item in &refs {
                    println!("  {}", item.label());
                }
            }
            let Some(_lock) = try_lock_instance(&store, &instance.id)? else {
                bail!(
                    "实例 {} 正在被另一个 phprt 使用；等命令结束再删除",
                    instance.name
                );
            };
            let image = instance.image.clone();
            store.remove_instance(&instance.id)?;
            println!("已删除实例 {}", instance.name);
            let remaining = store
                .list_instances()?
                .into_iter()
                .filter(|item| item.image == image)
                .count();
            if remaining == 0 {
                println!("镜像 {} 现在可以删除", short_digest(&image));
            }
        }
    }
    Ok(())
}

/// 只记录构建环境选择；默认组件由最终执行环境的 `run_body` 初始化，
/// 这里不写组件、也不把 state 标记为 active。
fn record_build_selection(
    project: &mut ProjectState,
    state_file: &Path,
    selection: Option<BuildState>,
) -> Result<()> {
    project.build = selection;
    project.save(state_file)
}

/// 返回 true 表示命令已经转发进容器并处理完退出码。
/// `lib_spec` 是 `--type=runtime-lib` 的目标（由调用方解析），产品命令为 None。
pub fn maybe_forward(
    cli: &Cli,
    resources_root: &Path,
    lib_spec: Option<&crate::libinstall::LibSpec>,
) -> Result<bool> {
    if in_container() {
        return Ok(false);
    }
    let (target, cli_image, cli_instance, cli_instance_name, offline, plan, plan_json, force) =
        match &cli.cmd {
            Cmd::Plan {
                target,
                image,
                instance,
                instance_name,
                json,
                ..
            } => (
                target.clone(),
                image.clone(),
                instance.clone(),
                instance_name.clone(),
                false,
                true,
                *json,
                false,
            ),
            Cmd::Install {
                target,
                image,
                instance,
                instance_name,
                download,
                reinstall,
                reset,
                ..
            } => {
                let target = target.first().cloned().unwrap_or_default();
                (
                    target,
                    image.clone(),
                    instance.clone(),
                    instance_name.clone(),
                    download.offline,
                    false,
                    false,
                    *reinstall || *reset,
                )
            }
            Cmd::Update {
                target,
                image,
                instance,
                instance_name,
                download,
                ..
            } => (
                target.first().cloned().unwrap_or_default(),
                image.clone(),
                instance.clone(),
                instance_name.clone(),
                download.offline,
                false,
                false,
                false,
            ),
            Cmd::Add {
                target,
                image,
                instance,
                instance_name,
                download,
                ..
            } => (
                target.clone(),
                image.clone(),
                instance.clone(),
                instance_name.clone(),
                download.offline,
                false,
                false,
                false,
            ),
            Cmd::Remove {
                target, download, ..
            } => (
                target.clone(),
                None,
                None,
                None,
                download.offline,
                false,
                false,
                false,
            ),
            _ => return Ok(false),
        };
    if target.is_empty() {
        return Ok(false);
    }
    // `--type=runtime-lib` 单独构建没有 state：只按本次 --image / --instance 选构建环境，
    // 不记录、不沿用；实例名按包名取。
    let runtime_lib = lib_spec.is_some();
    let (target_name, series, state_file, project) = if let Some(spec) = lib_spec {
        (
            format!("runtime-lib-{}", spec.package),
            spec.line.clone().unwrap_or_default(),
            None,
            ProjectState::default(),
        )
    } else {
        let identity = resolve_target(&target, resources_root)?;
        let state_file = state::state_path(&cli.root, &identity.target, &identity.series);
        let mut project = ProjectState::load(&state_file)?;
        project.check(&identity)?;
        (
            identity.target.clone(),
            identity.series.clone(),
            Some(state_file),
            project,
        )
    };

    let mut project = project;
    let recorded = project.build.clone().filter(|build| build.is_oci());
    if recorded.is_none()
        && cli_image.is_none()
        && cli_instance.is_none()
        && cli_instance_name.is_none()
    {
        return Ok(false);
    }
    if layout::is_global() {
        bail!("构建镜像只支持本地模式，不能和 --global --prefix 一起用");
    }

    let store = Store::open()?;
    let root = std::fs::canonicalize(&cli.root)
        .with_context(|| format!("读不到项目根 {}", cli.root.display()))?;
    let Some(choice) = choose_build(
        &store,
        &root,
        &target_name,
        &series,
        recorded.as_ref(),
        cli_image.as_deref(),
        cli_instance.as_deref(),
        cli_instance_name.as_deref(),
        offline,
    )?
    else {
        return Ok(false);
    };

    ensure_instance_image(&store, &choice, offline)?;

    if !plan && let Some(state_file) = &state_file {
        let current = project.build.as_ref().map(BuildState::signature_key);
        let wanted = format!("oci:{}", choice.image);
        if !project.installed_version.is_empty()
            && current.as_deref() != Some(wanted.as_str())
            && !force
        {
            bail!(
                "{}@{} 已经安装过；切换构建环境会让产物重编。\n  \
                 确认要换请加 --reinstall",
                target_name,
                series
            );
        }
        record_build_selection(
            &mut project,
            state_file,
            Some(BuildState {
                mode: "oci".to_string(),
                image: choice.image.clone(),
                image_ref: choice.image_ref.clone(),
                runtime: RUNTIME.to_string(),
                instance: choice.name.clone(),
            }),
        )?;
    }

    let request = InstanceRequest {
        id: choice.id.clone(),
        name: choice.name.clone(),
        image: choice.image.clone(),
        image_ref: choice.image_ref.clone(),
        project_root: root.clone(),
        mounts: mount_specs(cli, resources_root, &root),
        executable: env::current_exe().context("读不到当前 phprt 可执行文件")?,
    };
    let _lock = acquire_instance_lock(&store, &request.id, &request.name)?;
    let instance = phprt_buildimages::ensure_instance(&store, &request)?;
    let families = image_family::load(&resources_root.join("packages/images.toml"))?;
    if let Some(family) = image_family::detect(&families, &instance.rootfs)? {
        image_family::apply(family, &instance.rootfs)?;
        if plan && !plan_json {
            println!("镜像家族  {}", image_family::summary(family));
        }
    }
    probe_instance(&instance.id, &root)?;

    if !plan && let Some(state_file) = &state_file {
        let mut build = project.build.clone().unwrap_or_default();
        build.image = instance.image.clone();
        build.image_ref = instance.image_ref.clone();
        build.instance = instance.name.clone();
        record_build_selection(&mut project, state_file, Some(build))?;
    }

    let paths = ForwardPaths {
        root: root.clone(),
        downloads: layout::downloads_dir(&root),
        internal: layout::internal_dir(&root),
        build: resolve_dir(&root, layout::build_dir_name()),
        backup: layout::backup_dir_name().map(|name| resolve_dir(&root, name)),
        config: explicit_config_path(cli).and_then(|path| std::fs::canonicalize(path).ok()),
        // runtime-lib 没有 state，容器里靠它知道构建环境（进 build_id）。
        build_key: runtime_lib.then(|| format!("oci:{}", instance.image)),
    };
    let status = forward(&instance.id, &root, &paths)?;
    crate::runlog::finish(status);
    std::process::exit(status);
}

struct Choice {
    id: String,
    name: String,
    image: String,
    image_ref: String,
}

#[allow(clippy::too_many_arguments)]
fn choose_build(
    store: &Store,
    root: &Path,
    product: &str,
    series: &str,
    recorded: Option<&BuildState>,
    cli_image: Option<&str>,
    cli_instance: Option<&str>,
    cli_instance_name: Option<&str>,
    offline: bool,
) -> Result<Option<Choice>> {
    if cli_image.is_none()
        && cli_instance.is_none()
        && cli_instance_name.is_none()
        && recorded.is_none()
    {
        return Ok(None);
    }
    let default_name = default_instance_name(product, series, root);

    if let Some(query) = cli_instance {
        let instance = store.resolve_instance(query)?;
        if let Some(image) = cli_image {
            let info = resolve_or_pull(store, image, offline)?;
            if info.digest != instance.image {
                bail!(image_mismatch(
                    &instance.name,
                    &instance.image,
                    &info.digest,
                    Some(image)
                ));
            }
        }
        return Ok(Some(Choice {
            id: instance.id,
            name: instance.name,
            image: instance.image,
            image_ref: instance.image_ref,
        }));
    }

    let mut existing = None;
    let name = if let Some(name) = cli_instance_name {
        validate_instance_name(name)?;
        name.to_owned()
    } else if let Some(recorded) = recorded {
        if recorded.instance.is_empty() {
            default_name
        } else {
            match store.find_instance(&recorded.instance)? {
                Some(instance) => {
                    let name = instance.name.clone();
                    existing = Some(instance);
                    name
                }
                None if legacy_instance_name(&recorded.instance).is_some() => default_name,
                None => recorded.instance.clone(),
            }
        }
    } else {
        default_name
    };
    validate_instance_name(&name)?;

    if existing.is_none() {
        existing = store.find_instance(&name)?;
    }
    if let Some(instance) = existing {
        if let Some(image) = cli_image {
            let info = resolve_or_pull(store, image, offline)?;
            if info.digest != instance.image {
                bail!(image_mismatch(
                    &instance.name,
                    &instance.image,
                    &info.digest,
                    Some(image)
                ));
            }
        }
        return Ok(Some(Choice {
            id: instance.id,
            name: instance.name,
            image: instance.image,
            image_ref: instance.image_ref,
        }));
    }

    if store.resolve(&name).is_ok() {
        bail!("{name} 已经是镜像别名；实例名请换一个，或改用 --image {name}");
    }

    let query = cli_image.map(str::to_owned).or_else(|| {
        recorded.map(|recorded| {
            if recorded.image_ref.is_empty() {
                recorded.image.clone()
            } else {
                recorded.image_ref.clone()
            }
        })
    });
    let query = query.ok_or_else(|| {
        anyhow!(
            "实例 {name} 不存在；新建实例请给 --image <镜像>，\
             或先 phprt buildimages add <镜像>"
        )
    })?;
    let info = resolve_or_pull(store, &query, offline)?;
    Ok(Some(Choice {
        id: instance_id(&name),
        name,
        image: info.digest,
        image_ref: info.reference,
    }))
}

fn image_mismatch(name: &str, current: &str, wanted: &str, query: Option<&str>) -> String {
    let hint = query
        .map(|query| format!("\n  换镜像请用 --instance-name <新名字> --image {query}"))
        .unwrap_or_default();
    format!(
        "实例 {name} 已绑定镜像 {}，不能换成 {}。{hint}",
        short_digest(current),
        short_digest(wanted)
    )
}

/// 实例 rootfs 丢失、需要从镜像重建时，先把镜像准备好。
fn ensure_instance_image(store: &Store, choice: &Choice, offline: bool) -> Result<()> {
    let rootfs = store.instance_dir(&choice.id).join("bundle/rootfs");
    if rootfs.join("usr").is_dir() || store.resolve(&choice.image).is_ok() {
        return Ok(());
    }
    if choice.image_ref.is_empty() {
        bail!(
            "实例 {} 的 rootfs 已丢失，镜像 {} 也不在本地；\
             先执行 phprt buildimages add <镜像引用> 再重试",
            choice.name,
            short_digest(&choice.image)
        );
    }
    let info = resolve_or_pull(store, &choice.image_ref, offline)?;
    if info.digest != choice.image {
        bail!(
            "实例 {} 需要镜像 {} 才能重建，但 {} 现在指向 {}；\n  \
             先执行 phprt buildimages add {}（用原 digest）",
            choice.name,
            short_digest(&choice.image),
            choice.image_ref,
            short_digest(&info.digest),
            choice.image
        );
    }
    Ok(())
}

fn acquire_instance_lock(store: &Store, id: &str, name: &str) -> Result<InstanceLock> {
    match try_lock_instance(store, id)? {
        Some(lock) => Ok(lock),
        None => {
            println!("等待实例 {name} 空闲...");
            lock_instance(store, id)
        }
    }
}

fn default_instance_name(product: &str, series: &str, root: &Path) -> String {
    format!("{product}-{series}-{}", project_hash(root))
}

fn canonical_or(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn family_for_digest(
    store: &Store,
    resources_root: &Path,
    digest: &str,
) -> Result<Option<image_family::Family>> {
    let rootfs = store.image_dir(digest).join("rootfs");
    if !rootfs.is_dir() {
        return Ok(None);
    }
    let families = image_family::load(&resources_root.join("packages/images.toml"))?;
    Ok(image_family::detect(&families, &rootfs)?.cloned())
}

struct ForwardPaths {
    root: PathBuf,
    downloads: PathBuf,
    internal: PathBuf,
    build: PathBuf,
    backup: Option<PathBuf>,
    config: Option<PathBuf>,
    build_key: Option<String>,
}

/// 只有显式 `-c/--config` 才转发路径；默认配置由容器按 `--root` 自己读，
/// 这样 `phprt.local.toml` 的本地覆盖在容器里同样生效。
fn explicit_config_path(cli: &Cli) -> Option<PathBuf> {
    cli.config
        .as_deref()
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

fn forward(instance: &str, root: &Path, paths: &ForwardPaths) -> Result<i32> {
    let exe = env::current_exe().context("读不到当前 phprt 可执行文件")?;
    let mut command = Command::new(exe);
    command
        .arg("__container-exec")
        .arg("--instance")
        .arg(instance)
        .arg("--workdir")
        .arg(root)
        .arg("--env")
        .arg(format!("{IN_CONTAINER}=1"))
        .arg("--env")
        .arg(format!(
            "PATH={}",
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
        ))
        .arg("--env")
        .arg("HOME=/root");
    if let Some(key) = &paths.build_key {
        command.arg("--env").arg(format!("{BUILD_KEY}={key}"));
    }
    // 批次日志：容器里的 phprt 把构建日志写进宿主挂进去的同一个批次目录。
    // console 由宿主 tee（容器输出会流经宿主的 stderr），容器里不再 tee。
    if let Some(dir) = crate::runlog::dir() {
        command
            .arg("--env")
            .arg(format!("{}={}", crate::runlog::ENV_DIR, dir.display()));
        command
            .arg("--env")
            .arg(format!("{}=0", crate::runlog::ENV_CONSOLE));
    }
    command.arg("--").arg("/phprt");
    for arg in forwarded_args() {
        command.arg(arg);
    }
    command.arg("--root").arg(&paths.root);
    command.arg("--download-dir").arg(&paths.downloads);
    command.arg("--internal-dir").arg(&paths.internal);
    command.arg("--build-dir").arg(&paths.build);
    if let Some(backup) = &paths.backup {
        command.arg("--backup-dir").arg(backup);
    }
    if let Some(config) = &paths.config {
        command.arg("--config").arg(config);
    }
    let status = command.status().context("转发命令到构建实例失败")?;
    Ok(status.code().unwrap_or(1))
}

fn forwarded_args() -> Vec<String> {
    filter_forward_args(env::args().skip(1))
}

fn filter_forward_args(args: impl IntoIterator<Item = String>) -> Vec<String> {
    // 宿主路径在容器里不存在：资源目录挂在 /packages、/bundles，容器里的 phprt 从 /phprt 同级找到。
    const PATH_FLAGS: &[&str] = &[
        "--root",
        "--resources",
        "--download-dir",
        "--internal-dir",
        "--build-dir",
        "--backup-dir",
        "-c",
        "--config",
    ];
    let mut out = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--image" || arg == "--instance" || arg == "--instance-name" {
            let _ = args.next();
            continue;
        }
        if arg.starts_with("--image=")
            || arg.starts_with("--instance=")
            || arg.starts_with("--instance-name=")
        {
            continue;
        }
        if PATH_FLAGS.contains(&arg.as_str()) {
            let _ = args.next();
            continue;
        }
        if PATH_FLAGS
            .iter()
            .any(|flag| arg.starts_with(&format!("{flag}=")))
        {
            continue;
        }
        out.push(arg);
    }
    out
}

fn probe_instance(instance: &str, root: &Path) -> Result<()> {
    let exe = env::current_exe().context("读不到当前 phprt 可执行文件")?;
    let output = Command::new(exe)
        .arg("__container-exec")
        .arg("--instance")
        .arg(instance)
        .arg("--workdir")
        .arg(root)
        .arg("--env")
        .arg(format!("{IN_CONTAINER}=1"))
        .arg("--")
        .arg("/phprt")
        .arg("--version")
        .output()
        .context("在构建实例里运行 phprt 探测失败")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "phprt 在构建镜像里跑不起来。\n{stderr}\n\
             换一个 glibc 不低于宿主、架构相同的镜像。"
        );
    }
    Ok(())
}

fn mount_specs(cli: &Cli, resources_root: &Path, root: &Path) -> Vec<MountSpec> {
    let resources_root =
        std::fs::canonicalize(resources_root).unwrap_or_else(|_| resources_root.to_path_buf());
    let mut mounts = vec![MountSpec {
        source: root.to_path_buf(),
        destination: root.to_path_buf(),
        readonly: false,
    }];
    let mut seen: BTreeSet<PathBuf> = mounts.iter().map(|m| m.destination.clone()).collect();
    let mut push = |source: PathBuf, destination: PathBuf, readonly: bool| {
        if !source.exists() || seen.contains(&destination) {
            return;
        }
        seen.insert(destination.clone());
        mounts.push(MountSpec {
            source,
            destination,
            readonly,
        });
    };
    // 容器里的 phprt 在 `/phprt`，资源根从可执行文件同级查找；挂到 `/` 下。
    push(
        resources_root.join("packages"),
        PathBuf::from("/packages"),
        true,
    );
    push(
        resources_root.join("bundles"),
        PathBuf::from("/bundles"),
        true,
    );
    push(
        layout::downloads_dir(root),
        layout::downloads_dir(root),
        false,
    );
    push(
        layout::internal_dir(root),
        layout::internal_dir(root),
        false,
    );
    let build = resolve_dir(root, layout::build_dir_name());
    push(build.clone(), build, false);
    if let Some(name) = layout::backup_dir_name() {
        let backup = resolve_dir(root, name);
        push(backup.clone(), backup, false);
    }
    if let Some(config) = explicit_config_path(cli)
        && let Ok(config) = std::fs::canonicalize(config)
    {
        push(config.clone(), config, true);
    }
    // 批次日志目录：容器里的 phprt 把构建日志写进同一个目录。
    if let Some(dir) = crate::runlog::dir() {
        push(dir.to_path_buf(), dir.to_path_buf(), false);
    }
    mounts
}

fn resolve_dir(root: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

fn resolve_target(target: &str, resources_root: &Path) -> Result<crate::bundle::InstallTarget> {
    let (requested_target, requested_version) = target
        .split_once('@')
        .ok_or_else(|| anyhow!("需要 产品@系列，例如 php@8.5"))?;
    if requested_target.is_empty() || requested_version.is_empty() {
        bail!("需要 产品@系列，例如 php@8.5");
    }
    let resources = crate::package::Resources::discover(resources_root)?;
    let (packages, sources) = resources.load()?;
    let catalog = sources.to_catalog();
    let platform = crate::platform::PlatformContext::current()?;
    let declarations = crate::recipe::DeclarationCache::default();
    let metas = crate::recipe::load_package_metas(
        &resources.packages_root,
        &packages,
        &catalog,
        &declarations,
        &platform,
    )?;
    let index = crate::bundle::ProductBundleIndex::load(&resources.root, &packages)?;
    let entry = crate::bundle::resolve_bundle_request(
        &index,
        &packages,
        &catalog,
        &metas,
        requested_target,
        requested_version,
    )?;
    let identity = crate::bundle::InstallTarget::from_entry(entry);
    identity.validate()?;
    Ok(identity)
}

fn resolve_or_pull(store: &Store, query: &str, offline: bool) -> Result<ImageInfo> {
    match store.resolve(query) {
        Ok(image) => Ok(image),
        Err(err) => {
            let prefix = query.strip_prefix("sha256:").unwrap_or(query);
            let is_digest_prefix = prefix.len() >= 8
                && prefix.len() < 64
                && prefix.chars().all(|c| c.is_ascii_hexdigit());
            if normalize_digest(query).is_some() || is_digest_prefix {
                return Err(err);
            }
            if offline {
                bail!("--offline 下镜像不在本地缓存：{query}");
            }
            println!("本地没有镜像 {query}，开始拉取...");
            store.add_image(query, None, false)
        }
    }
}

pub fn scheme_text(project: &ProjectState, command: String) -> String {
    match project.build.as_ref().filter(|build| build.is_oci()) {
        Some(build) => {
            let mut out = String::new();
            if !build.image_ref.is_empty() {
                out.push_str(&format!(
                    "# 目标机器先准备镜像：phprt buildimages add {}\n",
                    build.image_ref
                ));
            }
            out.push_str(&format!("{command} --image {}\n", build.image));
            out
        }
        None => format!("{command}\n"),
    }
}

#[derive(Debug, Clone)]
struct StateRef {
    project: PathBuf,
    product: String,
    series: String,
    digest: String,
    instance: String,
}

impl StateRef {
    fn label(&self) -> String {
        let target = if self.product.is_empty() && self.series.is_empty() {
            "?".to_string()
        } else {
            format!("{}@{}", self.product, self.series)
        };
        format!("{} ({target})", self.project.display())
    }
}

fn scan_project_states(project: &Path, internal: &Path) -> Vec<StateRef> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(internal) else {
        return out;
    };
    for entry in entries.flatten() {
        let state = entry.path().join("state.json");
        let Ok(text) = fs::read_to_string(&state) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(build) = value.get("build") else {
            continue;
        };
        let digest = build
            .get("image")
            .and_then(|item| item.as_str())
            .unwrap_or_default()
            .to_string();
        if digest.is_empty() {
            continue;
        }
        let target = value
            .get("target")
            .and_then(|item| item.as_str())
            .filter(|item| !item.is_empty())
            .or_else(|| value.get("product").and_then(|item| item.as_str()))
            .unwrap_or_default()
            .to_string();
        out.push(StateRef {
            project: project.to_path_buf(),
            product: target,
            series: value
                .get("series")
                .and_then(|item| item.as_str())
                .unwrap_or_default()
                .to_string(),
            digest,
            instance: build
                .get("instance")
                .and_then(|item| item.as_str())
                .unwrap_or_default()
                .to_string(),
        });
    }
    out
}

fn all_state_refs(root: &Path, store: &Store) -> Vec<StateRef> {
    let mut refs = scan_project_states(root, &layout::internal_dir(root));
    let mut seen = BTreeSet::new();
    seen.insert(root.to_path_buf());
    for instance in store.list_instances().unwrap_or_default() {
        for project in instance.projects {
            let project = PathBuf::from(project);
            if !seen.insert(project.clone()) {
                continue;
            }
            refs.extend(scan_project_states(&project, &project.join(".phprt")));
        }
    }
    refs
}

fn used_by(refs: &[StateRef], instance: &InstanceInfo) -> Vec<String> {
    let mut out = BTreeSet::new();
    for item in refs {
        if item.instance != instance.name && item.instance != instance.id {
            continue;
        }
        if item.product.is_empty() && item.series.is_empty() {
            continue;
        }
        out.insert(format!("{}@{}", item.product, item.series));
    }
    out.into_iter().collect()
}

fn refs_for_instance(root: &Path, store: &Store, instance: &InstanceInfo) -> Vec<StateRef> {
    all_state_refs(root, store)
        .into_iter()
        .filter(|item| item.instance == instance.name || item.instance == instance.id)
        .collect()
}

fn refs_for_digest(root: &Path, store: &Store, digest: &str) -> Vec<StateRef> {
    all_state_refs(root, store)
        .into_iter()
        .filter(|item| item.digest == digest)
        .collect()
}

fn transform_install(command: &str, pm: &str) -> String {
    let mut command = command.to_string();
    if let Some(rest) = command.strip_prefix("sudo ") {
        command = rest.to_string();
    }
    if pm == "apt" {
        command = format!("apt-get update && {command}");
    }
    if !command.contains(" -y ") && !command.contains(" --yes") {
        command = command.replacen(" install ", " install -y ", 1);
    }
    command
}

/// 容器内缺构建命令时，按 `host_commands` 的 install 命令装包。只在
/// `PHPRT_IN_CONTAINER=1` 且非 offline 的路径上调用。
pub fn install_missing(report: &host_commands::Report) -> Result<()> {
    if report.install.is_empty() {
        bail!("{}", report.error_message());
    }
    for path in crate::package_mirror::apply(&report.pm)? {
        println!("包源已换成镜像：{}", path.display());
    }
    let command = transform_install(report.install.trim(), &report.pm);
    println!("容器里安装构建命令：{command}");
    let status = Command::new("sh")
        .arg("-c")
        .arg(&command)
        .status()
        .with_context(|| format!("执行 {command} 失败"))?;
    if !status.success() {
        if crate::package_mirror::enabled_for(&report.pm) {
            bail!(
                "装包失败：{command}\n当前使用 phprt.toml 的 package_mirror 镜像；\
                 镜像不可用时改 package_mirror_enable = \"disable\" 回到官方源"
            );
        }
        bail!("装包失败：{command}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_selection_does_not_seed_components_or_activate_state() {
        let dir = std::env::temp_dir().join(format!(
            "phprt-buildenv-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");

        let mut project = ProjectState {
            product: "php".to_owned(),
            series: "8.5".to_owned(),
            ..ProjectState::default()
        };
        record_build_selection(
            &mut project,
            &path,
            Some(BuildState {
                mode: "oci".to_owned(),
                image: "sha256:abc".to_owned(),
                image_ref: "fedora:43".to_owned(),
                runtime: RUNTIME.to_owned(),
                instance: "php-8.5".to_owned(),
            }),
        )
        .unwrap();

        let loaded = ProjectState::load(&path).unwrap();
        assert!(loaded.build.is_some());
        assert!(!loaded.active, "只切构建环境不能把 state 标成 active");
        assert!(loaded.components.is_empty(), "不能提前写入默认组件");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_commands_become_non_interactive() {
        assert_eq!(
            transform_install("sudo dnf install cmake", "dnf"),
            "dnf install -y cmake"
        );
        assert_eq!(
            transform_install("sudo apt-get install perl", "apt"),
            "apt-get update && apt-get install -y perl"
        );
        assert_eq!(
            transform_install("dnf install -y gcc", "dnf"),
            "dnf install -y gcc"
        );
    }

    #[test]
    fn forwarded_args_drop_image_instance_and_absolute_paths() {
        let args = vec![
            "--root".to_string(),
            "rel".to_string(),
            "--resources".to_string(),
            "/home/u/phprt".to_string(),
            "--resources=/home/u/phprt".to_string(),
            "--images=x".to_string(),
            "install".to_string(),
            "php@8.5".to_string(),
            "--image".to_string(),
            "fedora43".to_string(),
            "--instance".to_string(),
            "fedora43mybuild_os".to_string(),
            "--instance-name=php-build".to_string(),
            "--parallel".to_string(),
            "4".to_string(),
        ];
        assert_eq!(
            filter_forward_args(args),
            vec!["--images=x", "install", "php@8.5", "--parallel", "4"]
        );
    }

    #[test]
    fn scheme_text_exports_image_digest() {
        let project = ProjectState {
            build: Some(BuildState {
                mode: "oci".to_string(),
                image: "sha256:aa".to_string(),
                image_ref: "quay.io/fedora/fedora:43".to_string(),
                runtime: RUNTIME.to_string(),
                instance: "fedora43mybuild_os".to_string(),
            }),
            ..ProjectState::default()
        };
        let text = scheme_text(&project, "phprt install php@8.5".to_string());
        assert!(text.contains("phprt buildimages add quay.io/fedora/fedora:43"));
        assert!(text.contains("--image sha256:aa"));
        assert_eq!(signature_key(&project), "oci:sha256:aa");
        assert_eq!(signature_key(&ProjectState::default()), "host");
    }

    #[test]
    fn resolve_target_uses_package_index_for_migrated_product() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = resolve_target("nginx@1.29", repo).unwrap();
        assert_eq!(identity.product, "nginx");
        assert_eq!(identity.series, "1.29");
        let identity = resolve_target("nginx@1.29.8", repo).unwrap();
        assert_eq!(identity.series, "1.29");
        let identity = resolve_target("php@8.5", repo).unwrap();
        assert_eq!(identity.product, "php");
        assert_eq!(identity.target, "php");
        assert_eq!(identity.series, "8.5");
        let identity = resolve_target("php-zts-embed@8.6", repo).unwrap();
        assert_eq!(identity.product, "php");
        assert_eq!(identity.target, "php-zts-embed");
        assert_eq!(identity.tag, "zts-embed");
        assert_eq!(identity.package_name, "php");
    }

    #[test]
    fn mount_specs_mounts_packages_and_bundles_at_container_root() {
        use clap::Parser;

        let dir = std::env::temp_dir().join(format!(
            "phprt-mounts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let root = dir.join("project");
        let resources = dir.join("resources");
        for path in [
            root.clone(),
            resources.join("packages"),
            resources.join("bundles"),
        ] {
            std::fs::create_dir_all(path).unwrap();
        }
        let cli =
            Cli::try_parse_from(["phprt", "--root", root.to_str().unwrap(), "plan", "php@8.5"])
                .unwrap();
        let mounts = mount_specs(&cli, &resources, &root);
        let by_dest: BTreeMap<PathBuf, PathBuf> = mounts
            .iter()
            .map(|mount| (mount.destination.clone(), mount.source.clone()))
            .collect();
        assert_eq!(
            by_dest.get(&PathBuf::from("/packages")),
            Some(&resources.join("packages"))
        );
        assert_eq!(
            by_dest.get(&PathBuf::from("/bundles")),
            Some(&resources.join("bundles"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
