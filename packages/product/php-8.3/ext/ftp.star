def target(ctx):
    self = ctx["self"]
    series = ctx["product_series"]

    # FTP-SSL 在产品 configure 启用 openssl 扩展时由上游隐式打开；shared 构建不
    # 单独指定 openssl 路径，因此把两个版本各自的显式开关标记为 ignored。
    if series in ("7.4", "8.0", "8.1", "8.2", "8.3"):
        ignored = {
            "--with-openssl-dir": "少用：FTP-SSL 跟随产品 openssl 扩展隐式启用，不单独指定路径",
        }
    else:
        ignored = {
            "--with-ftp-ssl": "少用：FTP-SSL 跟随产品 openssl 扩展隐式启用，不单独指定",
        }

    return component(
        modules = ["ftp"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        ignored = ignored,
        configure = ["--enable-ftp"],
        ini = "20-ftp.ini",
        desc = "FTP 扩展",
    )


TARGET = target
