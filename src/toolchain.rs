//! 工具链：探测宿主编译器、按产品声明选档、给出该档的编译参数。
//!
//! 只做探测和参数合并，不下载 gcc、不启动容器。glibc / ld / binutils 不声明。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::recipe::{Target, ToolchainRange};
use crate::tools;

/// 实际编译器环境。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Facts {
    pub cc: String,
    pub gcc: String,
    pub cxx: String,
    pub gxx: String,
    pub triple: String,
    pub arch: String,
}

/// 选中的档位：facts + 这次该追加的编译参数。
#[derive(Debug, Clone)]
pub struct Resolved {
    pub facts: Facts,
    pub cflags: String,
    pub cxxflags: String,
    /// 档位的可读描述，如 `>= 14`，用于 plan / marker。
    pub gcc_band: String,
    pub gxx_band: String,
}

/// 本次编译器检查结果：解析成功的档位，或缺失的命令名。
#[derive(Debug, Clone, Default)]
pub struct Checked {
    pub resolved: Option<Resolved>,
    /// 不在 PATH 的编译器（实际命令名，如 `gcc` / `g++`）。
    pub missing: Vec<String>,
}

/// 构建实际使用的编译器：产品 profile 的 CC / CXX 优先，其次进程环境，最后 gcc / g++。
pub fn cc_name(product: &Target) -> String {
    env_or(product, "CC", "gcc")
}

pub fn cxx_name(product: &Target) -> String {
    env_or(product, "CXX", "g++")
}

fn env_or(product: &Target, key: &str, fallback: &str) -> String {
    product
        .profile
        .env
        .get(key)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var(key)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| fallback.to_owned())
}

/// 探测编译器版本、triple 和架构；C++ 只有声明了 gxx 才探测。
/// 命令不存在或输出解析不出时直接报错，不猜版本。
pub fn probe(product: &Target, with_cxx: bool) -> Result<Facts> {
    let cc = cc_name(product);
    let gcc = tools::probe_program(&cc, &["--version"])
        .with_context(|| format!("探测编译器 {cc} 失败"))?;
    let triple = tools::run_program(&cc, &["-dumpmachine"])
        .with_context(|| format!("探测编译器 {cc} 的 triple 失败"))?
        .trim()
        .to_owned();
    let arch = arch();

    let (cxx, gxx) = if with_cxx {
        let cxx = cxx_name(product);
        let gxx = tools::probe_program(&cxx, &["--version"])
            .with_context(|| format!("探测编译器 {cxx} 失败"))?;
        (cxx, gxx)
    } else {
        (String::new(), String::new())
    };

    Ok(Facts {
        cc,
        gcc,
        cxx,
        gxx,
        triple,
        arch,
    })
}

/// 产品声明了 toolchain 就选档；没声明返回 None（不检查、不加参数）。
pub fn resolve(product: &Target) -> Result<Option<Resolved>> {
    let Some(toolchain) = &product.toolchain else {
        return Ok(None);
    };
    let facts = probe(product, !toolchain.gxx.is_empty())?;

    let (gcc_band, cflags) = if toolchain.gcc.is_empty() {
        (String::new(), String::new())
    } else {
        let band = pick(&toolchain.gcc, &facts.gcc, "gcc", &product.name)?;
        (describe(band), band.cflags.trim().to_owned())
    };
    let (gxx_band, cxxflags) = if toolchain.gxx.is_empty() {
        (String::new(), String::new())
    } else {
        let band = pick(&toolchain.gxx, &facts.gxx, "gxx", &product.name)?;
        (describe(band), band.cxxflags.trim().to_owned())
    };

    Ok(Some(Resolved {
        facts,
        cflags,
        cxxflags,
        gcc_band,
        gxx_band,
    }))
}

/// 显式选择的编译器族已由 compiler::resolve_with 验证命令与冒烟测试；
/// 这里把它的探测事实套入产品 toolchain 档位。
///
/// `gcc` / `gxx` 档位只作用于 GCC 族，`clang` 档位只作用于 Clang 族；异族档位
/// 不生效。产品声明了当前族的档位而版本不在任何一档时报错。显式选择时即使
/// 产品没有 toolchain 声明也返回编译器事实，供 plan、构建身份和构建注入使用。
pub fn check_selected(product: &Target, selected: &crate::compiler::Selected) -> Result<Checked> {
    let facts = selected.facts();
    let mut cflags = String::new();
    let mut cxxflags = String::new();
    let mut gcc_band = String::new();
    let mut gxx_band = String::new();
    if let Some(toolchain) = &product.toolchain {
        match selected.family.as_str() {
            "gcc" => {
                if !toolchain.gcc.is_empty() {
                    let band = pick(&toolchain.gcc, &facts.gcc, "gcc", &product.name)?;
                    gcc_band = describe(band);
                    cflags = band.cflags.trim().to_owned();
                }
                if !toolchain.gxx.is_empty() {
                    let band = pick(&toolchain.gxx, &facts.gxx, "gxx", &product.name)?;
                    gxx_band = describe(band);
                    cxxflags = band.cxxflags.trim().to_owned();
                }
            }
            "clang" if !toolchain.clang.is_empty() => {
                let band = pick(&toolchain.clang, &facts.gcc, "clang", &product.name)?;
                gcc_band = describe(band);
                gxx_band = gcc_band.clone();
                cflags = band.cflags.trim().to_owned();
                cxxflags = band.cxxflags.trim().to_owned();
            }
            _ => {}
        }
    }
    Ok(Checked {
        resolved: Some(Resolved {
            facts,
            cflags,
            cxxflags,
            gcc_band,
            gxx_band,
        }),
        missing: Vec::new(),
    })
}

/// 产品声明了 toolchain 就检查；命令缺失时不探测，返回缺失清单。
///
/// 命令存在但版本不在任何档位里仍然报错：装包不一定能解决，不降级成提示。
pub fn check(product: &Target) -> Result<Checked> {
    let missing = missing_commands(product);
    if !missing.is_empty() {
        return Ok(Checked {
            resolved: None,
            missing,
        });
    }
    Ok(Checked {
        resolved: resolve(product)?,
        missing: Vec::new(),
    })
}

/// 只检查命令是否存在，不探测版本；返回实际命令名（`CC` / `CXX`）。
pub fn missing_commands(product: &Target) -> Vec<String> {
    let Some(toolchain) = &product.toolchain else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let cc = cc_name(product);
    if !tools::on_path(&cc) {
        out.push(cc);
    }
    if !toolchain.gxx.is_empty() {
        let cxx = cxx_name(product);
        if !out.contains(&cxx) && !tools::on_path(&cxx) {
            out.push(cxx);
        }
    }
    out
}

/// 依赖 / 工具节点声明的编译器要求：只检查存在和版本，不选档、不产生 flags。
///
/// `deps` 是本次要构建的 dep；`tools` 是本次要自建的 tool。tool 按宿主默认编译器
/// （`cc_name` / `cxx_name`）构建，不跟随显式选择的编译器族。返回缺失的命令名；
/// 版本不在声明范围里直接报错。
pub fn check_nodes(
    product: &Target,
    deps: &[&Target],
    tools: &[&Target],
    compiler: &crate::compiler::Resolved,
) -> Result<Vec<String>> {
    let mut missing: Vec<String> = Vec::new();
    let mut versions: std::collections::BTreeMap<String, String> = Default::default();
    let mut need = |program: &str,
                    ranges: &[ToolchainRange],
                    item: &str,
                    node: &str,
                    missing: &mut Vec<String>|
     -> Result<()> {
        if ranges.is_empty() {
            return Ok(());
        }
        if !tools::on_path(program) {
            if !missing.iter().any(|name| name == program) {
                missing.push(program.to_owned());
            }
            return Ok(());
        }
        let version = match versions.get(program) {
            Some(version) => version.clone(),
            None => {
                let version = tools::probe_program(program, &["--version"])
                    .with_context(|| format!("探测编译器 {program} 失败"))?;
                versions.insert(program.to_owned(), version.clone());
                version
            }
        };
        check_range(ranges, &version, item, node)
    };

    let host_cc = cc_name(product);
    let host_cxx = cxx_name(product);
    for node in tools {
        let Some(toolchain) = &node.toolchain else {
            continue;
        };
        let id = node.id();
        need(&host_cc, &toolchain.gcc, "gcc", &id, &mut missing)?;
        need(&host_cxx, &toolchain.gxx, "gxx", &id, &mut missing)?;
    }
    for node in deps {
        let Some(toolchain) = &node.toolchain else {
            continue;
        };
        let id = node.id();
        match compiler {
            crate::compiler::Resolved::Implicit => {
                need(&host_cc, &toolchain.gcc, "gcc", &id, &mut missing)?;
                need(&host_cxx, &toolchain.gxx, "gxx", &id, &mut missing)?;
            }
            crate::compiler::Resolved::Selected(selected) => match selected.family.as_str() {
                "gcc" => {
                    if !toolchain.gcc.is_empty() {
                        check_range(&toolchain.gcc, &selected.version, "gcc", &id)?;
                    }
                    if !toolchain.gxx.is_empty() {
                        check_range(&toolchain.gxx, &selected.cxx_version, "gxx", &id)?;
                    }
                }
                // Clang 的 C++ 编译器由选择时的冒烟测试保证存在；只声明 gxx 时不查版本。
                "clang" if !toolchain.clang.is_empty() => {
                    check_range(&toolchain.clang, &selected.version, "clang", &id)?;
                }
                _ => {}
            },
            // 显式选择的编译器不可用：缺失命令已经并入宿主提示。
            crate::compiler::Resolved::Unavailable { .. } => {}
        }
    }
    Ok(missing)
}

fn check_range(ranges: &[ToolchainRange], version: &str, item: &str, node: &str) -> Result<()> {
    if ranges
        .iter()
        .any(|range| crate::version::in_range(version, &range.min, &range.max))
    {
        return Ok(());
    }
    let declared = ranges.iter().map(describe).collect::<Vec<_>>().join("、");
    anyhow::bail!(
        "{node} 需要 {item} {declared}，实际 {item} {version} 不满足；\
         不下载、不安装，请换编译器"
    )
}

/// 探测当前默认编译器族（首期只识别 GCC / Clang 名称）并返回探测事实。
pub fn family(product: &Target) -> Result<(String, Facts)> {
    let facts = probe(product, false)?;
    let output = tools::run_program(&facts.cc, &["--version"])
        .with_context(|| format!("读取编译器 {} 的版本输出失败", facts.cc))?;
    let lower = output.to_ascii_lowercase();
    let family = if lower.contains("clang") {
        "clang"
    } else if lower.contains("gcc")
        || lower.contains("gnu compiler collection")
        || lower.contains("free software foundation")
    {
        "gcc"
    } else {
        let first = output.lines().next().unwrap_or("").trim();
        anyhow::bail!(
            "无法识别编译器 {} 的族（--version 输出：{}）；没有该族 LTO 配方",
            facts.cc,
            first
        );
    };
    Ok((family.to_owned(), facts))
}

/// 记录用的架构：`uname -m` 优先，取不到时用编译期常量。
pub fn arch() -> String {
    tools::run_program("uname", &["-m"])
        .map(|text| text.trim().to_owned())
        .ok()
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| std::env::consts::ARCH.to_owned())
}

fn pick<'a>(
    ranges: &'a [ToolchainRange],
    version: &str,
    item: &str,
    product: &str,
) -> Result<&'a ToolchainRange> {
    ranges
        .iter()
        .find(|range| crate::version::in_range(version, &range.min, &range.max))
        .ok_or_else(|| {
            let declared = ranges.iter().map(describe).collect::<Vec<_>>().join("、");
            anyhow::anyhow!(
                "产品 {product} 声明 {item} 档位 {declared}，实际 {item} {version} 不在任何一档里；\
                 不下载、不安装，请换编译器或补档位"
            )
        })
}

fn describe(range: &ToolchainRange) -> String {
    match (range.min.is_empty(), range.max.is_empty()) {
        (false, false) => format!(">= {} <= {}", range.min, range.max),
        (false, true) => format!(">= {}", range.min),
        (true, false) => format!("<= {}", range.max),
        (true, true) => "任意版本".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(min: &str, max: &str, cflags: &str) -> ToolchainRange {
        ToolchainRange {
            min: min.to_owned(),
            max: max.to_owned(),
            cflags: cflags.to_owned(),
            cxxflags: String::new(),
        }
    }

    #[test]
    fn bands_use_the_written_segments() {
        let ranges = vec![range("9", "13", ""), range("14", "", "-std=gnu17")];
        assert_eq!(pick(&ranges, "13.9.9", "gcc", "php").unwrap().cflags, "");
        assert_eq!(
            pick(&ranges, "15.3.1", "gcc", "php").unwrap().cflags,
            "-std=gnu17"
        );
        assert!(pick(&ranges, "8.9", "gcc", "php").is_err());
    }

    fn node(kind: crate::recipe::Kind, name: &str, toolchain: crate::recipe::Toolchain) -> Target {
        Target {
            kind,
            name: name.to_owned(),
            version: "1".to_owned(),
            toolchain: Some(toolchain),
            ..Default::default()
        }
    }

    fn gxx(min: &str) -> crate::recipe::Toolchain {
        crate::recipe::Toolchain {
            gxx: vec![range(min, "", "")],
            ..Default::default()
        }
    }

    fn product_with_cxx(cxx: &str) -> Target {
        let mut product = Target {
            kind: crate::recipe::Kind::Product,
            name: "demo".to_owned(),
            ..Default::default()
        };
        product.profile.env.insert("CXX".to_owned(), cxx.to_owned());
        product
    }

    /// 假编译器脚本：打印固定版本号，测试不依赖宿主装了什么。
    fn fake_compiler(name: &str, version: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("phprt-toolchain-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(
            &path,
            format!("#!/bin/sh\necho \"{name} (GCC) {version}\"\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn dep_gxx_reports_missing_command() {
        let product = product_with_cxx("/nonexistent/phprt-fake-g++");
        let dep = node(crate::recipe::Kind::Dep, "watcher", gxx("10"));
        let missing =
            check_nodes(&product, &[&dep], &[], &crate::compiler::Resolved::Implicit).unwrap();
        assert_eq!(missing, ["/nonexistent/phprt-fake-g++"]);
    }

    #[test]
    fn dep_gxx_version_out_of_range_names_the_node() {
        let cxx = fake_compiler("g++", "9.5.0");
        let product = product_with_cxx(cxx.to_str().unwrap());
        let dep = node(crate::recipe::Kind::Dep, "watcher", gxx("10"));
        let err = check_nodes(&product, &[&dep], &[], &crate::compiler::Resolved::Implicit)
            .unwrap_err()
            .to_string();
        assert!(err.contains("dep:watcher"), "{err}");
        let ok = node(crate::recipe::Kind::Dep, "ok", gxx("9"));
        assert!(
            check_nodes(&product, &[&ok], &[], &crate::compiler::Resolved::Implicit)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn tool_gxx_is_checked_and_undeclared_nodes_are_skipped() {
        let product = product_with_cxx("/nonexistent/phprt-fake-g++");
        let tool = node(crate::recipe::Kind::Tool, "patchelf", gxx("7"));
        let missing = check_nodes(
            &product,
            &[],
            &[&tool],
            &crate::compiler::Resolved::Implicit,
        )
        .unwrap();
        assert_eq!(missing, ["/nonexistent/phprt-fake-g++"]);
        let plain = Target {
            kind: crate::recipe::Kind::Dep,
            name: "zlib".to_owned(),
            ..Default::default()
        };
        assert!(
            check_nodes(
                &product,
                &[&plain],
                &[],
                &crate::compiler::Resolved::Implicit
            )
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn explicit_clang_with_only_gxx_passes() {
        let product = product_with_cxx("/nonexistent/phprt-fake-g++");
        let dep = node(crate::recipe::Kind::Dep, "watcher", gxx("10"));
        let selected = crate::compiler::Selected {
            family: "clang".to_owned(),
            cc: "clang".to_owned(),
            cxx: "clang++".to_owned(),
            version: "18.1.0".to_owned(),
            cxx_version: "18.1.0".to_owned(),
            triple: String::new(),
            arch: String::new(),
            binutils: String::new(),
            ar: String::new(),
            ranlib: String::new(),
            nm: String::new(),
            strip: String::new(),
            source: "cli".to_owned(),
            note: String::new(),
        };
        let resolved = crate::compiler::Resolved::Selected(Box::new(selected));
        assert!(
            check_nodes(&product, &[&dep], &[], &resolved)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn band_description_is_stable() {
        assert_eq!(describe(&range("9", "13", "")), ">= 9 <= 13");
        assert_eq!(describe(&range("14", "", "")), ">= 14");
        assert_eq!(describe(&range("", "8", "")), "<= 8");
    }
}
