//! Build Flow：把 recipe 声明的构建方式解释成 configure / 构建 / 清理命令。
//!
//! Kind 只决定节点角色；Flow 只决定源码怎么构建。Executor 只执行这里生成的
//! 命令，不再按 `Makefile` / `CMakeCache.txt` 猜清理方式。

use anyhow::Result;
use phprt_build::Cmd;
use serde::{Deserialize, Serialize};

use crate::recipe::Registry;
use crate::render::{self, Ctx};

/// recipe 声明的构建方式。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "flow", rename_all = "lowercase")]
pub enum BuildFlow {
    Autoconf(AutoconfFlow),
    Cmake(CmakeFlow),
    Script(ScriptFlow),
}

/// 标准 configure 脚本项目。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoconfFlow {
    /// configure 脚本名称，默认 `./configure`。
    #[serde(default = "default_script")]
    pub script: String,
    /// configure 参数，不包含程序名。
    #[serde(default)]
    pub configure: Vec<String>,
    /// configure 之后需要执行的命令。
    #[serde(default)]
    pub make: Vec<String>,
}

/// CMake 项目：源码目录外单独建构建目录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CmakeFlow {
    /// CMake 构建目录，默认 `{build}/cmake-build`。
    #[serde(default = "default_cmake_build_dir")]
    pub build_dir: String,
    /// 额外的 CMake 配置参数。
    #[serde(default)]
    pub configure: Vec<String>,
}

/// 不符合前两种固定骨架的项目：显式声明全部命令。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptFlow {
    /// configure 程序及参数，第一项是程序名；空列表表示没有 configure 阶段。
    #[serde(default)]
    pub configure: Vec<String>,
    /// 按声明顺序执行的构建命令。
    #[serde(default)]
    pub make: Vec<String>,
    /// 清理命令；空列表表示不清理。
    #[serde(default)]
    pub clean: Vec<String>,
}

fn default_script() -> String {
    "./configure".to_owned()
}

fn default_cmake_build_dir() -> String {
    "{build}/cmake-build".to_owned()
}

impl BuildFlow {
    /// 名称，用于错误信息和 plan。
    pub fn kind(&self) -> &'static str {
        match self {
            BuildFlow::Autoconf(_) => "autoconf",
            BuildFlow::Cmake(_) => "cmake",
            BuildFlow::Script(_) => "script",
        }
    }

    /// Flow 自己声明的 configure 参数（不含程序名，Script 除外）。
    pub fn configure(&self) -> &[String] {
        match self {
            BuildFlow::Autoconf(flow) => &flow.configure,
            BuildFlow::Cmake(flow) => &flow.configure,
            BuildFlow::Script(flow) => &flow.configure,
        }
    }

    pub fn configure_mut(&mut self) -> &mut Vec<String> {
        match self {
            BuildFlow::Autoconf(flow) => &mut flow.configure,
            BuildFlow::Cmake(flow) => &mut flow.configure,
            BuildFlow::Script(flow) => &mut flow.configure,
        }
    }
}

/// Flow 解释后的结果：Executor 只需要这组有序命令和清理命令。
#[derive(Debug, Clone, Default)]
pub struct FlowPlan {
    /// configure 命令；None 表示没有 configure 阶段。
    pub configure: Option<Cmd>,
    /// configure 之后的构建 / 安装命令。
    pub commands: Vec<Cmd>,
    /// 签名变化时执行的清理命令；空表示不清理。
    pub clean: Vec<Cmd>,
}

impl FlowPlan {
    /// plan 展示用的 configure 列表：第一项是程序名，其余是参数。
    pub fn configure_list(&self) -> Vec<String> {
        match &self.configure {
            Some(Cmd::Program { program, args }) => {
                let mut out = Vec::with_capacity(args.len() + 1);
                out.push(program.clone());
                out.extend(args.iter().cloned());
                out
            }
            Some(Cmd::Shell(line)) => vec![line.clone()],
            None => Vec::new(),
        }
    }

    /// plan 展示用的构建命令行。
    pub fn make_lines(&self) -> Vec<String> {
        self.commands.iter().map(Cmd::display).collect()
    }

    /// 产品参数合并后去重；保持首次出现的顺序。
    pub fn dedupe_configure_args(&mut self) {
        if let Some(Cmd::Program { args, .. }) = &mut self.configure {
            render::dedupe(args);
        }
    }
}

/// 唯一的解释入口：把 Flow 和额外参数变成 configure / 构建 / 清理命令。
///
/// `configure_args` 是调用方已经展开好的额外参数（如 dep 的 feature 参数、
/// 产品的组件参数）；Flow 自己声明的参数在这里展开。
pub fn explain(
    flow: &BuildFlow,
    configure_args: &[String],
    ctx: &Ctx<'_>,
    reg: &Registry,
) -> Result<FlowPlan> {
    match flow {
        BuildFlow::Autoconf(flow) => {
            let mut args = expand_all(&flow.configure, ctx, reg)?;
            args.extend(configure_args.iter().cloned());
            let mut commands = Vec::with_capacity(flow.make.len());
            for line in &flow.make {
                commands.push(Cmd::Shell(render::expand(line, ctx, reg)?));
            }
            Ok(FlowPlan {
                configure: Some(Cmd::Program {
                    program: render::expand(&flow.script, ctx, reg)?,
                    args,
                }),
                commands,
                clean: vec![Cmd::Shell("make distclean".to_owned())],
            })
        }
        BuildFlow::Cmake(flow) => {
            let build_dir = render::expand(&flow.build_dir, ctx, reg)?;
            let mut args = vec![
                "-S".to_owned(),
                ctx.build.clone(),
                "-B".to_owned(),
                build_dir.clone(),
                format!("-DCMAKE_INSTALL_PREFIX={}", ctx.prefix),
            ];
            args.extend(expand_all(&flow.configure, ctx, reg)?);
            args.extend(configure_args.iter().cloned());
            Ok(FlowPlan {
                configure: Some(Cmd::Program {
                    program: "cmake".to_owned(),
                    args,
                }),
                commands: vec![
                    Cmd::Shell(format!("cmake --build {}", render::shell_quote(&build_dir))),
                    Cmd::Shell(format!(
                        "cmake --install {}",
                        render::shell_quote(&build_dir)
                    )),
                ],
                clean: vec![Cmd::Shell(format!(
                    "rm -rf {}",
                    render::shell_quote(&build_dir)
                ))],
            })
        }
        BuildFlow::Script(flow) => {
            let mut args = expand_all(&flow.configure, ctx, reg)?;
            let configure = if args.is_empty() {
                None
            } else {
                let program = args.remove(0);
                args.extend(configure_args.iter().cloned());
                Some(Cmd::Program { program, args })
            };
            let mut commands = Vec::with_capacity(flow.make.len());
            for line in &flow.make {
                commands.push(Cmd::Shell(render::expand(line, ctx, reg)?));
            }
            let mut clean = Vec::with_capacity(flow.clean.len());
            for line in &flow.clean {
                clean.push(Cmd::Shell(render::expand(line, ctx, reg)?));
            }
            Ok(FlowPlan {
                configure,
                commands,
                clean,
            })
        }
    }
}

fn expand_all(args: &[String], ctx: &Ctx<'_>, reg: &Registry) -> Result<Vec<String>> {
    args.iter()
        .map(|arg| render::expand(arg, ctx, reg))
        .collect()
}
