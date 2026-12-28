def target(ctx):
    # ssdeep / libfuzzy：模糊哈希库，ModSecurity 的 @fuzzyHash 用。
    # 上游 autotools（tarball 带 configure），只装库和头文件（fuzzy.h、edit_dist.h）；
    # make install 顺带装 bin/ssdeep 和 man，无害。上游没有 pkg-config 文件，
    # ModSecurity 的 --with-ssdeep={dep:ssdeep} 走手工扫描（lib/libfuzzy.so +
    # include/fuzzy.h）。
    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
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
