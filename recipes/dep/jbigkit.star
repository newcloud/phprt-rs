# 包名是源码名 jbigkit，依赖槽仍是 jbig。
PROVIDES = {
    "2.2": {"jbig": ["2.2"]},
}


def target(ctx):
    self = ctx["self"]

    return dep(
        name = "jbigkit",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        # 上游只编 libjbig.a，没有共享库目标，也不装 pkg-config。这里只声明
        # static：libtiff 不论 shared / static 都链接这个 .a，共享 libtiff.so
        # 会把一份带 -fPIC 的 jbig 内嵌进去。CFLAGS 用命令行覆盖，Makefile
        # 里的 `CFLAGS =` 会压掉环境变量。
        build = script(
            make = [
                "make -C libjbig libjbig.a CFLAGS='-O2 -fPIC'",
                "install -d {prefix}/lib {prefix}/include",
                "install -m0644 libjbig/libjbig.a {prefix}/lib/libjbig.a",
                "install -m0644 libjbig/jbig.h libjbig/jbig_ar.h {prefix}/include/",
            ],
            clean = ["make -C libjbig clean"],
            static = {
                "on": [],
                "artifacts": ["lib/libjbig.a"],
            },
        ),
        desc = "JBIG-KIT 静态库，供 libtiff 的 JBIG 压缩后端链接",
    )


TARGET = target
