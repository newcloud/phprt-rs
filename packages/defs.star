"""phprt recipe 的公共构造函数。

约定：每个 recipe 文件在顶层定义一个全局变量 TARGET：

    TARGET = dep(...) / component(...) / product(...)
    TARGET = target          # def target(ctx): ...

构造函数只返回 dict，由 Rust 侧校验字段、注入版本并解析依赖。
recipe 里不执行命令、不访问网络、不读写文件。

可选的原生平台声明（不写就是不限制）：

    PLATFORM = 'cfg(target_os = "linux")'          # 整个 recipe
    LINES = {"1.0": {"platform": 'cfg(target_arch = "x86_64")', ...}}
    feature(requires = {"platform": 'cfg(target_arch = "x86_64")'})

只允许 target_arch / target_os / target_family / target_pointer_width /
target_endian / unix / windows；发行版条件留给 bundle。
"""


def feature(
    needs = [],
    configure = [],
    configure_options = {},
    disable = [],
    make = [],
    tools = [],
    requires = {},
    artifacts = [],
    verify = [],
    desc = "",
):
    """一个可选 feature。

    dep 的 feature：由组件 spec 的 dep:NAME[feature] 打开，needs 是它额外需要的库，
    disable 是 feature 未启用时应用的参数，用来显式关掉上游的自动探测；make 是
    feature 启用后追加在基础 Flow 之后的构建 / 安装命令。

    configure_options 是「选项名 -> 参数值列表」：同一个选项的多个值会合并成一条
    参数（如 nginx 的单值 --with-ld-opt），只用于产品 feature。

    component 的 feature：由 --component NAME=feature:[...] 打开，是组件自己的编译开关。
    component 的 feature 也可以写 needs：只有选中它时才引入这个依赖（如 swoole 的 cares）。
    未选中且可用的 component feature 会应用 disable，用来关掉上游默认 ON 的选项。

    product 的 feature：由 bundle 默认值或 --feature 打开，未选中且可用时应用 disable；
    选中后 artifacts 并入产品产物，verify 在安装后逐条执行（{tree} 替换成安装树），
    desc 显示在 list。tools 是选中时才要求的宿主工具 / 具名检查（tool() 写法）；
    tools / artifacts / verify 只用于产品 feature；desc 可用于
    Product / Component / Dep feature。

    requires 声明可用条件：

        requires = {
            "product": ["8.5", "8.6"],          # 允许的产品系列（只用于 component feature）
            "dep": {"openssl": ["3.5", "4.0"]},  # 允许的依赖线（只用于 component feature）
            "commands": ["nasm"],               # 需要出现在 PATH 里的命令
            "platform": 'cfg(target_arch = "x86_64")',  # 原生平台条件
        }

    显式选择不满足时报错；bundle 默认不满足时提示并丢弃。
    dep 的 feature 只允许 commands / platform。
    """
    return {
        "needs": needs,
        "configure": configure,
        "configure_options": configure_options,
        "disable": disable,
        "make": make,
        "tools": tools,
        "requires": requires,
        "artifacts": artifacts,
        "verify": verify,
        "desc": desc,
    }


def need(name, sources = [], configure = {}):
    """消费边：这个依赖槽能接受哪些来源，以及每种来源追加的 configure 参数。

    sources 只能是 managed / bundled / system，必须显式写；只想要 managed 的
    依赖继续用裸字符串（`needs = ["openssl"]`），那是旧的 managed-only 简写。

    configure 按来源给出追加到消费方 configure 的参数；省略时等价于每个来源
    都是空数组，显式写出时必须覆盖全部 sources（允许空数组）。
    非 managed 的参数不能包含 {dep:名字}（没有前缀可展开）。

        need("icu",
             sources = ["bundled", "managed", "system"],
             configure = {
                 "bundled": ["-DWITH_ICU=bundled"],
                 "managed": ["-DWITH_ICU={dep:icu}"],
                 "system":  ["-DWITH_ICU=system"],
             })
    """
    if len(sources) == 0:
        fail("need(...) 必须显式声明 sources；只有 managed 的依赖请用裸字符串")
    return {"slot": name, "sources": sources, "configure": configure}


def autoconf(script = "./configure", configure = [], make = ["make", "make install"], shared = None, static = None):
    """标准 configure 脚本项目。

    script 是 configure 脚本名；configure 是参数（不含程序名）；
    make 是 configure 之后按顺序执行的命令。

    shared / static 声明库形态能力：{on, off, artifacts}。on 是选中该形态时
    追加的参数，off 是选中另一形态时追加的参数，artifacts 是该形态的产物。
    不写表示不支持按该形态选择。构建时每个变体各跑一遍 configure；
    shared / static 各用一个独立前缀。
    """
    return {
        "flow": "autoconf",
        "script": script,
        "configure": configure,
        "make": make,
        "shared": shared,
        "static": static,
    }


def _lto_mode(lto, at):
    if lto == None:
        return None
    if type(lto) != "string" or (lto != "on" and lto != "off" and lto != "self"):
        fail(at + ' 的 lto 只能是 "on"、"off" 或 "self"')
    return lto


def _ccwrap_mode(ccwrap, at):
    if ccwrap == None:
        return None
    if type(ccwrap) != "string" or (ccwrap != "required" and ccwrap != "forbidden"):
        fail(at + ' 的 ccwrap 只能是 "required" 或 "forbidden"')
    return ccwrap


def cmake(configure = [], build_dir = "{build}/cmake-build", shared = None, static = None):
    """CMake 项目：源码目录外单独建构建目录。

    configure 是额外的 -D 参数；build_dir 必须位于 {build} 下，
    并同时用于 configure、build 和 install。

    build_dir 可以写 {variant}：展开成 shared / static / default。

    shared / static 声明库形态能力，结构同 autoconf(...)。
    """
    return {
        "flow": "cmake",
        "configure": configure,
        "build_dir": build_dir,
        "shared": shared,
        "static": static,
    }


def meson(configure = [], build_dir = "{build}/meson-build", prepare = [], targets = [], install_tags = [], shared = None, static = None):
    """Meson 项目：meson setup / compile / install，源码目录外单独建构建目录。

    phprt 固定传 --prefix、--libdir=lib、--buildtype=plain；编译和链接参数只来自
    环境（CC / CFLAGS / LDFLAGS），由 setup 读取。configure 是额外的 -D 参数。
    prepare 是 setup 之前在源码目录执行的命令（必须幂等），用于裁掉上游无法用
    选项关闭的子目录。targets 是 meson compile 的目标名，空表示全部默认目标；
    install_tags 是 meson install --tags，空表示全部。tools 里必须声明 meson 和
    ninja。build_dir 可以写 {variant}；shared / static 结构同 autoconf(...)。
    """
    return {
        "flow": "meson",
        "configure": configure,
        "build_dir": build_dir,
        "prepare": prepare,
        "targets": targets,
        "install_tags": install_tags,
        "shared": shared,
        "static": static,
    }


def script(configure = [], make = [], shared = None, static = None):
    """不符合固定骨架的项目：显式声明全部命令。

    configure 是程序及参数（第一项是程序名）；make 是构建命令。

    shared / static 声明库形态能力，结构同 autoconf(...)。
    """
    return {
        "flow": "script",
        "configure": configure,
        "make": make,
        "shared": shared,
        "static": static,
    }


def dep(
        needs = [],
        tools = [],
        features = {},
        ignored = {},
        build = None,
        artifacts = [],
        runtime_dirs = [],
        rebuild = "incremental",
        lto = None,
        ccwrap = None,
        compiler_conflicts = [],
        toolchain = None,
        constraints = [],
        desc = ""):
    """声明一个依赖包的构建能力、需求和行为模板。

    Package 身份、版本线和源码记录由 package.toml / source.toml / ctx["self"]
    提供，Recipe 不返回 name / version / url / sha256。

    tools 是构建期工具要求；dep() 自动补齐 make / ar / ranlib / sh 基线。
    build 用 autoconf(...) / cmake(...) / meson(...) / script(...) 声明构建方式。
    运行时数据目录（只用于 dep）：`runtime_dirs` 是 dep 前缀下要部署到产品树的目录，
    相对安装前缀；只影响安装阶段的复制，不进构建命令和 build_id。
    rebuild = "fresh" 时重建会删除旧源码目录后重新解压。
    lto = "off" 声明这个包不参与 LTO（例如 libaio 的 .symver 内联汇编）；
    lto = "self" 声明由 recipe 通过 ctx["lto"] 控制上游 LTO 开关，phprt 不注入
    统一 LTO 参数；不写等价于 "on"，继承 Build Environment LTO 策略。
    ccwrap = "required" / "forbidden" 声明这个包只能 / 不能走编译器 wrapper；不写两种都行，
    按 Platform Bundle 的 [toolchain.ccwrap] 默认。
    toolchain 声明编译这个依赖需要的编译器（如 C++ 依赖写 gxx），只写版本范围；
    只用于宿主检查和自动装包，不选档、不加 flags。
    constraints 是对自己这一份的约束（conflicts(...)，fact.unit = "self"）：when 写
    variant / feature，fact 写「链接的依赖是某种变体」或「自己的某个 feature 开 / 没开」；
    命中时 plan 阶段报错，不改请求。用来遵守上游的构建限制，不打补丁绕过。
    """
    if not (rebuild == "incremental" or rebuild == "fresh"):
        fail('dep(...) 的 rebuild 只能是 "incremental" 或 "fresh"')
    lto = _lto_mode(lto, "dep")
    ccwrap = _ccwrap_mode(ccwrap, "dep")
    out = {
        "needs": needs,
        "tools": [tool("make", min = "4.0"), "ar", "ranlib", "sh"] + tools,
        "features": features,
        "ignored": ignored,
        "build": build,
        "artifacts": artifacts,
        "rebuild": rebuild,
        "desc": desc,
    }
    if runtime_dirs:
        out["runtime_dirs"] = runtime_dirs
    if compiler_conflicts:
        out["compiler_conflicts"] = compiler_conflicts
    if toolchain != None:
        out["toolchain"] = toolchain
    if lto != None:
        out["lto"] = lto
    if ccwrap != None:
        out["ccwrap"] = ccwrap
    if constraints:
        out["constraints"] = constraints
    return out


def tool_target(
        tools = [],
        build = None,
        artifacts = [],
        desc = "",
        feature_checks = {},
        prebuilt = False,
        env = {},
        features = {},
        toolchain = None):
    """声明一个构建期工具的构建能力和行为模板。

    工具身份、版本线和源码由 Package/Source Index 决定；没有 source.toml 的
    工具只由系统提供，通过 feature_checks 声明具名检查。prebuilt = True 表示
    来源是预编译包，只解压到安装前缀。toolchain 声明自建时需要的编译器，
    只写版本范围；只在要自建时检查。
    features 是可选能力，只写 feature(make = [...], requires = {"commands": [...]}, desc = ...)：
    选中时 make 追加在基础 Flow 之后执行。选不选由 phprt 推导（packages/buildflow.toml 的
    Build Flow 约束，如 [flow.meson.ccwrap]），bundle 和命令行不选；选了 feature 的工具单独
    一份目录，宿主工具算作不带任何 feature。
    """
    out = {
        "tools": tools,
        "build": build,
        "artifacts": artifacts,
        "desc": desc,
        "feature_checks": feature_checks,
        "prebuilt": prebuilt,
        "env": env,
        "features": features,
    }
    if toolchain != None:
        out["toolchain"] = toolchain
    return out


def feature_check(run, on_fail):
    """工具的一个具名检查：run 是参数列表（不经过 shell），退出码 0 通过。

    on_fail 用 need_packages(...) 或 error_msg(...)；前者进统一安装提示，
    后者直接打印。检查只在系统已有这条命令、版本也满足之后执行。
    """
    return {"run": run, "on_fail": on_fail}


def need_packages(names, reason = ""):
    """检查失败后需要装包：names 是命令键，由 [package_maps.*] 换成发行版包名。

    reason 是给人看的一句话，写在装包提示的后面，比如
    need_packages(["perl"], reason = "当前 perl 模块不全，需要安装完整的 perl 包")。
    不写时只报"检查不过"和命令的原始输出。
    """
    return {"kind": "need_packages", "names": names, "reason": reason}


def error_msg(text):
    """检查失败后直接打印这段文字；装包解决不了的情况用它。"""
    return {"kind": "error_msg", "text": text}


def mode(strategy, steps = [], artifacts = [], configure = []):
    """产品的一种组件挂载方式。

    strategy = "fold"：组件只贡献 configure 参数和源码，编进产品本体。
    strategy = "standalone"：产品构建完之后，用 steps 单独构建组件。

    steps / artifacts / configure 都是模板：
        {name} / {product} / {flags} / {build} / {prefix} / {component_source}
    """
    return {
        "strategy": strategy,
        "steps": steps,
        "artifacts": artifacts,
        "configure": configure,
    }


def runtime(lib_dir = "", rpath = {}, self_managed = []):
    """安装树的运行时整理：依赖库统一目录 + 相对路径 glob 的 rpath。

    self_managed：由产品自己装进产品树目录（如 lib/private）、不由 phprt 复制或
    写 rpath 的依赖槽名单。不管 product-local 还是 shared-opt 都从 phprt 的复制 /
    rpath 里排除；编译期照常链接。必须显式声明，phprt 不自动检测。
    """
    return {
        "lib_dir": lib_dir,
        "rpath": rpath,
        "self_managed": self_managed,
    }


def tool(name, min = "", max = "", probe = ["--version"], feature_checks = []):
    """一个宿主机命令要求。

    字符串缩写只检查存在；带 min / max 时探测版本并要求落在区间里。
    min / max 按写出的段数比较：min="14" 接受 14.x，max="13" 接受 13.x。
    probe 是探测命令的参数列表，不经过 shell。
    feature_checks 是检查名列表，具体怎么检查写在 recipes/tools/<name>.star 里，
    例如 tool("perl", min = "5.20", feature_checks = ["findbin"])。
    """
    return {
        "name": name,
        "min": min,
        "max": max,
        "probe": probe,
        "feature_checks": feature_checks,
    }


def toolchain_range(min = "", max = "", cflags = "", cxxflags = ""):
    """一个编译器版本档位；区间语义与 tool(min/max) 相同。"""
    return {
        "min": min,
        "max": max,
        "cflags": cflags,
        "cxxflags": cxxflags,
    }


def toolchain(gcc = [], gxx = [], clang = []):
    """产品、依赖或工具的编译器档位表。依赖和工具只写版本范围（不写 cflags / cxxflags）。

    产品的编译器档位表：gcc / gxx 只在选中 GCC 族时生效，clang 只在选中 Clang 族时生效。

    每项的档位不能重叠；gcc 档位只写 cflags，gxx 档位只写 cxxflags；
    clang 档位 C 与 C++ 共用一个版本，可同时写 cflags 和 cxxflags。
    """
    out = {
        "gcc": gcc,
        "gxx": gxx,
    }
    if clang:
        out["clang"] = clang
    return out


def compiler_conflict(family, min = "", max = "", reason = ""):
    """声明节点与某编译器族（可限定版本区间）不兼容；只做校验，不切换编译器。

    min / max 都为空表示该族所有版本；reason 必填，用于报错和 audit。
    """
    if not reason:
        fail("compiler_conflict(...) 必须写 reason")
    return {"family": family, "min": min, "max": max, "reason": reason}


def ensure_dir(path):
    """post_install：在安装树里创建目录。"""
    return {"kind": "ensure-dir", "path": path}


def write_file(path, content, if_missing = False):
    """post_install：写文件；if_missing 时保留已有文件。"""
    return {
        "kind": "write-file",
        "path": path,
        "content": content,
        "if_missing": if_missing,
    }


def copy_ca_bundle(to, candidates):
    """post_install：复制系统 CA 包；候选都不存在时只警告。"""
    return {
        "kind": "copy-ca-bundle",
        "to": to,
        "candidates": candidates,
    }


def write_component_ini(directory, register):
    """post_install：为选中且匹配 register 的组件写 ini，删掉旧 ini。"""
    return {
        "kind": "write-component-ini",
        "dir": directory,
        "register": register,
    }


def image(entrypoint = [], env = {}, workdir = "", ports = [], config = {}):
    """运行镜像声明：入口、运行时环境、工作目录、端口和配置覆盖。

    config：镜像内路径 -> 产品目录下的文件名。
    """
    return {
        "entrypoint": entrypoint,
        "env": env,
        "workdir": workdir,
        "ports": ports,
        "config": config,
    }


def _tool_name(item):
    return item if type(item) == "string" else item["name"]


def _copy_dict(value):
    return {key: value[key] for key in value}


def go_env(extra = {}):
    """Go 的构建环境。

    GOROOT 只在 phprt 安装的 Go 上展开；宿主 Go 时这一项跳过，沿用宿主的。
    GOCACHE / GOMODCACHE / GOPATH 是三个缓存目录，由 gocache 策略决定：
    local 时落在 <build>/goruntime/，system 时整项跳过，auto 时跟随实际用的 Go。
    """
    out = _copy_dict(extra)
    out["GOROOT"] = "{tool:go}"
    out["GOTOOLCHAIN"] = "local"
    out["GOCACHE"] = "{go_cache}/gocache"
    out["GOMODCACHE"] = "{go_cache}/gomodcache"
    out["GOPATH"] = "{go_cache}/gopath"
    return out


def extend_profile(
        base,
        modes = None,
        tools = None,
        defaults = None,
        bundled_path = None,
        runtime = None,
        register = None,
        post_install = None,
        verify = None,
        verify_modules = None,
        entry = None,
        entry_template = None,
        env = None,
        audit = None,
        image = None):
    """在共享 profile 上覆盖少数字段。

    tools 按名字合并（后面的覆盖前面的）；env 按 key 合并；
    其他字段传了才替换。
    """
    out = _copy_dict(base)
    if modes != None:
        out["modes"] = modes
    if defaults != None:
        out["defaults"] = defaults
    if bundled_path != None:
        out["bundled_path"] = bundled_path
    if runtime != None:
        out["runtime"] = runtime
    if register != None:
        out["register"] = register
    if post_install != None:
        out["post_install"] = post_install
    if verify != None:
        out["verify"] = verify
    if verify_modules != None:
        out["verify_modules"] = verify_modules
    if entry != None:
        out["entry"] = entry
    if entry_template != None:
        out["entry_template"] = entry_template
    if audit != None:
        out["audit"] = audit
    if image != None:
        out["image"] = image

    if tools != None:
        merged = {}
        order = []
        for item in base.get("tools", []) + tools:
            name = _tool_name(item)
            if name not in merged:
                order.append(name)
            merged[name] = item
        out["tools"] = [merged[name] for name in order]

    if env != None:
        merged_env = _copy_dict(base.get("env", {}))
        for key in env:
            merged_env[key] = env[key]
        out["env"] = merged_env
    return out


def backup(relative_dir, name):
    """组件登记文件的备份规则。

    relative_dir：相对工具目录（默认 .phprt，构建后的安装树所在），不是项目根。
    name：文件名模板，支持 {timestamp}/{component}/{mode}。
    """
    return {"relative_dir": relative_dir, "name": name}


def product_profile(
        modes = {},
        tools = [],
        defaults = {},
        bundled_path = "",
        runtime = {},
        register = {},
        backup = {},
        post_install = [],
        verify = [],
        verify_modules = "",
        entry = "",
        entry_template = "",
        env = {},
        audit = "none",
        image = None):
    """产品的组件挂载协议、运行时整理、验证和入口。

    tools：产品总是需要的构建期工具，可带版本区间；宿主满足就用宿主。
    modes：挂载方式 -> mode(...)。
    defaults：组件来源（bundled / external）-> 默认挂载方式。
    register：挂载方式 -> 登记动作；目前只有 php-ini。
    backup：组件登记文件的备份规则 backup(relative_dir, name)；不写就不备份。
    post_install：安装后动作，见 ensure_dir / write_file / copy_ca_bundle /
                  write_component_ini。
    verify / verify_modules：产品启动验证；verify_modules 用来检查组件模块。
    entry / entry_template：项目入口名模板和产品目录下的模板文件名。
    env：产品专用环境变量，支持 {tree} / {build_root} / {input:名字} 和 {tool:<工具名>}。
    audit：选项来源，php-config-m4 / configure-help / none。
    """
    return {
        "modes": modes,
        "tools": tools,
        "defaults": defaults,
        "bundled_path": bundled_path,
        "runtime": runtime,
        "register": register,
        "backup": backup if backup else None,
        "post_install": post_install,
        "verify": verify,
        "verify_modules": verify_modules,
        "entry": entry,
        "entry_template": entry_template,
        "env": env,
        "audit": audit,
        "image": image,
    }


def component(
        modes = [],
        needs = [],
        tools = [],
        dep_configure = {},
        component_configure = {},
        prepare = [],
        features = {},
        ignored = {},
        configure = [],
        source_path = "",
        modules = [],
        ini = "",
        ini_lines = [],
        env = {},
        artifacts = [],
        constraints = [],
        runtime_ignore = {},
        compiler_conflicts = [],
        ccwrap = None,
        desc = ""):
    """声明一个依附于宿主产品的组件的能力、需求和行为模板。

    组件角色（Builtin / External）、归属产品、源码记录和版本线由 Package
    Index 与 ctx 提供；Recipe 不返回 name / product / source / version / url。

    modes 是组件可挂载方式的能力声明（非空），默认方式由产品 profile.defaults
    与 Bundle 决定；Recipe 不声明 default_mode。
    needs / dep_configure / prepare / env / constraints 与旧版语义一致。
    needs 里的组件依赖写成 component("名字")（单参数、无其它关键字）：它表示
    PHP 扩展组件，不是 dep 槽；feature(needs = [component("名字")]) 只在选中该
    feature 时引入组件。
    runtime_ignore 是运行时审计白名单（SONAME -> 理由）：只跳过该组件 standalone
    产物 DT_NEEDED 里由 dep 提供、但不在声明闭包中的告警，不影响复制和 ldd 检查。
    ccwrap = "required" / "forbidden" 同 dep()；fold 进产品的组件和产品合并声明。
    """
    if type(modes) == "string":
        return {"component": modes}
    out = {
        "modes": modes,
        "needs": needs,
        "tools": tools,
        "dep_configure": dep_configure,
        "component_configure": component_configure,
        "prepare": prepare,
        "features": features,
        "ignored": ignored,
        "configure": configure,
        "source_path": source_path,
        "modules": modules,
        "ini": ini,
        "ini_lines": ini_lines,
        "env": env,
        "artifacts": artifacts,
        "constraints": constraints,
        "runtime_ignore": runtime_ignore,
        "desc": desc,
    }
    if compiler_conflicts:
        out["compiler_conflicts"] = compiler_conflicts
    ccwrap = _ccwrap_mode(ccwrap, "component")
    if ccwrap != None:
        out["ccwrap"] = ccwrap
    return out


def conflicts(id, fact, when, reason = ""):
    """组件对父产品、或 dep 对自己的冲突。

    id     规则标识；进报错首行和 plan，测试按它断言。
    when   规则何时生效。组件写 {"mode": "<mode>"}，必须是该组件的 modes 之一；
           dep 写 {"variant": "shared"|"static"} 和 / 或 {"feature": "<自己的 feature>"}。
    fact   不允许成立的事实（两种写法二选一）：
             unit    "parent"（父产品主 unit）；其他值暂不支持。
             dep     依赖槽名；unit=parent 时必须在产品的依赖槽里。
             variant "shared" / "static"，dep 的链接方式。
           或：
             unit          "parent"
             thread_safety 不允许的父产品线程模型，如 PHP 的 "nts"。
           dep 用 unit "self"（这一份 dep 自己）：
             dep + variant      它链接到的依赖槽是这种变体（dep 在它的 needs 里）；
             feature + enabled  自己的 feature 是开（True）/ 没开（False）。
    reason 可选，只解释原因，不覆盖报错的首行、上下文和出路；
           为空时报错改为打印声明这条规则的 recipe 与 id。
    """
    return {"id": id, "when": when, "fact": fact, "reason": reason}


def product(
        needs = [],
        deps = {},
        bundled = [],
        bundled_disable = {},
        build = None,
        configure_options = {},
        features = {},
        artifacts = ["bin/php"],
        profile = {},
        prepare = [],
        domain = None,
        toolchain = None,
        lto = None,
        ccwrap = None,
        compiler_conflicts = [],
        desc = ""):
    """声明一个产品包的构建能力、需求和行为模板。

    产品身份、系列和源码记录由 Package/Source Index 与 ctx 提供；Recipe 不返回
    name / series / version / url / sha256。默认 Feature 与默认组件由 Bundle 决定，
    Recipe 只声明能力。

    prepare 是产品源码准备命令列表，在 fold 组件的源码准备/复制之后、产品 configure
    之前于产品源码目录执行，命令展开和进签名的规则与拼写同组件 prepare。

    lto = "off" 声明产品不支持 LTO（Product LTO 开启时解析期报错）；
    lto = "self" 声明由 recipe 通过 ctx["lto"] 控制上游 LTO 开关，phprt 不注入
    统一 LTO 参数；不写等价于 "on"，按 Product LTO 策略注入统一参数。
    ccwrap = "required" / "forbidden" 同 dep()，默认看 Product Bundle 的 [product_build.ccwrap]。
    """
    out = {
        "needs": needs,
        "deps": deps,
        "bundled": bundled,
        "bundled_disable": bundled_disable,
        "build": build,
        "configure_options": configure_options,
        "features": features,
        "artifacts": artifacts,
        "profile": profile,
        "prepare": prepare,
        "domain": domain,
        "toolchain": toolchain,
        "desc": desc,
    }
    if compiler_conflicts:
        out["compiler_conflicts"] = compiler_conflicts
    lto = _lto_mode(lto, "product")
    if lto != None:
        out["lto"] = lto
    ccwrap = _ccwrap_mode(ccwrap, "product")
    if ccwrap != None:
        out["ccwrap"] = ccwrap
    return out
