# libinjection：SQL / SQLi / XSS / HTML5 的 tokenizer，naxsi 组件的 LibInjectionSql /
# LibInjectionXss 依赖它。上游有 autotools（configure.ac），但 release tarball 不含
# configure 脚本，生成它需要 automake / libtool（catalog 里没有）；这里是 3 个 C 文件
# 的小库，用 script 直接编。shared / static 共用同一批 .o：先 shared 让对象带
# -fPIC，再归档静态库，和 bzip2 同样的顺序。
def target(ctx):
    self = ctx["self"]
    version = self["version"]

    return dep(
        needs = [],
        build = script(
            make = [
                "CC=\"$CC\"; [ -n \"$CC\" ] || CC=cc; $CC -O2 -fPIC -c src/libinjection_sqli.c src/libinjection_xss.c src/libinjection_html5.c",
                "AR=\"$AR\"; [ -n \"$AR\" ] || AR=ar; $AR rcs libinjection.a libinjection_sqli.o libinjection_xss.o libinjection_html5.o",
                "CC=\"$CC\"; [ -n \"$CC\" ] || CC=cc; $CC -O2 -fPIC -shared $LDFLAGS -o libinjection.so libinjection_sqli.o libinjection_xss.o libinjection_html5.o",
                "install -d {prefix}/lib {prefix}/include {prefix}/lib/pkgconfig",
                "install -m 0644 src/libinjection.h src/libinjection_sqli.h src/libinjection_xss.h src/libinjection_html5.h src/libinjection_error.h {prefix}/include/",
                "install -m 0644 libinjection.a {prefix}/lib/libinjection.a",
                "install -m 0755 libinjection.so {prefix}/lib/libinjection.so",
                "printf '%s\\n' 'prefix={prefix}' 'exec_prefix={prefix}' 'libdir={prefix}/lib' 'includedir={prefix}/include' '' 'Name: libinjection' 'Description: SQL / SQLI tokenizer parser analyzer' 'Version: " + version + "' 'Libs: -L{prefix}/lib -linjection' 'Cflags: -I{prefix}/include' > {prefix}/lib/pkgconfig/libinjection.pc",
            ],
            shared = {
                "on": [],
                "artifacts": ["lib/libinjection.so"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libinjection.a"],
            },
        ),
        artifacts = ["include/libinjection.h", "lib/pkgconfig/libinjection.pc"],
        desc = "libinjection：SQL / SQLi / XSS 检测库，供 naxsi 组件链接",
    )


TARGET = target
