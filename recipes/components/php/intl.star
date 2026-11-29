# icu 和扩展不同名，用 PRODUCT_DEP_LINES 按 PHP 系列列出允许的 ICU 线。
#
# 选线依据（扩展源码 / 上游构建约束 / 该系列主流栈）：
#   7.4 / 8.0：intl 的 config.m4 强制 -std=c++11，ICU 74 起头文件要 C++17，
#              所以这两条线最高只能用 73.2。
#   8.1 起：config.m4 在 ICU >= 74 时自动切到 -std=gnu++17，可以用 77.1。
#   8.6：78.3 作为替代线，用来验证 --dep 选线。
# 更老的线（63.1 / 67.1 一类）不迁就：能跑但已经在发行版里退场，不作为支持线。
PRODUCT_DEP_LINES = {
    "7.4": {"icu": ["73.2"]},
    "8.0": {"icu": ["73.2"]},
    "8.1": {"icu": ["77.1"]},
    "8.2": {"icu": ["77.1"]},
    "8.3": {"icu": ["77.1"]},
    "8.4": {"icu": ["77.1"]},
    "8.5": {"icu": ["77.1"]},
    "8.6": {"icu": ["78.3", "79.1"]},
}


def target(ctx):
    builtin = ctx["is_bundled"]
    self = ctx["self"]

    return component(
        product = "php",
        name = "intl",
        modules = ["intl"],
        modes = ["static", "shared"],
        needs = ["icu"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-intl"],
        version = ctx["product_version"] if builtin else self["version"],
        url = "" if builtin else self["url"],
        sha256 = "" if builtin else self["sha256"],
        source_path = "ext/intl",
        ini = "20-intl.ini",
        desc = "PHP intl 扩展，依赖 ICU；支持静态编入和 shared",
    )


TARGET = target
