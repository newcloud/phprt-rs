//! Strip 策略配置与统一产物处理。
//!
//! Recipe 不参与 Strip；Core 根据有效策略扫描安装前缀，按文件事实分类后调用
//! GNU Binutils `strip`（`gnu` 分组）或 `llvm-strip`（`llvm` 分组）。
//! 用哪个工具由本次选中的编译器族的 binutils 组决定，不由 Bundle 选择。

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use goblin::elf::Elf;
use goblin::elf::dynamic::DF_1_PIE;
use goblin::elf::header::{ET_DYN, ET_EXEC};
use goblin::elf::program_header::PT_INTERP;
use serde::{Deserialize, Serialize};

pub const GNU_TOOL: &str = "gnu";
pub const LLVM_TOOL: &str = "llvm";
pub const SUPPORTED_GNU_ARGS: &[&str] = &["--strip-debug", "--strip-unneeded", "--strip-all"];

fn default_executable_args() -> String {
    "--strip-unneeded".to_owned()
}

fn default_shared_library_args() -> String {
    "--strip-unneeded".to_owned()
}

fn default_static_library_args() -> String {
    "--strip-debug".to_owned()
}

fn default_tool() -> String {
    GNU_TOOL.to_owned()
}

/// GNU Binutils `strip` 的三种产物参数分组。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GnuStripParams {
    #[serde(default = "default_executable_args")]
    pub executable_args: String,
    #[serde(default = "default_shared_library_args")]
    pub shared_library_args: String,
    #[serde(default = "default_static_library_args")]
    pub static_library_args: String,
}

impl Default for GnuStripParams {
    fn default() -> Self {
        Self {
            executable_args: default_executable_args(),
            shared_library_args: default_shared_library_args(),
            static_library_args: default_static_library_args(),
        }
    }
}

/// 合并后的有效 Strip 策略。
///
/// `tool` 是本次实际使用的参数分组（`gnu` / `llvm`），由编译器族的 binutils 组
/// 决定；`gnu` / `llvm` 两组参数都保留，切换编译器族时取对应一组。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripConfig {
    pub enabled: bool,
    pub tool: String,
    pub gnu: GnuStripParams,
    pub llvm: GnuStripParams,
}

impl Default for StripConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tool: GNU_TOOL.to_owned(),
            gnu: GnuStripParams::default(),
            llvm: GnuStripParams::default(),
        }
    }
}

impl StripConfig {
    pub fn validate(&self, field: &str) -> Result<()> {
        if !matches!(self.tool.as_str(), GNU_TOOL | LLVM_TOOL) {
            bail!(
                "{field}.tool={} 不受支持；只支持 {GNU_TOOL}、{LLVM_TOOL}",
                self.tool
            );
        }
        for (group, params) in [(GNU_TOOL, &self.gnu), (LLVM_TOOL, &self.llvm)] {
            normalize_gnu_args(
                &params.executable_args,
                &format!("{field}.{group}.executable_args"),
            )?;
            normalize_gnu_args(
                &params.shared_library_args,
                &format!("{field}.{group}.shared_library_args"),
            )?;
            normalize_gnu_args(
                &params.static_library_args,
                &format!("{field}.{group}.static_library_args"),
            )?;
        }
        Ok(())
    }

    /// 按编译器族的 binutils 组换成对应的 Strip 工具；`None` 表示沿用 GNU。
    pub fn with_tool(&self, binutils: Option<&str>) -> Self {
        let mut out = self.clone();
        out.tool = match binutils {
            Some(LLVM_TOOL) => LLVM_TOOL.to_owned(),
            _ => GNU_TOOL.to_owned(),
        };
        out
    }

    /// 当前工具对应的参数组。
    pub fn params(&self) -> &GnuStripParams {
        if self.tool == LLVM_TOOL {
            &self.llvm
        } else {
            &self.gnu
        }
    }

    /// 进入 Product marker inputs 的稳定文本；工具绝对路径和版本不参与。
    pub fn identity_text(&self) -> String {
        if !self.enabled {
            return "strip=off\n".to_owned();
        }
        let args = |value: &str| value.split_whitespace().collect::<Vec<_>>().join(" ");
        let params = self.params();
        format!(
            "strip=on\ntool={}\nexecutable_args={}\nshared_library_args={}\nstatic_library_args={}\n",
            self.tool,
            args(&params.executable_args),
            args(&params.shared_library_args),
            args(&params.static_library_args),
        )
    }
}

/// Bundle 中保留的 Strip 声明：区分“没写”和“显式写值”。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StripDeclaration {
    pub enabled: Option<bool>,
    pub gnu: Option<GnuStripParamsDeclaration>,
    pub llvm: Option<GnuStripParamsDeclaration>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GnuStripParamsDeclaration {
    pub executable_args: Option<String>,
    pub shared_library_args: Option<String>,
    pub static_library_args: Option<String>,
}

/// 把一层声明按字段叠加到有效策略上。
pub fn apply_strip_declaration(base: &StripConfig, decl: &StripDeclaration) -> StripConfig {
    let mut out = base.clone();
    if let Some(enabled) = decl.enabled {
        out.enabled = enabled;
    }
    for (layer, target) in [(&decl.gnu, &mut out.gnu), (&decl.llvm, &mut out.llvm)] {
        let Some(layer) = layer else {
            continue;
        };
        if let Some(value) = &layer.executable_args {
            target.executable_args = value.clone();
        }
        if let Some(value) = &layer.shared_library_args {
            target.shared_library_args = value.clone();
        }
        if let Some(value) = &layer.static_library_args {
            target.static_library_args = value.clone();
        }
    }
    out
}

/// `state.json` 中每个范围的策略。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StripPolicyState {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_tool")]
    pub tool: String,
    #[serde(default)]
    pub gnu: GnuStripParams,
    #[serde(default, skip_serializing_if = "is_default_params")]
    pub llvm: GnuStripParams,
}

fn is_default_params(params: &GnuStripParams) -> bool {
    params == &GnuStripParams::default()
}

impl StripPolicyState {
    pub fn from_config(config: &StripConfig) -> Self {
        Self {
            enabled: config.enabled,
            tool: config.tool.clone(),
            gnu: config.gnu.clone(),
            llvm: config.llvm.clone(),
        }
    }

    pub fn to_config(&self, field: &str) -> Result<StripConfig> {
        let config = StripConfig {
            enabled: self.enabled,
            tool: self.tool.clone(),
            gnu: self.gnu.clone(),
            llvm: self.llvm.clone(),
        };
        config.validate(field)?;
        Ok(config)
    }
}

/// `state.json` 顶层 `strip` 字段。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StripState {
    pub product: StripPolicyState,
    pub build_environment: StripPolicyState,
}

impl Default for StripPolicyState {
    fn default() -> Self {
        Self::from_config(&StripConfig::default())
    }
}

impl StripState {
    pub fn from_configs(product: &StripConfig, build_environment: &StripConfig) -> Self {
        Self {
            product: StripPolicyState::from_config(product),
            build_environment: StripPolicyState::from_config(build_environment),
        }
    }
}

/// 校验并规范化一段 GNU strip 参数；空值和未知选项直接报错。
pub fn normalize_gnu_args(value: &str, field: &str) -> Result<String> {
    let tokens: Vec<&str> = value.split_whitespace().collect();
    if tokens.is_empty() {
        bail!("{field} 不能为空");
    }
    for token in &tokens {
        if !SUPPORTED_GNU_ARGS.contains(token) {
            bail!(
                "{field} 包含不支持的 GNU strip 选项 {token}（支持：{}）",
                SUPPORTED_GNU_ARGS.join("、")
            );
        }
    }
    Ok(tokens.join(" "))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Executable,
    SharedLibrary,
    StaticArchive,
}

/// 对安装前缀执行 Strip；未启用时直接返回。
pub fn run(prefix: &Path, policy: &StripConfig) -> Result<()> {
    run_with(prefix, policy, StaticMode::Configured).map(|_| ())
}

/// 静态库归档的 Strip 方式，由节点的有效 LTO 是否开启推出（[`crate::lto::Effective::static_strip`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticMode {
    /// LTO 关闭：按配置的 `static_library_args`；归档里出现 LLVM bitcode 成员时报错。
    Configured,
    /// LTO 开启：只用 [`LTO_STATIC_ARGS`]，保留 LTO 段；含 LLVM bitcode 成员的归档
    /// 不是 ELF，Strip 工具处理不了，整个归档跳过，原因作为说明返回给调用方写日志。
    LtoKeep,
}

/// LTO 时静态库固定用的参数：只去调试信息，保留 LTO 段（`.gnu.lto_*` / `.llvm.lto`），
/// 让这些 `.a` 之后被产品链接时仍能参与跨库 LTO。`--strip-unneeded` / `--strip-all`
/// 会删掉 LTO 链接需要的符号，LTO 时不能用。
pub const LTO_STATIC_ARGS: &str = "--strip-debug";

/// `lto` 决定静态库归档怎么处理（见 [`StaticMode`]）；
/// 可执行文件和共享库链完已是原生代码，照常按配置处理。
/// 返回跳过的归档说明（每个一行），由调用方写进节点的构建日志，不打印到终端。
pub fn run_with(prefix: &Path, policy: &StripConfig, lto: StaticMode) -> Result<Vec<String>> {
    if !policy.enabled {
        return Ok(Vec::new());
    }
    policy.validate("strip")?;
    validate_prefix(prefix)?;
    let meta = fs::symlink_metadata(prefix)
        .with_context(|| format!("读不到 Strip 前缀 {}", prefix.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        bail!("Strip 前缀不是普通目录：{}", prefix.display());
    }
    let strip = if policy.tool == LLVM_TOOL {
        find_llvm_strip()?
    } else {
        find_gnu_strip()?
    };
    let mut notes = Vec::new();
    scan_dir(prefix, &strip, policy, lto, &mut notes)?;
    Ok(notes)
}

fn validate_prefix(prefix: &Path) -> Result<()> {
    if prefix.as_os_str().is_empty()
        || !prefix.is_absolute()
        || prefix == Path::new("/")
        || prefix
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        bail!(
            "拒绝扫描不合法的 Strip 前缀：{}（要求绝对安装目录，不能是 / 或包含 ..）",
            prefix.display()
        );
    }
    Ok(())
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| {
            candidate.is_file()
                && fs::metadata(candidate)
                    .map(|meta| {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            meta.permissions().mode() & 0o111 != 0
                        }
                        #[cfg(not(unix))]
                        {
                            let _ = meta;
                            true
                        }
                    })
                    .unwrap_or(false)
        })
}

fn find_llvm_strip() -> Result<PathBuf> {
    let found = find_on_path("llvm-strip")
        .ok_or_else(|| anyhow!("当前构建环境找不到 llvm-strip（编译器族的 binutils 组为 llvm）"))?;
    let output = Command::new(&found)
        .arg("--version")
        .output()
        .with_context(|| format!("执行不了 {}", found.display()))?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !version.to_ascii_lowercase().contains("llvm") {
        let first = version.lines().next().unwrap_or("").trim();
        bail!("{} 不是 llvm-strip（版本输出：{}）", found.display(), first);
    }
    Ok(found)
}

fn find_gnu_strip() -> Result<PathBuf> {
    let found = find_on_path("strip")
        .ok_or_else(|| anyhow!("当前构建环境找不到 GNU strip（需要 GNU Binutils strip）"))?;
    let output = Command::new(&found)
        .arg("--version")
        .output()
        .with_context(|| format!("执行不了 {}", found.display()))?;
    if !output.status.success() {
        bail!(
            "{} --version 失败：{}",
            found.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let version = String::from_utf8_lossy(&output.stdout);
    let lower = version.to_ascii_lowercase();
    if !(lower.contains("gnu strip") || lower.contains("gnu binutils")) {
        let first = version.lines().next().unwrap_or("").trim();
        bail!(
            "{} 不是 GNU Binutils strip（版本输出：{}）；当前只支持 GNU strip",
            found.display(),
            first
        );
    }
    if parse_gnu_version(&version).is_none() {
        let first = version.lines().next().unwrap_or("").trim();
        bail!(
            "{} 的 GNU strip 版本无法解析（版本输出：{}）",
            found.display(),
            first
        );
    }
    Ok(found)
}

/// 从 GNU strip 版本输出中解析 `major.minor`，只用于识别和诊断，不进构建身份。
fn parse_gnu_version(text: &str) -> Option<(u32, u32)> {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let major_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'.' {
            continue;
        }
        let major = text.get(major_start..index)?.parse().ok()?;
        index += 1;
        let minor_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == minor_start {
            continue;
        }
        let minor = text.get(minor_start..index)?.parse().ok()?;
        return Some((major, minor));
    }
    None
}

fn scan_dir(
    dir: &Path,
    strip: &Path,
    policy: &StripConfig,
    lto: StaticMode,
    notes: &mut Vec<String>,
) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("读不到目录 {}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    for path in entries {
        let meta =
            fs::symlink_metadata(&path).with_context(|| format!("读不到 {}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            scan_dir(&path, strip, policy, lto, notes)?;
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Some(kind) = classify(&path)? else {
            continue;
        };
        let params = policy.params();
        let args = match kind {
            FileKind::Executable => params.executable_args.as_str(),
            FileKind::SharedLibrary => params.shared_library_args.as_str(),
            FileKind::StaticArchive => {
                let bitcode = match archive_bitcode_members(&path) {
                    Ok(count) => count,
                    Err(err) => {
                        // 不是标准 ar 归档（Go 工具链 testdata 里有旧格式/故意损坏的 .a），
                        // strip 也无法处理它，跳过并记录原因。
                        notes.push(format!("strip: {} 跳过（{err}）", path.display()));
                        continue;
                    }
                };
                match lto {
                    StaticMode::Configured if bitcode > 0 => bail!(
                        "{} 有 {bitcode} 个 LLVM bitcode 成员，但本节点没有启用 LTO；\
                         检查上游是否自己加了 -flto",
                        path.display()
                    ),
                    StaticMode::Configured => params.static_library_args.as_str(),
                    StaticMode::LtoKeep if bitcode > 0 => {
                        notes.push(format!(
                            "strip: {} 有 {bitcode} 个 LLVM bitcode 成员，不是 ELF，跳过（保留 LTO 内容）",
                            path.display()
                        ));
                        continue;
                    }
                    StaticMode::LtoKeep => LTO_STATIC_ARGS,
                }
            }
        };
        let output = Command::new(strip)
            .args(args.split_whitespace())
            .arg(&path)
            .output()
            .with_context(|| format!("执行 strip {} 失败", path.display()))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let detail = if !stderr.trim().is_empty() {
                stderr.trim()
            } else {
                stdout.trim()
            };
            bail!("strip {} 失败：{detail}", path.display());
        }
        // strip 可能重建临时文件；恢复原权限位。
        let _ = fs::set_permissions(&path, meta.permissions());
    }
    Ok(())
}

/// 统计 ar 归档里 LLVM bitcode 成员（文件头 `BC\xC0\xDE`）的个数。
///
/// 只读每个成员 60 字节的头和内容开头 4 字节，按头里的 size 跳到下一个成员，
/// 不读成员内容。跳过符号表（`/`、`/SYM64/`、`__.SYMDEF*`）和 GNU 长文件名表（`//`）；
/// BSD 长文件名（`#1/<len>`）的名字放在内容前面，先跳过名字再读文件头。
fn archive_bitcode_members(path: &Path) -> Result<usize> {
    use std::io::{Seek, SeekFrom};
    let mut file = fs::File::open(path).with_context(|| format!("读不到 {}", path.display()))?;
    let len = file.metadata()?.len();
    let mut offset = 8u64;
    let mut count = 0;
    while offset + 60 <= len {
        file.seek(SeekFrom::Start(offset))?;
        let mut header = [0u8; 60];
        file.read_exact(&mut header)
            .with_context(|| format!("读不到 {} 的归档成员头", path.display()))?;
        if &header[58..60] != b"`\n" {
            bail!("{} 的归档成员头损坏（偏移 {offset}）", path.display());
        }
        let size: u64 = std::str::from_utf8(&header[48..58])
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .with_context(|| {
                format!("{} 的归档成员大小无法解析（偏移 {offset}）", path.display())
            })?;
        let name = std::str::from_utf8(&header[..16]).unwrap_or("").trim_end();
        let data = offset + 60;
        let special = matches!(name, "/" | "//" | "/SYM64/") || name.starts_with("__.SYMDEF");
        if !special {
            let skip = name
                .strip_prefix("#1/")
                .and_then(|n| n.trim().parse::<u64>().ok())
                .unwrap_or(0);
            if size >= skip + 4 {
                file.seek(SeekFrom::Start(data + skip))?;
                let mut magic = [0u8; 4];
                file.read_exact(&mut magic)?;
                if &magic == b"BC\xC0\xDE" {
                    count += 1;
                }
            }
        }
        offset = data + size + (size & 1);
    }
    Ok(count)
}

fn host_elf_machine() -> Option<u16> {
    #[cfg(target_arch = "x86_64")]
    {
        Some(goblin::elf::header::EM_X86_64)
    }
    #[cfg(target_arch = "x86")]
    {
        Some(goblin::elf::header::EM_386)
    }
    #[cfg(target_arch = "aarch64")]
    {
        Some(goblin::elf::header::EM_AARCH64)
    }
    #[cfg(target_arch = "arm")]
    {
        Some(goblin::elf::header::EM_ARM)
    }
    #[cfg(not(any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "aarch64",
        target_arch = "arm"
    )))]
    {
        None
    }
}

fn classify(path: &Path) -> Result<Option<FileKind>> {
    let mut file = fs::File::open(path).with_context(|| format!("读不到 {}", path.display()))?;
    let mut head = [0u8; 8];
    let read = file
        .read(&mut head)
        .with_context(|| format!("读不到 {}", path.display()))?;
    if read == 8 && &head == b"!<thin>\n" {
        return Ok(None);
    }
    if read == 8 && &head == b"!<arch>\n" {
        return Ok(Some(FileKind::StaticArchive));
    }
    if read < 4 || &head[..4] != b"\x7fELF" {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("读不到 {}", path.display()))?;
    let elf = match Elf::parse(&bytes) {
        Ok(elf) => elf,
        Err(_) => return Ok(None),
    };
    // 宿主 binutils / llvm-strip 只认识本机架构的 ELF；Go 工具链等前缀里会带
    // 其他架构的测试数据（如 riscv64），不能拿给本机 strip 处理。
    if let Some(machine) = host_elf_machine()
        && elf.header.e_machine != machine
    {
        return Ok(None);
    }
    let kind = match elf.header.e_type {
        ET_EXEC => Some(FileKind::Executable),
        ET_DYN => {
            let has_interp = elf
                .program_headers
                .iter()
                .any(|header| header.p_type == PT_INTERP);
            let is_pie = elf
                .dynamic
                .as_ref()
                .is_some_and(|dynamic| dynamic.info.flags_1 & DF_1_PIE != 0);
            if has_interp || is_pie {
                Some(FileKind::Executable)
            } else {
                Some(FileKind::SharedLibrary)
            }
        }
        _ => None,
    };
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_parses_gnu_version() {
        assert_eq!(
            parse_gnu_version("GNU strip (GNU Binutils) 2.43\n"),
            Some((2, 43))
        );
        assert_eq!(
            parse_gnu_version(
                "GNU strip (GNU Binutils for Ubuntu) 2.42.90.20241201\nCopyright (C) 2024 Free Software Foundation, Inc.\n"
            ),
            Some((2, 42))
        );
        assert_eq!(
            parse_gnu_version("GNU strip (GNU Binutils) version 2.39\n"),
            Some((2, 39))
        );
        assert_eq!(parse_gnu_version("GNU strip (GNU Binutils)\n"), None);
    }

    #[test]
    fn validates_prefix_is_absolute_and_without_parent_segments() {
        let policy = StripConfig {
            enabled: true,
            ..Default::default()
        };
        for prefix in [
            Path::new(""),
            Path::new("/"),
            Path::new("relative/prefix"),
            Path::new("/tmp/../escape"),
        ] {
            let err = run(prefix, &policy).unwrap_err().to_string();
            assert!(
                err.contains("拒绝扫描不合法的 Strip 前缀"),
                "{prefix:?}: {err}"
            );
        }
    }

    #[test]
    fn validates_and_normalizes_gnu_args() {
        assert_eq!(
            normalize_gnu_args("  --strip-debug   --strip-unneeded ", "args").unwrap(),
            "--strip-debug --strip-unneeded"
        );
        assert!(normalize_gnu_args("", "args").is_err());
        assert!(normalize_gnu_args("--strip-all-extra", "args").is_err());
    }

    #[test]
    fn applies_field_level_overrides() {
        let base = StripConfig::default();
        let decl = StripDeclaration {
            enabled: Some(true),
            gnu: Some(GnuStripParamsDeclaration {
                executable_args: Some("--strip-debug".to_owned()),
                ..Default::default()
            }),
            llvm: Some(GnuStripParamsDeclaration {
                static_library_args: Some("--strip-all".to_owned()),
                ..Default::default()
            }),
        };
        let merged = apply_strip_declaration(&base, &decl);
        assert!(merged.enabled);
        assert_eq!(merged.gnu.executable_args, "--strip-debug");
        assert_eq!(merged.gnu.shared_library_args, "--strip-unneeded");
        assert_eq!(merged.gnu.static_library_args, "--strip-debug");
        assert_eq!(merged.llvm.static_library_args, "--strip-all");
        assert_eq!(merged.llvm.executable_args, "--strip-unneeded");
    }

    #[test]
    fn strips_elf_and_archive_but_skips_scripts_and_symlinks() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("phprt-strip-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("demo.c");
        fs::write(
            &source,
            "int demo(void) { return 42; }\nint main(void) { return demo() == 42 ? 0 : 1; }\n",
        )
        .unwrap();
        let app = dir.join("demo");
        assert!(
            Command::new("cc")
                .args(["-g", "-O0", "-o"])
                .arg(&app)
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let lib = dir.join("libdemo.so");
        assert!(
            Command::new("cc")
                .args(["-g", "-O0", "-shared", "-fPIC", "-o"])
                .arg(&lib)
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let obj = dir.join("demo.o");
        assert!(
            Command::new("cc")
                .args(["-g", "-O0", "-c", "-o"])
                .arg(&obj)
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let archive = dir.join("libdemo.a");
        assert!(
            Command::new("ar")
                .args(["rcs"])
                .arg(&archive)
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        let script = dir.join("run.sh");
        fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink(&app, dir.join("demo-link")).unwrap();
        let hardlink = dir.join("demo-hard");
        fs::hard_link(&app, &hardlink).unwrap();
        let mode_before = fs::metadata(&app).unwrap().permissions().mode();
        let sizes_before: Vec<u64> = [&app, &lib, &archive]
            .iter()
            .map(|path| fs::metadata(path).unwrap().len())
            .collect();
        let script_before = fs::read(&script).unwrap();

        let policy = StripConfig {
            enabled: true,
            ..Default::default()
        };
        run(&dir, &policy).unwrap();

        for (path, before) in [&app, &lib, &archive]
            .iter()
            .zip(sizes_before.iter().copied())
        {
            assert!(
                fs::metadata(path).unwrap().len() < before,
                "{} 没有被 strip",
                path.display()
            );
        }
        assert_eq!(
            fs::metadata(&app).unwrap().permissions().mode(),
            mode_before,
            "应保留文件权限"
        );
        assert_eq!(fs::read(&script).unwrap(), script_before);
        assert!(
            fs::symlink_metadata(dir.join("demo-link"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(fs::metadata(&hardlink).unwrap().len() < sizes_before[0]);
        assert_eq!(Command::new(&app).status().unwrap().code(), Some(0));

        // 未启用时不需要前缀存在，也不执行任何动作。
        let absent = dir.join("absent");
        assert!(run(&absent, &StripConfig::default()).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn identity_changes_with_policy_and_not_when_off() {
        let mut a = StripConfig::default();
        let off = a.identity_text();
        a.enabled = true;
        let on = a.identity_text();
        assert_ne!(off, on);
        a.gnu.executable_args = "--strip-debug".to_owned();
        let gnu = a.identity_text();
        assert_ne!(on, gnu);
        // llvm 参数只在选中 llvm 工具时进身份。
        a.llvm.executable_args = "--strip-all".to_owned();
        assert_eq!(gnu, a.identity_text());
        let llvm = a.with_tool(Some(LLVM_TOOL));
        assert!(llvm.identity_text().contains("tool=llvm"));
        assert!(llvm.identity_text().contains("executable_args=--strip-all"));
        assert_eq!(a.with_tool(Some("gnu")).identity_text(), gnu);
    }

    #[test]
    fn llvm_strip_shrinks_elf_when_available() {
        if find_on_path("llvm-strip").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("phprt-llvm-strip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("demo.c");
        fs::write(&source, "int main(void) { return 0; }\n").unwrap();
        let app = dir.join("demo");
        assert!(
            Command::new("cc")
                .args(["-g", "-O0", "-o"])
                .arg(&app)
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let before = fs::metadata(&app).unwrap().len();
        let policy = StripConfig {
            enabled: true,
            ..Default::default()
        }
        .with_tool(Some(LLVM_TOOL));
        run(&dir, &policy).unwrap();
        assert!(fs::metadata(&app).unwrap().len() < before);
        assert_eq!(Command::new(&app).status().unwrap().code(), Some(0));
        let _ = fs::remove_dir_all(&dir);
    }

    fn has_section(path: &Path, needle: &str) -> bool {
        let out = Command::new("readelf")
            .arg("-S")
            .arg(path)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(needle)
    }

    fn lto_archive_case(cc: &str, ar: &str, flags: &[&str], lto_section: &str, tool: Option<&str>) {
        if find_on_path(cc).is_none() || find_on_path(ar).is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("phprt-strip-lto-{cc}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.c");
        fs::write(&src, "int phprt_f(int x) { return x * 3; }\n").unwrap();
        let obj = dir.join("a.o");
        assert!(
            Command::new(cc)
                .args(flags)
                .args(["-g", "-O2", "-c", "-o"])
                .arg(&obj)
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let lib = dir.join("liba.a");
        assert!(
            Command::new(ar)
                .arg("rcs")
                .arg(&lib)
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        assert!(has_section(&lib, lto_section) && has_section(&lib, ".debug_info"));
        // 配置写了 --strip-all，LTO 时也只做 --strip-debug。
        let mut policy = StripConfig {
            enabled: true,
            ..Default::default()
        }
        .with_tool(tool);
        policy.gnu.static_library_args = "--strip-all".to_owned();
        policy.llvm.static_library_args = "--strip-all".to_owned();
        run_with(&dir, &policy, StaticMode::LtoKeep).unwrap();
        assert!(has_section(&lib, lto_section), "LTO 段必须保留");
        assert!(!has_section(&lib, ".debug_info"), "调试信息应去掉");
        // 剥过的库仍能参与 LTO 链接。
        let main = dir.join("m.c");
        fs::write(
            &main,
            "int phprt_f(int);\nint main(void) { return phprt_f(0); }\n",
        )
        .unwrap();
        let exe = dir.join("t");
        let ok = Command::new(cc)
            .args(flags)
            .arg(&main)
            .arg(&lib)
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap()
            .success();
        assert!(ok && Command::new(&exe).status().unwrap().success());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lto_static_archives_keep_lto_sections_and_drop_debug() {
        lto_archive_case(
            "gcc",
            "gcc-ar",
            &["-flto=auto", "-ffat-lto-objects"],
            ".gnu.lto_",
            None,
        );
        lto_archive_case(
            "clang",
            "llvm-ar",
            &["-flto=thin", "-ffat-lto-objects"],
            ".llvm.lto",
            Some(LLVM_TOOL),
        );
    }

    /// Clang 非 fat LTO 对象是纯 bitcode：LTO 开启时整个归档跳过、原样保留；
    /// LTO 关闭时报错。混合归档（bitcode + ELF）同样整体跳过。
    #[test]
    fn bitcode_archives_are_detected_and_skipped() {
        if find_on_path("clang").is_none() || find_on_path("llvm-ar").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("phprt-strip-bitcode-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.c");
        fs::write(&src, "int phprt_f(int x) { return x * 3; }\n").unwrap();
        let bc = dir.join("a.o");
        let elf = dir.join("b.o");
        let cc = |flags: &[&str], out: &Path| {
            assert!(
                Command::new("clang")
                    .args(flags)
                    .args(["-g", "-O2", "-c", "-o"])
                    .arg(out)
                    .arg(&src)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        cc(&["-flto=thin"], &bc);
        cc(&[], &elf);
        let lib = dir.join("liba.a");
        let mixed = dir.join("libmixed.a");
        let plain = dir.join("libplain.a");
        let ar = |out: &Path, objs: &[&Path]| {
            assert!(
                Command::new("llvm-ar")
                    .arg("rcs")
                    .arg(out)
                    .args(objs)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        ar(&lib, &[&bc]);
        ar(&mixed, &[&bc, &elf]);
        ar(&plain, &[&elf]);
        fs::remove_file(&bc).unwrap();
        fs::remove_file(&elf).unwrap();
        assert_eq!(archive_bitcode_members(&lib).unwrap(), 1);
        assert_eq!(archive_bitcode_members(&mixed).unwrap(), 1);
        assert_eq!(archive_bitcode_members(&plain).unwrap(), 0);
        let policy = StripConfig {
            enabled: true,
            ..Default::default()
        }
        .with_tool(Some(LLVM_TOOL));
        let before = (fs::read(&lib).unwrap(), fs::read(&mixed).unwrap());
        let notes = run_with(&dir, &policy, StaticMode::LtoKeep).unwrap();
        assert_eq!((fs::read(&lib).unwrap(), fs::read(&mixed).unwrap()), before);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes.iter().all(|note| note.contains("LLVM bitcode")),
            "{notes:?}"
        );
        assert!(
            !has_section(&plain, ".debug_info"),
            "纯 ELF 归档照常 --strip-debug"
        );
        let err = run_with(&dir, &policy, StaticMode::Configured)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("LLVM bitcode") && err.contains("没有启用 LTO"),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// gcc-ar 生成的 GNU 归档（含 `//` 长文件名表）不误判。
    #[test]
    fn gnu_archive_with_long_names_has_no_bitcode() {
        if find_on_path("gcc").is_none() || find_on_path("ar").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("phprt-strip-gnu-ar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a_very_long_object_file_name_for_gnu_ar.c");
        fs::write(&src, "int phprt_g(void) { return 1; }\n").unwrap();
        let obj = dir.join("a_very_long_object_file_name_for_gnu_ar.o");
        assert!(
            Command::new("gcc")
                .args(["-flto=auto", "-ffat-lto-objects", "-c", "-o"])
                .arg(&obj)
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let lib = dir.join("libg.a");
        assert!(
            Command::new("ar")
                .arg("rcs")
                .arg(&lib)
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(archive_bitcode_members(&lib).unwrap(), 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
