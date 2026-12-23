def target(ctx):
    return component(
        modules = ["mysqlnd_ed25519"],
        # 上游是 PIE 发布的 mysqlnd 认证插件（config.m4 使用 $ext_shared，
        # PHP_REQUIRE_CXX / PHP_ADD_EXTENSION_DEP），静态折叠不支持，提供 shared。
        modes = ["shared"],
        # 复用 PHP 内置 mysqlnd；通过选择内置 mysqli 组件确保 PHP 配置启用 mysqlnd。
        needs = ["libsodium", "openssl", component("mysqli")],
        tools = [tool("autoconf", min = "2.68")],
        prepare = [
            "grep -q 'phprt: php 8.6 mysqlnd auth callback' php_mysqlnd_ed25519.c || perl -0pi -e 's~\\tconst MYSQLND_SESSION_OPTIONS\\* const session_options, const MYSQLND_PFC_DATA\\* const pfc_data,\\n~/* phprt: php 8.6 mysqlnd auth callback */\\n#if PHP_VERSION_ID >= 80600\\n\\tconst MYSQLND_PFC_DATA* const pfc_data,\\n#else\\n\\tconst MYSQLND_SESSION_OPTIONS* const session_options, const MYSQLND_PFC_DATA* const pfc_data,\\n#endif\\n~' php_mysqlnd_ed25519.c",
        ],
        configure = ["--with-mysqlnd_ed25519"],
        ini = "20-mysqlnd_ed25519.ini",
        desc = "MariaDB mysqlnd Ed25519 认证插件（shared）",
    )


TARGET = target
