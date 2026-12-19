def target(ctx):
    self = ctx["self"]
    flags = ["--with-curl={dep:libcurl}"]

    return component(
        modules = ["curl"],
        modes = ["static", "shared"],
        needs = ["libcurl"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"libcurl": []},
        configure = flags,
        source_path = "ext/curl",
        ini = "20-curl.ini",
        desc = "PHP curl 扩展，依赖功能转交给 libcurl",
    )


TARGET = target
