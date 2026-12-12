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
    requires = {},
    artifacts = [],
    verify = [],
    desc = "",
):
    """一个可选 feature。

    dep 的 feature：由组件 spec 的 dep:NAME[feature] 打开，needs 是它额外需要的库，
    disable 是 feature 未启用时应用的参数，用来显式关掉上游的自动探测。

    configure_options 是「选项名 -> 参数值列表」：同一个选项的多个值会合并成一条
    参数（如 nginx 的单值 --with-ld-opt），只用于产品 feature。

    component 的 feature：由 --component NAME=feature:[...] 打开，是组件自己的编译开关。
    component 的 feature 也可以写 needs：只有选中它时才引入这个依赖（如 swoole 的 cares）。
    未选中且可用的 component feature 会应用 disable，用来关掉上游默认 ON 的选项。

    product 的 feature：由 bundle 默认值或 --feature 打开，未选中且可用时应用 disable；
    选中后 artifacts 并入产品产物，verify 在安装后逐条执行（{tree} 替换成安装树），
    desc 显示在 list。artifacts / verify / desc 只用于产品 feature。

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
        "requires": requires,
        "artifacts": artifacts,
        "verify": verify,
        "desc": desc,
    }


def need(name, sources, configure):
    """消费边：这个依赖槽能接受哪些来源，以及每种来源追加的 configure 参数。

    sources 只能是 managed / bundled / system，必须显式写；只想要 managed 的
    依赖继续用裸字符串（`needs = ["openssl"]`），那是旧的 managed-only 简写。

    configure 按来源给出追加到消费方 configure 的参数；每个来源都必须有一条。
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
    return {"name": name, "sources": sources, "configure": configure}


def autoconf(script = "./configure", configure = [], make = ["make", "make install"], shared = None, static = None):
    """标准 configure 脚本项目。

    script 是 configure 脚本名；configure 是参数（不含程序名）；
    make 是 configure 之后按顺序执行的命令。清理固定为 make distclean。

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


def cmake(configure = [], build_dir = "{build}/cmake-build", shared = None, static = None):
    """CMake 项目：源码目录外单独建构建目录。

    configure 是额外的 -D 参数；build_dir 必须位于 {build} 下，
    并同时用于 configure、build、install 和清理（rm -rf）。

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


def script(configure = [], make = [], clean = None, shared = None, static = None):
    """不符合固定骨架的项目：显式声明全部命令。

    configure 是程序及参数（第一项是程序名）；make 是构建命令；
    clean 必须显式声明，不清理就写 clean = []。

    shared / static 声明库形态能力，结构同 autoconf(...)。
    """
    if clean == None:
        fail("script(...) 必须显式声明 clean；不清理就写 clean = []")
    return {
        "flow": "script",
        "configure": configure,
        "make": make,
        "clean": clean,
        "shared": shared,
        "static": static,
    }


def dep(
        name,
        version = "",
        url = "",
        sha256 = "",
        needs = [],
        tools = [],
        features = {},
        ignored = {},
        build = None,
        artifacts = [],
        rebuild = "incremental",
        desc = ""):
    """一个需要独立编译并安装到 deps/<name>-<version>/ 的 C 库。

    版本、下载地址由 catalog 和 ctx 注入；recipe 只写构建参数。
    tools 是构建期工具要求：宿主满足就用宿主，否则从 catalog 构建。
    build 用 autoconf(...) / cmake(...) / script(...) 声明构建方式。

    rebuild 控制重建时源码工作区的处理：
      "incremental"（默认）复用现有源码目录和构建目录；
      "fresh" 先删除旧源码目录，再从下载缓存重新解压。
    只影响工作区，不进 build_id；只有本次确实要构建这个依赖时才生效。

    每个 dep 固定带一段和产品无关的构建基线：make、ar、ranlib、sh。依赖的编译
    不继承产品 profile 的 tools，这样同一个依赖在不同产品下算出的 build_id 相同，
    可以跨产品复用 opt 条目。只有这个依赖真的需要、而基线里没有的工具（perl、
    cmake、nasm……）才写进 tools。
    """
    if not (rebuild == "incremental" or rebuild == "fresh"):
        fail('dep(...) 的 rebuild 只能是 "incremental" 或 "fresh"')
    return {
        "kind": "dep",
        "name": name,
        "version": version,
        "url": url,
        "sha256": sha256,
        "needs": needs,
        "tools": [tool("make", min = "4.0"), "ar", "ranlib", "sh"] + tools,
        "features": features,
        "ignored": ignored,
        "build": build,
        "artifacts": artifacts,
        "rebuild": rebuild,
        "desc": desc,
    }


def tool_target(
        name,
        version = "",
        url = "",
        sha256 = "",
        tools = [],
        build = None,
        artifacts = [],
        desc = "",
        feature_checks = {},
        prebuilt = False,
        env = {}):
    """一个构建期工具。

    catalog 里有同名条目：按条目里的版本下载构建，装到 build/tools/<name>-<version>/。
    catalog 里没有条目：只由系统提供，不下载不构建，只读 feature_checks。

    prebuilt = True：catalog 里是预编译包，解压后直接作为安装前缀，不跑构建命令。

    没有源码包的工具（例如用 `go install` 装的 xcaddy）：不给 url，版本写在
    tool_target 的 version 里；build = script(...) 里写安装命令，执行目录是安装前缀。

    env 是这个工具自己的构建环境（如 go 的 GOMODCACHE / GOROOT），只在构建该工具
    时使用；支持 `{build_root}`、`{tool:NAME}` 占位符。

    工具不能声明库依赖 needs，只能声明 tools（工具依赖工具）。编译器
    （gcc / g++ / gxx / cc / c++）不能做成 Tool，它们只属于产品的 toolchain(...)。
    """
    return {
        "kind": "tool",
        "name": name,
        "version": version,
        "url": url,
        "sha256": sha256,
        "tools": tools,
        "build": build,
        "artifacts": artifacts,
        "desc": desc,
        "feature_checks": feature_checks,
        "prebuilt": prebuilt,
        "env": env,
    }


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


def toolchain(gcc = [], gxx = []):
    """产品的编译器档位表；只支持 gcc / gxx。

    每项的档位不能重叠；gcc 档位只写 cflags，gxx 档位只写 cxxflags。
    """
    return {
        "gcc": gcc,
        "gxx": gxx,
    }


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
        audit = None):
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
        audit = "none"):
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
    }


def component(
        name,
        product,
        modes,
        default_mode = "",
        source = "external",
        version = "",
        url = "",
        sha256 = "",
        needs = [],
        tools = [],
        dep_configure = {},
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
        desc = ""):
    """一个依附于产品的组件（PHP 扩展、nginx 模块、CPython C 扩展）。

    product 是所属产品，必填；是否内置由产品 recipe 的 bundled 列表决定。
    source = "bundled"：源码在产品源码树里，source_path 是相对路径（如 ext/openssl）。
    source = "external"：组件自己的 url / version，单独下载。

    modes 是契约：只允许这里列出的挂载方式，具体含义由产品 profile 定义。
    default_mode 可选；不写时按产品 profile 的 defaults 推导，写了必须在该组件的
    modes 里。只有 modes 和产品默认值不一致时才需要写。

    tools 是构建期工具要求（如 autoconf）：宿主满足就用宿主，否则从 catalog
    构建到 build/tools/；不参与链接。

    dep_configure 按依赖名声明「这个依赖可以集成」：出现即表示允许
    dep:NAME 选择它；值是选中时额外加给组件的 configure 参数（可以为空）。
    它的 key 必须是 needs 里的依赖。

    features 是组件自己的开关：名字 -> feature(configure=[])。
    ignored 是「看过但决定不暴露」的上游选项：选项 -> 理由。
    两项都由 phprt audit 对照上游选项清单检查，避免漏掉或静默忽略。

    prepare 是在 standalone 构建之前于源码目录执行的 shell 命令，用来给上游源码
    打兼容补丁；写进 signature，命令变化会触发重编。

    env 是这个组件的环境变量；fold 时合并进产品节点。

    constraints 是组件对父产品的链接约束，元素由 conflicts() 构造：

    conflicts 声明「when 成立时，fact 描述的组合不允许出现」。when 是规则何时
    生效（目前只支持 {"mode": "<mode>"}，必须是 modes 之一）；fact 是不允许成立
    的事实（unit 目前只支持 "parent"，dep 是产品依赖槽名，variant 是 shared 或
    static）；reason 可选，只解释原因。命中时直接报错，不改写请求、不换变体。
    用于产出 .so、需要从主程序解析符号的组件（如 nginx dynamic 模块用的 pcre2）；
    编进产品本体的 mode 不需要这条约束。
    """
    return {
        "kind": "component",
        "name": name,
        "product": product,
        "source": source,
        "version": version,
        "url": url,
        "sha256": sha256,
        "modes": modes,
        "default_mode": default_mode,
        "needs": needs,
        "tools": tools,
        "dep_configure": dep_configure,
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
        "desc": desc,
    }


def conflicts(id, fact, when, reason = ""):
    """组件对父产品的链接冲突。

    id     规则标识；进报错首行和 plan，测试按它断言。
    when   规则何时生效。目前只支持 {"mode": "<mode>"}，必须是该组件的 modes 之一。
    fact   不允许成立的事实：
             unit    "parent"（父产品主 unit）；其他值暂不支持。
             dep     依赖槽名；unit=parent 时必须在产品的依赖槽里。
             variant "shared" / "static"，dep 的链接方式。
    reason 可选，只解释原因，不覆盖报错的首行、上下文和出路；
           为空时报错改为打印声明这条规则的 recipe 与 id。
    """
    return {"id": id, "when": when, "fact": fact, "reason": reason}


def product(
        name,
        series,
        version = "",
        url = "",
        sha256 = "",
        needs = [],
        deps = {},
        bundled = [],
        bundled_disable = {},
        build = None,
        configure_options = {},
        features = {},
        artifacts = ["bin/php"],
        profile = {},
        domain = None,
        toolchain = None,
        desc = ""):
    """一个产品（PHP、nginx、CPython）。

    series 是 8.5 这样的系列，补丁和下载地址由 catalog 注入。
    bundled / bundled_disable 是产品版本事实：源码包里自带哪些组件、
    没选中某个组件时用哪个 configure 参数关闭它。
    build 用 autoconf(...) / cmake(...) / script(...) 声明构建方式。
    features 是产品自己的可选开关（needs / configure / configure_options）；默认启用
    集合写在 bundles/<产品>/<系列>.toml 的 features。
    configure_options 是产品的可组合选项：选项名 -> 参数值列表，同一选项只生成一条
    参数；产品的 feature 可以向同一选项追加值。
    profile 描述组件怎么挂到产品上、装完怎么整理和验证。
    默认启用集合不在这里，写在 bundles/<产品>/<系列>.toml 的 default_components。
    toolchain 声明产品的 gcc / gxx 版本档位和每档的兼容参数；不写就不检查。
    domain 是产品专属声明，按能力分段（sapi / thread_safety）；通用层不认识内部，
    只按段名出同名的命令行参数。段里写什么由产品模块解释。
    """
    return {
        "kind": "product",
        "name": name,
        "series": series,
        "version": version,
        "url": url,
        "sha256": sha256,
        "needs": needs,
        "deps": deps,
        "bundled": bundled,
        "bundled_disable": bundled_disable,
        "build": build,
        "configure_options": configure_options,
        "features": features,
        "artifacts": artifacts,
        "profile": profile,
        "domain": domain,
        "toolchain": toolchain,
        "desc": desc,
    }

