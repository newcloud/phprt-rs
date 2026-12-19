def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["readline"],
        modes = ["static", "shared"],
        needs = ["editline"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"editline": []},
        configure = ["--with-libedit"],
        ignored = {
            "--with-readline": "少用：GNU readline；统一用 libedit（--with-libedit）提供 readline 扩展",
        },
        ini = "20-readline.ini",
        desc = "PHP readline 扩展（CLI/CGI 行编辑），使用 libedit 提供 readline 接口",
    )


TARGET = target
