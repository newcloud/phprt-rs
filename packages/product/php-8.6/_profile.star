# PHP 所有系列共用的产品 profile。
#
# 版本差异（更高工具要求、特殊 CFLAGS）在系列 recipe 里用 extend_profile 覆盖。

PHP_INI = """[PHP]
date.timezone = Asia/Shanghai
memory_limit = 256M
error_reporting = E_ALL
display_errors = On
log_errors = On
"""

SSL_INI = """; 由 phprt 生成
openssl.cafile = "${SSL_CERT_FILE}"
curl.cainfo    = "${SSL_CERT_FILE}"
"""

# 外部扩展 static fold 时，phprt 会把组件源码复制进 ext/<name> 并写 .phprt-fold-external 标记；PHP 发布包的
# configure 是打包时生成的，必须用 buildconf 重新扫描 ext/ 才会识别新扩展。
# 没有外部 fold 组件时命令什么都不做，也不需要 autoconf。
# Clang 不认 PHP 8.5 及以前 Zend.m4 尝试探测的 GCC 专用告警选项，
# 但它的探测方式仍会把这些选项写进 CFLAGS；在 clang 构建时跳过它们。
CLANG_WARNING_PREPARE = ["""case "$CC" in *clang*)
  if [ -f Zend/Zend.m4 ]; then sed -i -e 's/\[CFLAGS="\$CFLAGS -Wimplicit-fallthrough=1"\]/[:]/' -e 's/\[CFLAGS="-Wduplicated-cond \$CFLAGS"\]/[:]/' -e 's/\[CFLAGS="-Wlogical-op \$CFLAGS"\]/[:]/' Zend/Zend.m4; fi
  if [ -f configure ]; then sed -i -e 's/CFLAGS="\$CFLAGS -Wimplicit-fallthrough=1"/:/' -e 's/CFLAGS="-Wduplicated-cond \$CFLAGS"/:/' -e 's/CFLAGS="-Wlogical-op \$CFLAGS"/:/' configure; fi
  ;;
esac"""]

EXT_FOLD_PREPARE = CLANG_WARNING_PREPARE + [
    'if [ -f .phprt-fold-external ]; then ./buildconf --force; fi',
]

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("pkg-config", min = "0.29"),
        tool("patchelf", min = "0.13"),
        tool("perl", min = "5.20"),
        tool("m4", min = "1.4"),
        "sh",
    ],
    modes = {
        "static": mode(strategy = "fold"),
        "shared": mode(
            strategy = "standalone",
            steps = [
                "phpize",
                "./configure --with-php-config={tree}/bin/php-config {flags}",
                "make",
                "make install",
            ],
            artifacts = ["lib/php/extensions/*/{name}.so"],
        ),
    },
    defaults = {"bundled": "static", "external": "shared"},
    bundled_path = "ext/{name}",
    runtime = runtime(
        lib_dir = "lib/phprt",
    ),
    register = {"shared": "php-ini"},
    backup = backup(
        relative_dir = "backup",
        name = "{timestamp}_{component}.ini",
    ),
    post_install = [
        ensure_dir("etc/conf.d"),
        write_file("etc/php.ini", PHP_INI, if_missing = True),
        ensure_dir("etc/ssl"),
        copy_ca_bundle("etc/ssl/cert.pem", [
            "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
            "/etc/ssl/certs/ca-certificates.crt",
            "/etc/pki/tls/certs/ca-bundle.crt",
            "/etc/ssl/cert.pem",
        ]),
        write_file("etc/conf.d/00-ssl.ini", SSL_INI),
        write_component_ini("etc/conf.d", register = "php-ini"),
    ],
    verify = ["{tree}/bin/php", "-v"],
    verify_modules = "{tree}/bin/php -m",
    entry = "myphp-{series}",
    entry_template = "entry.sh",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "php-config-m4",
)
