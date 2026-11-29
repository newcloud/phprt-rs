# icu 和扩展名不同，用 PRODUCT_DEP_LINES 按 PHP 系列列出允许的 ICU 线。
# 目前只验证了 8.6：79.1 是当前稳定线，78.3 作为替代线用来验证 --dep 选线。
# 老系列还没选线、没实测，不写进来。
PRODUCT_DEP_LINES = {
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
