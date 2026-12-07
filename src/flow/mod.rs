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

/// 一种库形态的声明：选择它时追加的参数和产出的产物。
///
/// `on` 是选中该形态时追加的参数，`off` 是选中另一种形态时追加的参数。
/// 参数按上游真实选项填写，phprt 不自动生成。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildType {
    /// 选中该形态时追加的 configure 参数。
    #[serde(default)]
    pub on: Vec<String>,
    /// 选中另一种形态时追加的 configure 参数（如 `--disable-shared`）。
    #[serde(default)]
    pub off: Vec<String>,
    /// 该形态的产物（相对安装前缀）。
    #[serde(default)]
    pub artifacts: Vec<String>,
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
    /// shared 库形态声明；没写表示不支持按 shared 选择。
    #[serde(default)]
    pub shared: Option<BuildType>,
    /// static 库形态声明；没写表示不支持按 static 选择。
    #[serde(default, rename = "static")]
    pub static_: Option<BuildType>,
    /// 一次 configure 只能产一种库；`static+shared` 必须分两遍构建。
    #[serde(default)]
    pub separate_builds: bool,
}

/// CMake 项目：源码目录外单独建构建目录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CmakeFlow {
    /// CMake 构建目录，默认 `{build}/cmake-build`。
    ///
    /// 可以写 `{variant}`，解释时换成 `shared` / `static` / `default`，
    /// 让两遍构建各用独立目录。
    #[serde(default = "default_cmake_build_dir")]
    pub build_dir: String,
    /// 额外的 CMake 配置参数。
    #[serde(default)]
    pub configure: Vec<String>,
    /// shared 库形态声明；没写表示不支持按 shared 选择。
    #[serde(default)]
    pub shared: Option<BuildType>,
    /// static 库形态声明；没写表示不支持按 static 选择。
    #[serde(default, rename = "static")]
    pub static_: Option<BuildType>,
    /// 一次 configure 只能产一种库；`static+shared` 必须分两遍构建。
    #[serde(default)]
    pub separate_builds: bool,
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
    /// shared 库形态声明；没写表示不支持按 shared 选择。
    #[serde(default)]
    pub shared: Option<BuildType>,
    /// static 库形态声明；没写表示不支持按 static 选择。
    #[serde(default, rename = "static")]
    pub static_: Option<BuildType>,
    /// 一次 configure 只能产一种库；`static+shared` 必须分两遍构建。
    #[serde(default)]
    pub separate_builds: bool,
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

    /// 某种库形态的声明；`name` 是 `shared` 或 `static`。
    pub fn build_type(&self, name: &str) -> Option<&BuildType> {
        match name {
            "shared" => match self {
                BuildFlow::Autoconf(flow) => flow.shared.as_ref(),
                BuildFlow::Cmake(flow) => flow.shared.as_ref(),
                BuildFlow::Script(flow) => flow.shared.as_ref(),
            },
            "static" => match self {
                BuildFlow::Autoconf(flow) => flow.static_.as_ref(),
                BuildFlow::Cmake(flow) => flow.static_.as_ref(),
                BuildFlow::Script(flow) => flow.static_.as_ref(),
            },
            _ => None,
        }
    }

    /// 该形态的产物；没声明时为空。`static+shared` 取两种形态的并集。
    pub fn build_type_artifacts(&self, name: &str) -> &[String] {
        self.build_type(name)
            .map(|kind| kind.artifacts.as_slice())
            .unwrap_or(&[])
    }

    /// recipe 是否声明了两次构建：一次 configure 只能产一种库。
    pub fn separate_builds(&self) -> bool {
        match self {
            BuildFlow::Autoconf(flow) => flow.separate_builds,
            BuildFlow::Cmake(flow) => flow.separate_builds,
            BuildFlow::Script(flow) => flow.separate_builds,
        }
    }

    /// 选中形态的产物列表，展开 `static+shared` 的并集。
    pub fn artifacts_for(&self, name: &str) -> Vec<String> {
        if name == "static+shared" {
            let mut out = self.build_type_artifacts("shared").to_vec();
            out.extend(self.build_type_artifacts("static").iter().cloned());
            out
        } else {
            self.build_type_artifacts(name).to_vec()
        }
    }

    /// 把选中的形态物化进 configure。
    ///
    /// - shared：`shared.on + static.off`
    /// - static：`static.on + shared.off`
    /// - static+shared：`shared.on + static.on`，不追加任何 off
    ///
    /// 只有 `separate_builds = True` 的 recipe 才由 `explain_selected` 拆成两个变体。
    /// 只追加、不删除 recipe 的基础参数；基础参数只放两种形态共用的选项。
    pub fn apply_build_type(&mut self, name: &str) -> Result<()> {
        if name == "static+shared" {
            if self.separate_builds() {
                anyhow::bail!("recipe 声明了 separate_builds，static+shared 必须拆成两遍");
            }
            let (Some(shared), Some(static_)) =
                (self.build_type("shared"), self.build_type("static"))
            else {
                anyhow::bail!("recipe 没有同时声明 shared / static");
            };
            let mut args = shared.on.clone();
            args.extend(static_.on.clone());
            self.configure_mut().extend(args);
            return Ok(());
        }
        if !matches!(name, "shared" | "static") {
            anyhow::bail!(
                "未知的构建方式 {name}，单个变体只能是 shared 或 static（static+shared 按 recipe 声明处理）"
            );
        }
        let own = self
            .build_type(name)
            .ok_or_else(|| anyhow::anyhow!("recipe 没有声明 {name} 构建方式"))?
            .on
            .clone();
        let other = if name == "shared" { "static" } else { "shared" };
        let other_off = self
            .build_type(other)
            .map(|kind| kind.off.clone())
            .unwrap_or_default();
        self.configure_mut().extend(own);
        self.configure_mut().extend(other_off);
        Ok(())
    }

    /// 把 `build_dir` 里的 `{variant}` 换成具体变体名。
    ///
    /// 只有 CMake 有独立构建目录；没写占位符时不变。
    pub fn apply_variant_build_dir(&mut self, variant: &str) {
        if let BuildFlow::Cmake(flow) = self {
            flow.build_dir = flow.build_dir.replace("{variant}", variant);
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

/// 一种库形态解释后的一组命令。
#[derive(Debug, Clone)]
pub struct ResolvedFlow {
    /// `shared` / `static` / `static+shared`；没有库形态时为空。
    pub name: String,
    pub plan: FlowPlan,
}

/// 按选中的库形态解释 Flow；`static+shared` 可能返回一组或两组命令。
///
/// - 默认：一次构建，`shared.on + static.on`。
/// - `separate_builds = True`：按 shared / static 两个变体各跑一遍，先 shared 后
///   static；每遍构建前由调用方插入该变体的 clean。
pub fn explain_selected(
    flow: &BuildFlow,
    selection: &str,
    configure_args: &[String],
    ctx: &Ctx<'_>,
    reg: &Registry,
) -> Result<Vec<ResolvedFlow>> {
    if selection.is_empty() {
        let mut variant = flow.clone();
        variant.apply_variant_build_dir("default");
        return Ok(vec![ResolvedFlow {
            name: String::new(),
            plan: explain(&variant, configure_args, ctx, reg)?,
        }]);
    }
    if selection == "static+shared" && flow.separate_builds() {
        let names: Vec<&str> = ["shared", "static"]
            .into_iter()
            .filter(|name| flow.build_type(name).is_some())
            .collect();
        if names.is_empty() {
            anyhow::bail!("recipe 没有声明 shared / static，无法构建 static+shared");
        }
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let mut variant = flow.clone();
            variant.apply_build_type(name)?;
            variant.apply_variant_build_dir(name);
            out.push(ResolvedFlow {
                name: name.to_owned(),
                plan: explain(&variant, configure_args, ctx, reg)?,
            });
        }
        return Ok(out);
    }
    let mut variant = flow.clone();
    variant.apply_build_type(selection)?;
    variant.apply_variant_build_dir(if selection == "static+shared" {
        "both"
    } else {
        selection
    });
    Ok(vec![ResolvedFlow {
        name: selection.to_owned(),
        plan: explain(&variant, configure_args, ctx, reg)?,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed() -> BuildFlow {
        BuildFlow::Autoconf(AutoconfFlow {
            script: "./configure".to_owned(),
            configure: vec!["--prefix={prefix}".to_owned()],
            make: vec![],
            shared: Some(BuildType {
                on: vec![],
                off: vec!["--disable-shared".to_owned()],
                artifacts: vec!["lib/libdemo.so".to_owned()],
            }),
            static_: Some(BuildType {
                on: vec!["--enable-static".to_owned()],
                off: vec!["--disable-static".to_owned()],
                artifacts: vec!["lib/libdemo.a".to_owned()],
            }),
            separate_builds: false,
        })
    }

    #[test]
    fn shared_appends_the_other_types_off_args() {
        let mut flow = typed();
        flow.apply_build_type("shared").unwrap();
        assert_eq!(
            flow.configure(),
            &[
                "--prefix={prefix}".to_owned(),
                "--disable-static".to_owned()
            ]
        );
        assert_eq!(flow.build_type_artifacts("shared"), ["lib/libdemo.so"]);
    }

    #[test]
    fn static_appends_on_args_and_shared_off_args() {
        let mut flow = typed();
        flow.apply_build_type("static").unwrap();
        assert_eq!(
            flow.configure(),
            &[
                "--prefix={prefix}".to_owned(),
                "--enable-static".to_owned(),
                "--disable-shared".to_owned(),
            ]
        );
        assert_eq!(flow.build_type_artifacts("static"), ["lib/libdemo.a"]);
    }

    #[test]
    fn an_undeclared_type_is_an_error() {
        let mut flow = typed();
        let err = flow.apply_build_type("both").unwrap_err().to_string();
        assert!(err.contains("未知的构建方式"), "{err}");

        let mut flow = BuildFlow::Script(ScriptFlow {
            configure: vec![],
            make: vec![],
            clean: vec![],
            shared: None,
            static_: None,
            separate_builds: false,
        });
        let err = flow.apply_build_type("static").unwrap_err().to_string();
        assert!(err.contains("没有声明 static"), "{err}");
    }
    #[test]
    fn static_shared_combines_on_by_default() {
        let flow = typed();
        let ctx = Ctx {
            tree: "/t",
            build: "/b".to_owned(),
            build_root: "/r".to_owned(),
            prefix: "/p".to_owned(),
            deps: Default::default(),
            deps_dir: "/o".to_owned(),
            inputs: Default::default(),
        };
        let reg = Registry::default();
        let plans = explain_selected(&flow, "static+shared", &[], &ctx, &reg).unwrap();
        assert_eq!(plans.len(), 1);
        assert_eq!(
            plans[0].plan.configure_list(),
            ["./configure", "--prefix=/p", "--enable-static"]
        );
    }

    #[test]
    fn static_shared_runs_two_variants_when_separate_builds() {
        let mut flow = typed();
        if let BuildFlow::Autoconf(f) = &mut flow {
            f.separate_builds = true;
        }
        let ctx = Ctx {
            tree: "/t",
            build: "/b".to_owned(),
            build_root: "/r".to_owned(),
            prefix: "/p".to_owned(),
            deps: Default::default(),
            deps_dir: "/o".to_owned(),
            inputs: Default::default(),
        };
        let reg = Registry::default();
        let plans = explain_selected(&flow, "static+shared", &[], &ctx, &reg).unwrap();
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].name, "shared");
        assert_eq!(plans[1].name, "static");
        assert_eq!(
            plans[0].plan.configure_list(),
            ["./configure", "--prefix=/p", "--disable-static"]
        );
        assert_eq!(
            plans[1].plan.configure_list(),
            [
                "./configure",
                "--prefix=/p",
                "--enable-static",
                "--disable-shared"
            ]
        );
    }

    #[test]
    fn cmake_variant_placeholder_splits_build_dirs() {
        let flow = BuildFlow::Cmake(CmakeFlow {
            build_dir: "{build}/cmake-build-{variant}".to_owned(),
            configure: vec![],
            shared: Some(BuildType {
                on: vec!["-DBUILD_SHARED_LIBS=ON".to_owned()],
                off: vec![],
                artifacts: vec!["lib/libdemo.so".to_owned()],
            }),
            static_: Some(BuildType {
                on: vec!["-DBUILD_SHARED_LIBS=OFF".to_owned()],
                off: vec![],
                artifacts: vec!["lib/libdemo.a".to_owned()],
            }),
            separate_builds: true,
        });
        let ctx = Ctx {
            tree: "/t",
            build: "/b".to_owned(),
            build_root: "/r".to_owned(),
            prefix: "/p".to_owned(),
            deps: Default::default(),
            deps_dir: "/o".to_owned(),
            inputs: Default::default(),
        };
        let reg = Registry::default();
        let plans = explain_selected(&flow, "static+shared", &[], &ctx, &reg).unwrap();
        assert_eq!(plans.len(), 2);
        let shared = plans[0].plan.configure_list();
        assert!(
            shared.iter().any(|arg| arg == "/b/cmake-build-shared"),
            "{shared:?}"
        );
        let static_ = plans[1].plan.configure_list();
        assert!(
            static_.iter().any(|arg| arg == "/b/cmake-build-static"),
            "{static_:?}"
        );
        let single = explain_selected(&flow, "static", &[], &ctx, &reg).unwrap();
        let single = single[0].plan.configure_list();
        assert!(
            single.iter().any(|arg| arg == "/b/cmake-build-static"),
            "{single:?}"
        );
    }
}
