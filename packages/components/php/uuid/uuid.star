def target(ctx):
    self = ctx["self"]
    prepare = [
        # 上游 config.m4 的目录扫描顺序是显式目录、/usr/local、/usr，后命中的
        # 会覆盖显式 --with-uuid；显式目录命中后 break，避免链到宿主 libuuid。
        "grep -q 'phprt: keep explicit uuid dir' config.m4 || perl -0pi -e 's~(      PHP_UUID_DIR=\"\\$dir\"\\n)~$1      break # phprt: keep explicit uuid dir\\n~' config.m4",
    ]
    if ctx["product_series"] == "7.4":
        # PHP 7.4 的 PHP_CHECK_FUNC_LIB 用 `main()`（隐式 int）做运行探测；
        # GCC 15 把 implicit-int 当错误，探测全部失败，HAVE_UUID_TYPE /
        # HAVE_UUID_VARIANT / HAVE_UUID_TIME 不会被定义。树内 libuuid 固定提供
        # 这三个函数，不存在 md5/sha1/time64，直接写宏。
        prepare += [
            "grep -q 'phprt: php 7.4 uuid funcs' config.m4 || perl -0pi -e 's~  PHP_CHECK_FUNC_LIB\\(uuid_type, uuid\\)\\n  PHP_CHECK_FUNC_LIB\\(uuid_variant, uuid\\)\\n  PHP_CHECK_FUNC_LIB\\(uuid_generate_md5, uuid\\)\\n  PHP_CHECK_FUNC_LIB\\(uuid_generate_sha1, uuid\\)\\n  PHP_CHECK_FUNC_LIB\\(uuid_time, uuid\\)\\n  PHP_CHECK_FUNC_LIB\\(uuid_time64, uuid\\)~  dnl phprt: php 7.4 uuid funcs\\n  AC_DEFINE(HAVE_UUID_TYPE, 1, [ ])\\n  AC_DEFINE(HAVE_UUID_VARIANT, 1, [ ])\\n  AC_DEFINE(HAVE_UUID_TIME, 1, [ ])~' config.m4",
        ]

    return component(
        modules = ["uuid"],
        modes = ["static", "shared"],
        needs = ["libuuid"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--with-uuid={dep:libuuid}"],
        ini = "20-uuid.ini",
        desc = "UUID 生成与解析扩展，依赖树内 libuuid",
    )


TARGET = target
