# Swoole 4.8 版本线：needs / configure / prepare / ignored 只针对 4.8。


def target(ctx):
    reason = "swoole 默认探测并链接 brotli，由 PHP 进程加载 libbrotli（brotli 扩展或静态链接）"

    return component(
        modules = ["swoole"],
        modes = ["static", "shared"],
        needs = ["libcurl", "openssl", component("curl")],
        tools = [tool("autoconf", min = "2.68")],
        # 4.8 无条件编译 bundled nghttp2；recipe 不打开 --enable-http2，
        # 把 bundled 源码也放进 http2 条件里，避免和 PHP 静态链入的 nghttp2 重复。
        prepare = [
            "grep -q 'phprt: bundle nghttp2 only with http2' config.m4 || perl -0pi -e 's!(    swoole_source_file=\"\\$swoole_source_file \\\\\\n(?:        thirdparty/nghttp2/nghttp2_[^\\n]+ \\\\\\n)*        thirdparty/nghttp2/nghttp2_hd_huffman_data\\.c\")!    # phprt: bundle nghttp2 only with http2\\n    if test \"\\$PHP_HTTP2\" = \"yes\"; then\\n$1\\n    fi!' config.m4",
        ],
        # 4.8 默认 --enable-brotli=yes，configure 找到 libbrotli 就会链接
        # libbrotlienc/libbrotlidec；库的加载依托 PHP 进程，swoole 本身不加载，
        # recipe 也不声明 libbrotli，只跳过运行时审计的未声明告警。
        runtime_ignore = {
            "libbrotlienc.so.1": reason,
            "libbrotlidec.so.1": reason,
        },
        dep_configure = {"libcurl": ["--enable-swoole-curl"]},
        # 生产环境常用的异步 DNS；只在选中时引入 c-ares。
        features = {
            "cares": feature(
                needs = ["c-ares"],
                configure = ["--enable-cares"],
            ),
        },
        ignored = {
            "--enable-asan": "调试用途：只用于测试",
            "--enable-debug": "调试用途：不用于发布构建",
            "--enable-debug-log": "调试用途：日志开销大",
            "--enable-mysqlnd": "少用：需要 PHP mysqlnd 扩展，当前不构建",
            "--enable-sockets": "少用：需要 PHP sockets 扩展",
            "--enable-swoole-coverage": "调试用途：代码覆盖率",
            "--enable-swoole-dev": "调试用途：开发者模式，不用于发布",
            "--enable-thread-context": "调试用途：配合线程模式",
            "--enable-trace-log": "调试用途：日志开销大",
            "--with-brotli-dir": "缺依赖（未排期）：brotli",
            "--enable-brotli": "缺依赖（未排期）：brotli；上游默认尝试，找不到库时自动跳过",
            "--enable-swoole": "默认启用：上游 enable_swoole 默认 yes",
            "--with-jemalloc-dir": "少用：jemalloc 内存分配器，未排期",
            "--with-openssl-dir": "少用：这一线用 --enable-openssl 打开 SSL，不单独指定目录",
            "--enable-http2": "少用：需要 nghttp2，未排期",
            "--enable-swoole-json": "少用：启用自带的 JSON 解码",
        },
        # 4.8 用 --enable-openssl 打开 SSL，路径走 phprt 的 CPPFLAGS / LDFLAGS。
        configure = ["--enable-openssl"],
        ini = "27-swoole.ini",
        desc = "Swoole 扩展",
    )


TARGET = target
