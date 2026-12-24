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
    image = image(
        entrypoint = ["{tree}/bin/php"],
        env = {
            "PATH": "{tree}/bin",
            "PHPRC": "{tree}/etc/php.ini",
            "PHP_INI_SCAN_DIR": "{tree}/etc/conf.d",
            "SSL_CERT_FILE": "{tree}/etc/ssl/cert.pem",
        },
        workdir = "/",
        config = {
            "etc/conf.d/00-image.ini": "image.ini",
        },
    ),
)


# PHP 7.4–8.5 的 Zend.m4 还没有 PHP 8.6 的 LTO 修复：LTO 链接时需要
# 把 Zend 全局寄存器使用的寄存器固定住（x86_64 为 r14/r15 等），否则 GCC 报
# "global register variable follows a function definition"。
# Clang 的 LTO（thin / full，bfd+LLVMgold 与 lld 都一样）在链接期遇到“同一单元里又被取
# 地址的 ifunc”会在 computeDeadSymbols 里段错误（Clang 19 / 21 实测，最小复现见
# tests/ci/history/20261225-0100-clang-lto/）。PHP 的 mbstring utf16 过滤器正是这种写法。
# Clang 开 LTO 时让 configure 认为不支持 ifunc：PHP 改为在 MINIT 里按 CPU 选函数指针，
# 仍然按运行时 CPU 选用 AVX2 实现。
CLANG_LTO_ENV = {"ax_cv_have_func_attribute_ifunc": "no"}

def php_lto_profile(ctx):
    # 固定寄存器只给 GCC：Zend 在 GCC 下用 r14/r15 等全局寄存器变量，LTO 跨单元
    # 优化时必须禁止其他代码占用它们。Clang 下 configure 检测全局寄存器为 no，
    # x86_64 的 clang 也不认 -ffixed-r14；Clang 只用 phprt 注入的 thin LTO 参数。
    if not ctx["lto"]:
        return PROFILE
    if ctx["compiler"] == "clang":
        return extend_profile(PROFILE, env = CLANG_LTO_ENV)
    if ctx["compiler"] != "gcc":
        return PROFILE
    arch = ctx["platform"]["triple"].split("-")[0]
    fixed = {
        "x86_64": "-ffixed-r14 -ffixed-r15",
        "i386": "-ffixed-esi -ffixed-edi",
        "i686": "-ffixed-esi -ffixed-edi",
        "aarch64": "-ffixed-x27 -ffixed-x28",
        "powerpc64": "-ffixed-r14 -ffixed-r15",
        "powerpc64le": "-ffixed-r14 -ffixed-r15",
        "riscv64gc": "-ffixed-x18 -ffixed-x19",
        "riscv64": "-ffixed-x18 -ffixed-x19",
    }.get(arch)
    if fixed == None:
        fail("PHP 的 GCC LTO 不支持当前架构 " + ctx["platform"]["triple"])
    return extend_profile(PROFILE, env = {"LDFLAGS": fixed})

# PHP 7.4–8.5 自带的 libtool 1.5 会在共享库链接时丢掉 -flto / -ffixed-*；
# 按 PHP 8.6 上游做法把这两个参数加入 ltmain.sh 的透传列表。只在 LTO 开启时
# 修改源码中的 build/ltmain.sh；configure 生成的 libtool 和 make install 后的
# phpize 构建文件都会复用这份修改。
def php_lto_prepare(ctx):
    if not ctx["lto"]:
        return EXT_FOLD_PREPARE
    return EXT_FOLD_PREPARE + [
        "sed -i 's/-fprofile-\\*|-F\\*|@\\*)/-fprofile-*|-flto*|-ffixed-*|-fno-lto|-F*|@*)/' build/ltmain.sh",
        "grep -q -- '-flto\\*|-ffixed-\\*' build/ltmain.sh",
    ]
