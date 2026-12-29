2026-12-29 接入 PIE 候选 PECL lzf 1.7.1（PHP 7.4～8.6）。

源码与实现：
- 来源 `https://pecl.php.net/get/LZF-1.7.1.tgz`，sha256
  `ec84ffdf47c19f334452e7c420a8e316ca9d93a31c489d1f4ba6953c331a4f4e`；上游索引
  `https://pecl.php.net/rest/r/lzf/allreleases.xml` 取 stable；缓存
  `/home/z/testphp/downloads/php-lzf/LZF-1.7.1.tgz`。包名为大写 `LZF`，小写 URL
  返回 404。
- `config.m4` 只有 `--enable-lzf`、`--enable-lzf-better-compression`（默认 no）和
  `--with-liblzf`（默认 no）；后两项不启用，recipe 记 `ignored`。默认编译随包
  `lib/lzf_c.c`、`lib/lzf_d.c`，无外部库、无 `needs`、无 `prepare`。
- 新增 `packages/components/php/lzf/`：
  - `package.toml`：compat `1.7` 覆盖 7.4～8.6（1.7.0 起要求 PHP >= 7.2）。
  - `source.toml`：`1.7` 线 / 1.7.1。
  - `lzf.star`：`modes = ["static", "shared"]`、`modules = ["lzf"]`、
    `tools = [tool("autoconf", min = "2.68")]`、configure `--enable-lzf`、
    ini `20-lzf.ini`。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加入
  `lzf = "1.7"`；各 full-ext 的 `[default_components]` 加入 `lzf = {}`；无新增 `[deps]`。
- 烟测：新增 `tests/php-ext/lzf.php`，覆盖 `lzf_compress` / `lzf_decompress` 往返、
  上游固定向量解压、空串返回 false、二进制/NUL/大文本、`lzf_optimized_for() === 1`、
  `lzf.compress` 流过滤器的 `ZV` 分块（小输入未压缩块与超过 65535 字节的压缩块）与
  损坏数据 warning + false；矩阵脚本自动执行。
- 上游 `lzf.decompress` 流过滤器实现是透传，上游 `tests/005.phpt` 标 XFAIL；未改上游代码。

验证结果：
- 最小矩阵（`--disable-default-component all --component lzf`，离线，JOBS=3 / PARALLEL=6）：
  - shared：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 全部 PASS，
    日志 `/home/z/testphp/lzf-test-shared/logs/`，总日志 `/tmp/opencode/lzf-shared.log`；
  - `STATIC=1`（PHP `--static` fold）：同样 8 个系列全部 PASS，
    日志 `/home/z/testphp/lzf-test-static/logs/`，总日志 `/tmp/opencode/lzf-static.log`；
  - 各系列 smoke 日志均为 `PHP <版本> smoke OK` + `lzf smoke ok`，无 warning / notice /
    deprecated / error。
- 8.5 单独 shared 验证先通过（`/home/z/testphp/lzf-test-85/logs/`，
  `/tmp/opencode/lzf-85.log`），随后跑完整 8 系列。
- `php-full-ext@8.6`、`php-zts-embed@8.6 --component lzf`、`php@8.6 --component lzf`
  的 `plan` 均通过并包含 `component:lzf`；full-ext 的 `lzf` 来自
  `[default_components]`。
- `audit php@8.5` / `audit php@8.6` 的 `component:lzf`：`--enable-lzf` 处置为
  `configure`，`--enable-lzf-better-compression` / `--with-liblzf` 处置为 `ignored`，
  `stale` / `features` 为空。两次完整 audit 退出码为 1，原因是隔离 build 目录中其他
  组件源码未解压（8.5 报 45 项、8.6 报 33 项），与 lzf 无关。
- 回归检查：`python3 scripts/check-bundles.py` 通过；`git diff --check` 通过。

未测 / 边界：
- 未跑上游 7 个 PHPT：`005.phpt` 的 `lzf.decompress` 流过滤器上游未实现（XFAIL），
  `002.phpt` 固定压缩输出依赖默认编译配置；烟测已覆盖固定向量解压、往返与
  `lzf.compress` 过滤器。
- 未跑 `php-full-ext@8.6` 完整安装、ZTS 变体；未启用
  `--enable-lzf-better-compression` 与 `--with-liblzf`。
- 随包 liblzf 3.6 的压缩输出不保证跨平台/跨编译配置完全相同，但压缩流互通。
