//! Build Flow：把 recipe 声明的构建方式解释成 configure / 构建命令。
//!
//! Kind 只决定节点角色；Flow 只决定源码怎么构建。Executor 只执行这里生成的
//! 命令，不按 `Makefile` / `CMakeCache.txt` 猜清理方式。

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
    Meson(MesonFlow),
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
}

/// Meson 项目：源码目录外单独建构建目录，`meson setup` / `compile` / `install`。
///
/// 编译和链接参数只来自环境（`CC` / `CFLAGS` / `LDFLAGS` 等，setup 时读取）：
/// phprt 固定传 `--buildtype=plain`，Meson 不再自己加优化和调试参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MesonFlow {
    /// Meson 构建目录，默认 `{build}/meson-build`；可以写 `{variant}`，同 CMake。
    #[serde(default = "default_meson_build_dir")]
    pub build_dir: String,
    /// `meson setup` 之前在源码目录执行的命令，如裁掉不需要的 `subdir(...)`。
    /// 必须幂等：中断续跑时会再执行一次。
    #[serde(default)]
    pub prepare: Vec<String>,
    /// 额外的 setup 参数（`-D...`）。
    #[serde(default)]
    pub configure: Vec<String>,
    /// `meson compile` 的目标名；空表示编译全部默认目标。
    #[serde(default)]
    pub targets: Vec<String>,
    /// `meson install --tags`；空表示安装全部。
    #[serde(default)]
    pub install_tags: Vec<String>,
    /// shared 库形态声明；没写表示不支持按 shared 选择。
    #[serde(default)]
    pub shared: Option<BuildType>,
    /// static 库形态声明；没写表示不支持按 static 选择。
    #[serde(default, rename = "static")]
    pub static_: Option<BuildType>,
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
    /// shared 库形态声明；没写表示不支持按 shared 选择。
    #[serde(default)]
    pub shared: Option<BuildType>,
    /// static 库形态声明；没写表示不支持按 static 选择。
    #[serde(default, rename = "static")]
    pub static_: Option<BuildType>,
}

fn default_script() -> String {
    "./configure".to_owned()
}

fn default_cmake_build_dir() -> String {
    "{build}/cmake-build".to_owned()
}

fn default_meson_build_dir() -> String {
    "{build}/meson-build".to_owned()
}

impl BuildFlow {
    /// 名称，用于错误信息和 plan。
    pub fn kind(&self) -> &'static str {
        match self {
            BuildFlow::Autoconf(_) => "autoconf",
            BuildFlow::Cmake(_) => "cmake",
            BuildFlow::Meson(_) => "meson",
            BuildFlow::Script(_) => "script",
        }
    }

    /// Flow 自己声明的 configure 参数（不含程序名，Script 除外）。
    pub fn configure(&self) -> &[String] {
        match self {
            BuildFlow::Autoconf(flow) => &flow.configure,
            BuildFlow::Cmake(flow) => &flow.configure,
            BuildFlow::Meson(flow) => &flow.configure,
            BuildFlow::Script(flow) => &flow.configure,
        }
    }

    pub fn configure_mut(&mut self) -> &mut Vec<String> {
        match self {
            BuildFlow::Autoconf(flow) => &mut flow.configure,
            BuildFlow::Cmake(flow) => &mut flow.configure,
            BuildFlow::Meson(flow) => &mut flow.configure,
            BuildFlow::Script(flow) => &mut flow.configure,
        }
    }

    /// 某种库形态的声明；`name` 是 `shared` 或 `static`。
    pub fn build_type(&self, name: &str) -> Option<&BuildType> {
        match name {
            "shared" => match self {
                BuildFlow::Autoconf(flow) => flow.shared.as_ref(),
                BuildFlow::Cmake(flow) => flow.shared.as_ref(),
                BuildFlow::Meson(flow) => flow.shared.as_ref(),
                BuildFlow::Script(flow) => flow.shared.as_ref(),
            },
            "static" => match self {
                BuildFlow::Autoconf(flow) => flow.static_.as_ref(),
                BuildFlow::Cmake(flow) => flow.static_.as_ref(),
                BuildFlow::Meson(flow) => flow.static_.as_ref(),
                BuildFlow::Script(flow) => flow.static_.as_ref(),
            },
            _ => None,
        }
    }

    /// 该形态的产物；没声明时为空。
    pub fn build_type_artifacts(&self, name: &str) -> &[String] {
        self.build_type(name)
            .map(|kind| kind.artifacts.as_slice())
            .unwrap_or(&[])
    }

    /// 选中形态的产物列表。
    pub fn artifacts_for(&self, name: &str) -> Vec<String> {
        self.build_type_artifacts(name).to_vec()
    }

    /// 把选中的形态物化进 configure。
    ///
    /// - shared：`shared.on + static.off`
    /// - static：`static.on + shared.off`
    ///
    /// 只追加、不删除 recipe 的基础参数；基础参数只放两种形态共用的选项。
    pub fn apply_build_type(&mut self, name: &str) -> Result<()> {
        if !matches!(name, "shared" | "static") {
            anyhow::bail!("未知的构建方式 {name}，只能是 shared 或 static");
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
    /// 只有 CMake / Meson 有独立构建目录；没写占位符时不变。
    pub fn apply_variant_build_dir(&mut self, variant: &str) {
        match self {
            BuildFlow::Cmake(flow) => flow.build_dir = flow.build_dir.replace("{variant}", variant),
            BuildFlow::Meson(flow) => flow.build_dir = flow.build_dir.replace("{variant}", variant),
            _ => {}
        }
    }
}

/// Flow 解释后的结果：Executor 只需要这组有序命令。
#[derive(Debug, Clone, Default)]
pub struct FlowPlan {
    /// configure 之前在源码目录执行的命令（Meson 的 prepare）；其他 Flow 为空。
    pub prepare: Vec<Cmd>,
    /// configure 命令；None 表示没有 configure 阶段。
    pub configure: Option<Cmd>,
    /// configure 之后的构建 / 安装命令。
    pub commands: Vec<Cmd>,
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

    /// plan 展示用的构建命令行；prepare 排在最前（执行时在 configure 之前）。
    pub fn make_lines(&self) -> Vec<String> {
        self.prepare
            .iter()
            .chain(self.commands.iter())
            .map(Cmd::display)
            .collect()
    }

    /// 产品参数合并后去重；保持首次出现的顺序。
    pub fn dedupe_configure_args(&mut self) {
        if let Some(Cmd::Program { args, .. }) = &mut self.configure {
            render::dedupe(args);
        }
    }
}

/// 唯一的解释入口：把 Flow 和额外参数变成 configure / 构建命令。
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
                prepare: Vec::new(),
                configure: Some(Cmd::Program {
                    program: render::expand(&flow.script, ctx, reg)?,
                    args,
                }),
                commands,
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
                prepare: Vec::new(),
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
            })
        }
        BuildFlow::Meson(flow) => {
            let build_dir = render::expand(&flow.build_dir, ctx, reg)?;
            let mut prepare = Vec::with_capacity(flow.prepare.len());
            for line in &flow.prepare {
                prepare.push(Cmd::Shell(render::expand(line, ctx, reg)?));
            }
            let mut args = vec![
                "setup".to_owned(),
                "--reconfigure".to_owned(),
                build_dir.clone(),
                ctx.build.clone(),
                format!("--prefix={}", ctx.prefix),
                "--libdir=lib".to_owned(),
                "--buildtype=plain".to_owned(),
            ];
            args.extend(expand_all(&flow.configure, ctx, reg)?);
            args.extend(configure_args.iter().cloned());
            let quoted = render::shell_quote(&build_dir);
            let mut compile = format!("meson compile -C {quoted}");
            for target in &flow.targets {
                compile.push(' ');
                compile.push_str(&render::shell_quote(target));
            }
            let mut install = format!("meson install -C {quoted} --no-rebuild");
            if !flow.install_tags.is_empty() {
                install.push_str(" --tags ");
                install.push_str(&render::shell_quote(&flow.install_tags.join(",")));
            }
            Ok(FlowPlan {
                prepare,
                configure: Some(Cmd::Program {
                    program: "meson".to_owned(),
                    args,
                }),
                commands: vec![Cmd::Shell(compile), Cmd::Shell(install)],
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
            Ok(FlowPlan {
                prepare: Vec::new(),
                configure,
                commands,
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
    pub plan: FlowPlan,
}

/// 按一个变体解释 Flow。
pub fn explain_variant(
    flow: &BuildFlow,
    variant: crate::variant::Variant,
    configure_args: &[String],
    ctx: &Ctx<'_>,
    reg: &Registry,
) -> Result<ResolvedFlow> {
    let name = variant.as_str();
    let mut selected = flow.clone();
    selected.apply_build_type(name)?;
    selected.apply_variant_build_dir(name);
    Ok(ResolvedFlow {
        plan: explain(&selected, configure_args, ctx, reg)?,
    })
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
            shared: None,
            static_: None,
        });
        let err = flow.apply_build_type("static").unwrap_err().to_string();
        assert!(err.contains("没有声明 static"), "{err}");
    }
    #[test]
    fn script_flow_rejects_clean_field() {
        let json = r#"{"flow":"script","make":["make"],"clean":["make clean"]}"#;
        assert!(
            serde_json::from_str::<BuildFlow>(json).is_err(),
            "script flow 不再接受 clean"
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
        });
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".to_owned(),
            build_root: "/r".to_owned(),
            prefix: "/p".to_owned(),
            deps: Default::default(),
            deps_dir: "/o".to_owned(),
            inputs: Default::default(),
            package_dir: String::new(),
        };
        let reg = Registry::default();
        let shared = explain_variant(&flow, crate::variant::Variant::Shared, &[], &ctx, &reg)
            .unwrap()
            .plan
            .configure_list();
        assert!(
            shared.iter().any(|arg| arg == "/b/cmake-build-shared"),
            "{shared:?}"
        );
        let static_ = explain_variant(&flow, crate::variant::Variant::Static, &[], &ctx, &reg)
            .unwrap()
            .plan
            .configure_list();
        assert!(
            static_.iter().any(|arg| arg == "/b/cmake-build-static"),
            "{static_:?}"
        );
    }
}
