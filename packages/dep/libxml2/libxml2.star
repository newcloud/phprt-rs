def target(ctx):
    self = ctx["self"]
    line = self["line"]

    # libxml2 2.12 改了 xmlStructuredErrorFunc 的 const 签名，并删掉 xmlversion.h 里的
    # ATTRIBUTE_UNUSED 宏；PHP 8.0 / 7.4 分支 EOL 后没拿到上游修复，编不过 2.12+，
    # 只能钉 2.11 线，其余系列用 2.15。两条线的 soname 不同：2.11 是 .so.2，2.15 是 .so.16。
    if line == "2.11":
        artifacts = ["lib/libxml2.so.2"]
    else:
        artifacts = ["lib/libxml2.so.16"]

    # zlib / iconv 两条线都支持；lzma 在 2.15 已被上游删除（NEWS 明确写了移除 LZMA
    # 压缩支持，configure 也没有 --with-lzma），只在 2.11 暴露。2.11 的 lzma 同样
    # 有压缩输入的安全风险（zip bomb / 解压路径历史漏洞），且使用场景很少，默认关。
    features = {
        "zlib": feature(
            needs = ["zlib"],
            configure = ["--with-zlib={dep:zlib}"],
            disable = ["--without-zlib"],
        ),
        "iconv": feature(
            configure = ["--with-iconv"],
            disable = ["--without-iconv"],
        ),
    }
    if line == "2.11":
        features["lzma"] = feature(
            needs = ["xz"],
            configure = ["--with-lzma={dep:xz}"],
            disable = ["--without-lzma"],
        )

    return dep(
        needs = [],
        features = features,
        # PHP 的 libxml 只用解析器和树模型，不遍历文档、也不需要 Python 绑定。
        # 可选外部库显式关闭，避免 configure 探测到系统里的同名库。
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--without-icu",
                "--without-readline",
                "--without-python",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": artifacts,
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libxml2.a"],
            },
        ),
        desc = "libxml2 库，供 PHP libxml 扩展链接",
    )


TARGET = target
