def target(ctx):
    self = ctx["self"]

    # static fold 时 librdkafka.a 的传递依赖（OpenSSL / zlib / libc）不会自动出现在
    # 上游 configure 的链接测试里，补到 extra-libs 与后续 AC_CHECK_LIB 的 LDFLAGS。
    prepare = [
        "sed -i 's|-L$RDKAFKA_DIR/$PHP_LIBDIR -lm|-L$RDKAFKA_DIR/$PHP_LIBDIR -lm -lssl -lcrypto -lz -ldl -lpthread|g' config.m4",
        # 后续 AC_CHECK_LIB 覆盖 LDFLAGS 时要保留构建环境的 -L 全局依赖路径。
        "sed -i 's|^  LDFLAGS=\"-L$RDKAFKA_DIR/$PHP_LIBDIR -lm|  LDFLAGS=\"$LDFLAGS -L$RDKAFKA_DIR/$PHP_LIBDIR -lm|' config.m4",
        # static in-tree 编译时 php_config.h 由 php.h 引入，rdkafka.c 顶部在 php.h 之前
        # 看不到 HAS_RD_KAFKA_TRANSACTIONS；改为无条件包含错误类头文件。
        "perl -0pi -e 's/#ifdef HAS_RD_KAFKA_TRANSACTIONS\\n#include \\\"kafka_error_exception.h\\\"\\n#endif/#include \\\"kafka_error_exception.h\\\"/' rdkafka.c",
        "sed -i '/^#ifdef HAS_RD_KAFKA_TRANSACTIONS$/d; /^#endif$/d' kafka_error_exception.h",
    ]

    return component(
        modules = ["rdkafka"],
        modes = ["static", "shared"],
        needs = ["librdkafka"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--with-rdkafka={dep:librdkafka}"],
        ini = "20-rdkafka.ini",
        desc = "Kafka 客户端扩展，依赖 librdkafka",
    )


TARGET = target
