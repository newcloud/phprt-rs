def target(ctx):
    return component(
        modules = ["http"],
        modes = ["static", "shared"],
        needs = ["libcurl", "zlib", "libbrotli", component("raphf")],
        tools = [tool("autoconf", min = "2.68")],
        # phprt 在所有组件编完后才统一写 shared 组件的 ini；configure 的
        # `php -m` 看不到尚未登记 raphf。依赖已由 needs 的 component("raphf")
        # 保证先装上，这里直接告诉 configure 检查已通过（头文件仍按正常路径查）。
        env = {"PECL_cv_HAVE_EXT_raphf": "yes"},
        prepare = [
            # config9.m4 的 autoconf 相对路径在 static fold 时会按 PHP 根目录解析；
            # 改成 prepare 时的绝对源码路径。PHP buildconf 会同时扫描 config.m4 和
            # config9.m4，因此把 config9.m4 内容写进 config.m4 后删掉 config9.m4。
            "if [ -f config9.m4 ]; then sed -i \"s|\\[., ext/http\\]|[$PWD]|\" config9.m4 && cp config9.m4 config.m4 && rm -f config9.m4; fi",
            # http 的 Makefile.frag 只在 all_targets 发布 src/*.h；先自行发布并去掉 clean 钩子。
            "for f in src/*.h; do test -f \"$(basename \"$f\")\" || cp \"$f\" .; done",
            "grep -q '^clean: http-clean-headers$' Makefile.frag && sed -i '/^clean: http-clean-headers$/d' Makefile.frag || true",
            # PHP 8.6 把 internal function 的 arg_info 换成 zend_arg_info；手建 closure 前
            # 先转换 ai_user_handler（含返回类型槽），否则指针类型不兼容。
            "grep -q 'phprt: php 8.6 arg_info' src/php_http_client_curl_user.c || perl -0pi -e 's|(static void \\*php_http_client_curl_user_init\\(php_http_client_t \\*client, void \\*user_data\\)\\n)|/* phprt: php 8.6 arg_info */\\n#if PHP_VERSION_ID >= 80600\\nstatic zend_arg_info *php_http_client_curl_user_arg_info;\\n#endif\\n\\n$1|; s|\\tctx->closure\\.internal_function\\.arg_info = \\(zend_internal_arg_info \\*\\) &ai_user_handler\\[1\\];|#if PHP_VERSION_ID >= 80600\\n\\tctx->closure.internal_function.arg_info = php_http_client_curl_user_arg_info + 1;\\n#else\\n\\tctx->closure.internal_function.arg_info = (zend_internal_arg_info *) &ai_user_handler[1];\\n#endif|; s|(\\tzend_declare_class_constant_long\\(php_http_client_curl_user_class_entry, ZEND_STRL\\(\"POLL_REMOVE\"\\), CURL_POLL_REMOVE\\);\\n\\n)(\\treturn SUCCESS;)|$1#if PHP_VERSION_ID >= 80600\\n\\tphp_http_client_curl_user_arg_info = pemalloc(sizeof(zend_arg_info) * 4, 1);\\n\\tfor (uint32_t i = 0; i < 4; i++) \\x7b\\n\\t\\tzend_convert_internal_arg_info(&php_http_client_curl_user_arg_info[i], &ai_user_handler[i], i == 0, 1);\\n\\t\\x7d\\n#endif\\n\\n$2|' src/php_http_client_curl_user.c",
            # PHP 8.6 的 stream filter ops 新增 seek 字段、alloc 增加 read/write seekable 参数；
            # 这里给 http 过滤器补 NULL seek 与 NEVER 定位策略。
            "grep -q 'phprt: php 8.6 stream_api' src/php_http_filter.c || perl -0pi -e 's|php_stream_filter_alloc\\(|PHP_HTTP_STREAM_FILTER_ALLOC(|g; s|(#include \"php_http_api.h\"\\n)|$1\\n/* phprt: php 8.6 stream_api */\\n#if PHP_VERSION_ID >= 80600\\n#define PHP_HTTP_STREAM_FILTER_ALLOC(fops, ptr, p) php_stream_filter_alloc((fops), (ptr), (p), PSFS_SEEKABLE_NEVER, PSFS_SEEKABLE_NEVER)\\n#else\\n#define PHP_HTTP_STREAM_FILTER_ALLOC(fops, ptr, p) php_stream_filter_alloc((fops), (ptr), (p))\\n#endif\\n|; s|(\\tPHP_HTTP_FILTER_FUNC\\([^)]*\\),\\n)|$1#if PHP_VERSION_ID >= 80600\\n\\tNULL,\\n#endif\\n|g' src/php_http_filter.c",
            "grep -q 'phprt: php 8.6 filter_create' src/php_http_filter.c || perl -0pi -e 's|#if PHP_VERSION_ID >= 70200\\nstatic php_stream_filter \\*http_filter_create\\(const char \\*name, zval \\*params, uint8_t p\\)|#if PHP_VERSION_ID >= 80600\\n/* phprt: php 8.6 filter_create */\\nstatic php_stream_filter *http_filter_create(const char *name, zval *params, bool p)\\n#elif PHP_VERSION_ID >= 70200\\nstatic php_stream_filter *http_filter_create(const char *name, zval *params, uint8_t p)|' src/php_http_filter.c",
            "grep -q 'phprt: php 8.6 stream_read' src/php_http_message_body.c || perl -0pi -e 's|_php_stream_read|php_http_stream_read_fn|g; s|(#include \"php_http_api.h\"\\n)|$1\\n/* phprt: php 8.6 stream_read */\\n#if PHP_VERSION_ID >= 80600\\n#define php_http_stream_read_fn php_stream_read\\n#else\\n#define php_http_stream_read_fn _php_stream_read\\n#endif\\n|' src/php_http_message_body.c",
            # PHP 8.6 只保留 php_stream_write；旧宏展开名 _php_stream_write 不再可用。
            "grep -q 'phprt: php 8.6 stream_write' src/php_http_message.c || perl -0pi -e 's|_php_stream_write|php_http_stream_write_fn|g; s|(#include \"php_http_api.h\"\\n)|$1\\n/* phprt: php 8.6 stream_write */\\n#if PHP_VERSION_ID >= 80600\\n#define php_http_stream_write_fn php_stream_write\\n#else\\n#define php_http_stream_write_fn _php_stream_write\\n#endif\\n|' src/php_http_message.c",
        ],
        # 必须依赖：raphf（PHP 组件，自动带入并按拓扑序先构建/加载）、libcurl、zlib、libbrotli。
        # 可选库（libevent / libidn2 / libicu / libidn / libidnkit / libidnkit2）暂不暴露，
        # 显式关闭以免按 libcurl 目录探测到宿主或树内库；PECL HTTP 的 iconv/hash 集成由
        # PHP 自身是否启用这些扩展决定，不写成硬组件依赖。
        ignored = {
            "--with-http-shared-deps": "默认开：保留对共享加载的 hash/iconv 扩展的运行时依赖声明",
        },
        configure = [
            "--with-http",
            "--with-http-zlib-dir={dep:zlib}",
            "--with-http-libbrotli-dir={dep:libbrotli}",
            "--with-http-libcurl-dir={dep:libcurl}",
            "--without-http-libevent-dir",
            "--without-http-libidn2-dir",
            "--without-http-libicu-dir",
            "--without-http-libidn-dir",
            "--without-http-libidnkit-dir",
            "--without-http-libidnkit2-dir",
        ],
        ini = "21-http.ini",
        desc = "PECL HTTP 扩展，依赖 RAPHF 和 libcurl",
    )


TARGET = target
