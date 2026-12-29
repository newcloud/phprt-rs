# lzf 1.7.1 源码与接入分析（2026-12-29）

## 来源

| 项 | 值 |
| --- | --- |
| 扩展 | PECL `lzf` |
| 版本线 / 补丁 | `1.7` / 1.7.1 |
| 下载地址 | `https://pecl.php.net/get/LZF-1.7.1.tgz` |
| sha256 | `ec84ffdf47c19f334452e7c420a8e316ca9d93a31c489d1f4ba6953c331a4f4e` |
| 上游索引 | `https://pecl.php.net/rest/r/lzf/allreleases.xml`（stable） |
| 许可 | PHP License 3.01；随包 liblzf 为 2-clause BSD（部分文件另附 GPLv2 选项） |
| 本地缓存 | `/home/z/testphp/downloads/php-lzf/LZF-1.7.1.tgz`（另放 `downloads/lzf/` 备查） |

下载地址里的包名是大写 `LZF`；小写 `lzf-1.7.1.tgz` 返回 404，因此 `source.toml` 的
artifact URL 与 upstream join 都写 `LZF-{link}.tgz`。

## 上游 configure 与源码布局

- `config.m4` 三个选项：`--enable-lzf`（总开关）、`--enable-lzf-better-compression`
  （默认 `no`，设 `PHP_LZF_ULTRA_FAST=0`）、`--with-liblzf[=DIR]`（默认 `no`，使用随包
  `lib/`）。recipe 固定 `--enable-lzf`，后两项记 `ignored`。
- 源码：`lzf.c`、`filter.c`、`lib/lzf_c.c`、`lib/lzf_d.c`（随包 liblzf 3.6，`lzf.h` 的
  `LZF_VERSION 0x0105` 是 API 版本 1.5）；`config.m4` 用
  `PHP_ADD_BUILD_DIR($ext_builddir/lib, 1)` / `PHP_ADD_INCLUDE([$ext_srcdir/lib])` 把
  `lib/` 编进扩展，无外部库、无 `needs`、不需要 `prepare`。
- 1.7.0 起要求 PHP >= 7.2；`lzf.c` 对 PHP < 8.0 使用 `lzf_legacy_arginfo.h`，`filter.c`
  在 PHP >= 8.6 给 `php_stream_filter_ops` 加 `seek` 字段位置的空项并改用新的
  `php_stream_filter_alloc(..., PSFS_SEEKABLE_NEVER, PSFS_SEEKABLE_NEVER)` 签名；
  1.7.1 的 changelog 即此次 8.6 过滤器修复。compat `1.7` 覆盖 7.4～8.6，不限制平台。
- 单一系列，7.4～8.6 共 8 个系列。

## 运行行为要点

- 函数：`lzf_compress(string): string|false`、`lzf_decompress(string): string|false`、
  `lzf_optimized_for(): int|false`。默认随包 liblzf 且不启用 better-compression，编译宏
  `PHP_LZF_ULTRA_FAST=1`，`lzf_optimized_for()` 返回 `1`（长度类型 int）。
- `lzf_compress('')` 在 liblzf 的 `in_len == 0` 分支返回 0，扩展返回 `false`。
- 压缩结果可能比输入大（上游测试 `006.phpt` 专门覆盖随机二进制）；`lzf_compress` 的
  输出缓冲区为 `arg_len + max(128, arg_len / 25)`，超出时 liblzf 返回 0，扩展返回 `false`。
- `lzf_decompress` 按输出不足（`errno == E2BIG`）倍增重试；数据损坏（`EINVAL`）发
  `E_WARNING`（消息含 `LZF decompression failed`）并返回 `false`。
- 流过滤器注册 `lzf.compress` 与 `lzf.decompress`。`lzf.compress` 按 64KB-1 分块，每块前
  加 `ZV` 头：未压缩块为 5 字节 `Z V 0 usize(2, BE)` + 原文，压缩块为 7 字节
  `Z V 1 csize(2, BE) usize(2, BE)` + raw LZF 数据；小块（如上游 004 的 29 字节文本）
  压缩后放不进 `buffer_pos` 大小的输出缓冲，会走未压缩块。`lzf.decompress` 的实现是
  直接 `PSFS_PASS_ON` 透传，**没有解压**；上游 `005.phpt` 标记 `--XFAIL--`。
- `lzf_optimized_for()` 在用系统 liblzf（`HAVE_LIBLZF`）时返回 `false`；本组件未启用
  `--with-liblzf`。

## 组件与 bundle 落点

- `packages/components/php/lzf/`
  - `package.toml`：compat `1.7` 覆盖 7.4～8.6。
  - `source.toml`：`1.7` 线 artifact 1.7.1。
  - `lzf.star`：`modes = ["static", "shared"]`、`modules = ["lzf"]`、
    `tools = [tool("autoconf", min = "2.68")]`、`configure = ["--enable-lzf"]`、
    ini `20-lzf.ini`，ignored 记两项可选 configure 开关。
- bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `lzf = "1.7"`；各 full-ext `[default_components]` 加入 `lzf = {}`；无新增 `[deps]`。

## 验证方式

- 矩阵：`tests/ci/php-ext-matrix.sh --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" lzf`
  在最小安装（`--disable-default-component all`）下跑 shared 与 `STATIC=1`（PHP `--static`
  fold），共 16 个用例。
- 功能烟测：`tests/php-ext/lzf.php`（矩阵自动执行）覆盖固定向量解压、文本/二进制往返、
  空串、`lzf_optimized_for()`、`lzf.compress` 流过滤器的 `ZV` 分块解析（小块未压缩块与
  超过 64KB-1 的压缩块）以及损坏数据 warning。
- 未跑上游 PHPT（`005.phpt` 因为 `lzf.decompress` 流过滤器未实现，上游自己就是 XFAIL）。
