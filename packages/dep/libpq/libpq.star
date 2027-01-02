# libpq：只构建 PostgreSQL 的客户端库。
#
# 上游 configure 同时生成整个服务端的配置，但 make -C src/interfaces/libpq
# 只编 libpq 以及它需要的 pgcommon / pgport 共享归档。旧 PHP（7.4~8.3）只认
# pg_config，所以这里生成一个只回答安装路径的 pg_config。
#
# libpq.a 单独使用时会引用 libpgcommon_shlib.a / libpgport_shlib.a 的符号，
# PHP 只链 -lpq；把这两个 shlib 归档合并进 libpq.a，避免静态链接缺符号。
def target(ctx):
    self = ctx["self"]
    version = self["version"]

    pg_config = (
        "cat > {prefix}/bin/pg_config <<'EOF'\n"
        + "#!/bin/sh\n"
        + "prefix=$(CDPATH= cd -- \"$(dirname -- \"$0\")/..\" && pwd)\n"
        + "case \"$1\" in\n"
        + "  --includedir|--pkgincludedir) echo \"$prefix/include\" ;;\n"
        + "  --libdir|--pkglibdir) echo \"$prefix/lib\" ;;\n"
        + "  --bindir) echo \"$prefix/bin\" ;;\n"
        + "  --version) echo \"PostgreSQL " + version + "\" ;;\n"
        + "  --cppflags) echo \"-I$prefix/include\" ;;\n"
        + "  --libs) echo \"-lpq\" ;;\n"
        + "  *) exit 1 ;;\n"
        + "esac\n"
        + "EOF\n"
        + "chmod 755 {prefix}/bin/pg_config"
    )

    merge_static = (
        "cp {prefix}/lib/libpq.a {prefix}/lib/libpq-upstream.a && "
        + "cd {prefix}/lib && "
        + "printf 'CREATE libpq-combined.a\\nADDLIB libpq-upstream.a\\n"
        + "ADDLIB {build}/src/common/libpgcommon_shlib.a\\n"
        + "ADDLIB {build}/src/port/libpgport_shlib.a\\nSAVE\\nEND\\n' | ar -M && "
        + "mv libpq-combined.a libpq.a && rm -f libpq-upstream.a && "
        # pgcommon / pgport 已合进 libpq.a，pkg-config --static 不能再引用
        # 这两个独立归档（安装前缀里没有）。
        + "sed -i 's/ -lpgcommon -lpgport//g' {prefix}/lib/pkgconfig/libpq.pc"
    )

    return dep(
        needs = [],
        build = script(
            configure = [
                "./configure",
                "--prefix={prefix}",
                "--without-readline",
                "--without-zlib",
                "--without-icu",
                # PostgreSQL 自己给 libpq 追加 -Wl,-rpath,...,--enable-new-dtags，会把 phprt 的
                # --disable-new-dtags 覆盖成 DT_RUNPATH；关掉上游 rpath，只用 phprt 的 LDFLAGS。
                "--disable-rpath",
                "--disable-nls",
                "CFLAGS=-O2 -fPIC",
            ],
            make = [
                "make -C src/interfaces/libpq",
                "make -C src/interfaces/libpq install",
                "install -m644 src/include/postgres_ext.h src/include/pg_config.h src/include/pg_config_os.h {prefix}/include/",
                "install -d {prefix}/include/libpq",
                "install -m644 src/include/libpq/libpq-fs.h {prefix}/include/libpq/libpq-fs.h",
                "install -d {prefix}/bin",
                pg_config,
                merge_static,
            ],
            shared = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libpq.so"],
            },
            static = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libpq.a"],
            },
        ),
        desc = "PostgreSQL 客户端库 libpq，供 PHP pgsql / pdo_pgsql 扩展链接",
    )


TARGET = target
