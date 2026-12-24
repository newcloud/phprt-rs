# PECL xlswriter 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-xlswriter.yml` 与
`src/Package/Extension/xlswriter.php`；源码缓存位于
`/home/z/testphp/downloads/xlswriter-3.0.0.tgz`，解压副本在
`/tmp/opencode/xlswriter-src/xlswriter-3.0.0/`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `xlswriter` 3.0.0（PECL，BSD-2-Clause） |
| 上游地址 | `https://pecl.php.net/get/xlswriter-3.0.0` |
| sha256 | `a17986ad5ac09529513fc59b2871ca2b53eaec1c2c55cf00be60a292e85ade73` |
| PHP 要求 | `package.xml` 写 PHP >= 7.0.0；兼容目标为 PHP 7.4～8.6 |
| 依赖 | 复用既有 `packages/dep/zlib`（1.3）；可选 `openssl`（MD5 加速） |
| 源码布局 | 归档根目录为 `xlswriter-3.0.0/`（另有顶层 `package.xml`），`config.m4` 在扩展根 |

3.0.0 是 2026-06-14 起的正式 release，把 reader / writer 合并为统一内核，并新增
公式计算与已有 xlsx 的 round-trip 编辑；接口保持向后兼容。相较 2.0.3：
`--with-libxlsxwriter`（外部 libxlsxwriter）和 `--enable-reader` / `--disable-reader`
都已删除，reader 与随包 libxlsxwriter 始终编译。

## config.m4 选项与默认值

静态读取 3.0.0 `config.m4`（147 行）：

| 选项 | 默认 | 作用 |
| --- | --- | --- |
| `--with-xlswriter` / `--without-xlswriter` | 开启 | 启用扩展；`PHP_ARG_WITH` 生成 |
| `--with-openssl[=DIR]` | `no` | 用 OpenSSL 的 MD5 替换随包 `md5.c`，只影响 worksheet 计算内部 MD5 |

- 3.0.0 没有 `--enable-reader`，不再接受该选项；reader 无条件编译并出现在
  `phpinfo()`（`bundled libxlsx reader: enabled`）。旧 2.0.3 的 `--enable-reader`
  已由上游移除，因此本配方不传该参数。
- 3.0.0 没有 `--with-libxlsxwriter`，只使用随包的 libxlsx 源码；`config.m4` 写死
  `xlswriter_sources` 并 `AC_MSG_RESULT([use the bundled library])`。旧 2.0.3 的
  `--with-libxlsxwriter` 也随 3.0.0 重构移除。
- `--enable-debug` 由 `AC_ARG_ENABLE(debug)` 接受，只用于调试，配方记入 `ignored`。
- `--with-xlswriter=shared` 形式由 PHP 的 `PHP_ARG_WITH` / `ext_shared` 处理，
  phprt 的 shared 模式继续由 standalone `phpize` 传入 `--with-xlswriter`。

## 上游源码与依赖关系

- 扩展源码共 50 个 C 文件：
  - `xlswriter.c` + `kernel/{excel,format,chart,validation,rich_string,conditional_format,table,help,read,csv,write,common,exception,resource,formula_ast}.c`；
  - 随包 `library/libxlsx/src/*.c`（writer + formula + zip_io + edit）；
  - 随包 `library/libexpat/expat/lib/{xmlparse,xmlrole,xmltok,loadlibrary}.c`（reader XML 解析）；
  - 随包 `library/libxlsx/third_party/minizip/{ioapi,mztools,unzip,zip}.c` 与
    `third_party/{tmpfileplus,dtoa,md5}`；
  - 不使用外部 libxlsxwriter、libxlsxio、minizip 或 expat。
- 与内置扩展的关系：
  - `zip` 依赖 libzip，xlswriter 用自带的旧版 minizip（符号 `zipOpen` / `unzOpen` /
    `zipOpenNewFileInZip` 等），两者符号名不同，没有冲突；xlswriter 不调用 PHP
    `ZipArchive`，也不需要 PHP `zip` 组件。
  - `zlib`：`library/libxlsx/src/packager.c`、`source_package.c` 与 minizip 的
    `zip.c` / `unzip.c` 直接 `#include <zlib.h>` 并调用 `crc32()` / `inflate*()` /
    `deflate*()`。`config.m4` 只加 include 路径和 `-DNOCRYPT -DNOUNCRYPT`，
    **没有** `PHP_ADD_LIBRARY_WITH_PATH(z, ...)`；因此配方把 `zlib` 放进 `needs`，
    并 `prepare` 在 `PHP_SUBST(XLSWRITER_SHARED_LIBADD)` 前插入：
    ```m4
    # phprt: link zlib pkgconfig
    PHP_ADD_LIBRARY_WITH_PATH(z, `pkg-config --variable=libdir zlib 2>/dev/null`, XLSWRITER_SHARED_LIBADD)
    ```
    在 configure 时由构建环境 `PKG_CONFIG_PATH`（`shared` / `static` 变体各自的树内
    前缀）解析 zlib 目录，同时覆盖 shared 和 static 的 `-L` / `-lz`。
    **不能**在 `prepare` 里写死 `{dep:zlib}` 路径：组件源码会跨 shared / static
    复用，已打补丁的 config.m4 会把其中一个变体的绝对路径固定下来；PHP <= 8.2
    的 static 构建不把环境 `LDFLAGS` 保留进 `EXTRA_LDFLAGS`，结果会落到系统
    `/lib64/libz.so.1`（8.3+ 因保留环境路径而掩盖了问题）。用 pkg-config 现算
    目录后 7.4～8.6 static 都链接树内 `libz.a`。
  - `expat`：随包源码编译进扩展，PHP 核心的 XML 扩展用 libxml2，不共享 expat
    符号；不需要外部 expat。
- 可选 OpenSSL：`config.m4` 在 `--with-openssl` 时检查
  `openssl/md5.h` 并 `PHP_SETUP_OPENSSL` / 链接 `crypto`，定义 `USE_OPENSSL_MD5`；
  默认关闭时编译随包 `md5.c`，功能等价，不依赖 OpenSSL。配方把它做成默认关闭的
  `openssl` feature（`needs = ["openssl"]`，
  `configure = ["--with-openssl={dep:openssl}"]`），默认不用。
- 符号/静态折叠：
  - `php_xlswriter.h` 声明 `phpext_xlswriter_ptr = &xlswriter_module_entry`，
    `xlswriter.c` 定义 `zend_module_entry xlswriter_module_entry` 并使用
    `ZEND_GET_MODULE(xlswriter)`，module entry 名与头文件一致，static fold 不需要
    重命名补丁。
  - `CONFIG_DL_XLSWRITER` 由 PHP 构建系统生成；`xlswriter.c` 的 RINIT 在
    `ZTS` 下使用 `ZEND_TSRMLS_CACHE_UPDATE()`，与 PHP 7.4～8.6 兼容。
  - 随包 `md5.c` 定义 `MD5_Init` / `MD5_Update` / `MD5_Final`，与静态链接进 PHP 的
    OpenSSL（libcrypto.a 也导出同名符号）存在潜在重名；PHP 8.5 `--static` 同时选择
    `xlswriter` 与内置 `openssl` 扩展实测链接、加载和烟测通过，未发生重名（openssl
    静态库按需拉取的对象未与随包 md5 冲突），不需要给 MD5 符号加前缀。
  - 随包 expat 使用 `XML_*` 符号，minizip 使用 `zip*` / `unz*`，与 PHP 核心和其它
    内置扩展无同名；reader 需要 `XML_POOR_ENTROPY`（上游已加）。

## PHP 8.6 与低版本兼容

- 上游代码用 `#if PHP_VERSION_ID >= 80000` / `>= 80100` 处理旧系列差异，
  `package.xml` 最低 PHP 7.0.0。
- PHP 8.6 实测发现一处 API 变化：`php_idate()` 从 `int php_idate(char, time_t, bool)`
  改为 `bool php_idate(char, time_t, bool, int *result)`。上游 `kernel/common.c`
  的 `timestamp_to_datetime()` 仍按三参数调用，编译失败。`prepare` 在 8.6 系列把
  调用改为本地包装 `xlswriter_idate()`：8.6 分支用 `php_idate(..., &result)` 并
  返回 `result`，旧系列宏展开为原来的 `php_idate(...)`；带
  `phprt: php 8.6 php_idate` 标记保证幂等。
- 其它 8.6 已移除 API（`ZEND_PARSE_PARAMS_THROW`、`INI_INT`、`INI_STR`、
  `zval_dtor`、`XtOffsetOf`）在 3.0.0 源码中未使用；源码主要用
  `ZEND_PARSE_PARAMETERS_START` 与 `ZEND_BEGIN_ARG_INFO_EX`。
- 7.4～8.5 shared / static 实测编译、加载与读写烟测通过（见验证记录）。

## 落点

- 新增 `packages/components/php/xlswriter/{package.toml,source.toml,xlswriter.star}`：
  `modes = ["static", "shared"]`、`needs = ["zlib"]`、`configure = ["--with-xlswriter"]`、
  ini `20-xlswriter.ini`，compat 3.0 = PHP 7.4～8.6；`package.toml` 依赖声明
  `zlib = ["1.3"]` 与可选 `openssl = ["1.1.1", "3.0", "3.5", "4.0"]`。
- Bundle：完成后把 `xlswriter = "3.0"` 写入各版本 `php@` / `php-full-ext@` 及
  `php-zts-embed@8.6`，`[deps]` 保留既有 `zlib` 默认线；full-ext 的
  `[default_components]` 加入 `xlswriter`。
- 文档：`docs/manual/PHP.md` 扩展矩阵、`docs/design/PHP-8.6-EXTENSIONS.md`（若需
  8.6 补丁）、父计划勾选与下一项。

## 验证计划

- 组件落地后先构建 PHP 8.5 / 8.6 shared 与 `--static` 最小安装，复用
  `.phprt/opt`，加 `--disable-default-component all --component xlswriter --sapi cli`。
- 通过后补齐 7.4～8.6 各系列 shared / static 最小矩阵，8.5 / 8.6 跑 `audit`。
- 烟测：用 `Vtiful\Kernel\Excel` 写两个 sheet（字符串、数字、公式），检查
  `php --ri xlswriter` 的 reader 状态，再用 `openFile()->openSheet()->getSheetData()`
  读回比对；shared 检查 `ldd`，static 检查 `myphp -n` 加载且不依赖无关动态库。
- 另测启用 `openssl` feature 的 shared / static（至少 8.5），确认可选 MD5 路径与
  静态符号无冲突（测试结果见同目录 `note.md`）。

## 日志与记录

- 源码分析与实现记录：本目录；
- 验证脚本与日志摘要：`tests/ci/history/<时间>-ext-xlswriter/`。
