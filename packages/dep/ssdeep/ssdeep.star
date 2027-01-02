def target(ctx):
    # ssdeep / libfuzzy：模糊哈希库，ModSecurity 的 @fuzzyHash 用。
    # 上游 autotools（tarball 带 configure），只装库和头文件（fuzzy.h、edit_dist.h）；
    # make install 顺带装 bin/ssdeep 和 man。上游没有 pkg-config 文件，
    # ModSecurity 的 --with-ssdeep={dep:ssdeep} 走手工扫描（lib/libfuzzy.so +
    # include/fuzzy.h）。
    return dep(
        needs = [],
        ignored = {
            "--disable-auto-search": "少用：关闭额外 include/lib 搜索目录；构建只需要树内前缀",
            "--disable-bitparallel-string-ops": "少用：关闭 bit-parallel 字符串优化，保持上游默认",
            "--disable-largefile": "少用：大文件支持，保持上游默认开启",
            "--without-auto-headers": "少用：关闭额外头文件搜索目录；构建只需要树内前缀",
            "--without-auto-libs": "少用：关闭额外库搜索目录；构建只需要树内前缀",
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # 上游 configure.ac 第 36～53 行默认搜 /usr/local /opt/local /sw 的 include/lib；
                # 只用树内前缀，关掉自动搜索，避免把宿主目录带进编译器参数。
                "--disable-auto-search",
            ],
            make = [
                # 上游 Makefile.am 给 bin/ssdeep 加了 -static，libtool 不重链，装出来的二进制带着
                # 构建目录 .libs 的 rpath；去掉后 libtool 正常重链，安装后的 RPATH 只有 opt 前缀。
                "sed -i 's/^ssdeep_LDFLAGS = -static$/ssdeep_LDFLAGS =/' Makefile",
                "make",
                "make install",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libfuzzy.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libfuzzy.a"],
            },
        ),
        artifacts = ["include/fuzzy.h"],
        desc = "ssdeep / libfuzzy：模糊哈希库，ModSecurity @fuzzyHash 用",
    )


TARGET = target
