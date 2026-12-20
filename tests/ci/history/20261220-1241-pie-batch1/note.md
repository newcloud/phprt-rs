2026-12-20 12:41 PIE Supported 第一批：内置 XML 四件套 + zstd / brotli。

阶段 1 源码分析（批次统一记录）：
- 内置 XML（PHP 7.4～8.6 源码自带，默认关闭，BUILTIN_DISABLE 已有 --disable-*）：
  - simplexml：`--enable-simplexml`，依赖 libxml 扩展与 libxml2；
  - xml：`--enable-xml`，默认 libxml2；`--with-expat` 记 ignored（不引入 expat）；
  - xmlreader：`--enable-xmlreader`，依赖 libxml 扩展与 libxml2；`HAVE_DOM` 时包含
    `ext/dom/xml_common.h` / `ext/dom/dom_ce.h`；
  - xmlwriter：`--enable-xmlwriter`，依赖 libxml 扩展与 libxml2；
  - 四者均声明 static/shared，libxml2 线跟随系列（7.4/8.0 为 2.11，其余 2.15）。
- zstd 0.19.1（PECL `zstd` 稳定版，源码包自带 zstd 拷贝）：
  - configure 选项：`--enable-zstd`、`--with-libzstd`（走 pkg-config libzstd >= 1.4，
    树内 dep 为 1.6.0）、`--enable-apcu`（不做 APCu 探测，ignored）、
    `--enable-coverage`（调试，ignored）；
  - 采用 `--with-libzstd` 使用树内 `packages/dep/libzstd`，不编源码包内拷贝。
- brotli 0.21.1（PECL `brotli` 稳定版，源码包自带 brotli 拷贝）：
  - configure 选项：`--enable-brotli`、`--with-libbrotli`（走 pkg-config
    libbrotlienc / libbrotlidec >= 0.6，树内 dep 为 1.2.1）、`--enable-apcu`
    （ignored）；
  - 采用 `--with-libbrotli` 使用树内 `packages/dep/libbrotli`，不编源码包内拷贝。

阶段 2 落点与冲突处理：
- 新增 PHP 7.4～8.6 各系列 `ext/{simplexml,xml,xmlreader,xmlwriter}.star`，各
  `package.toml` 登记 `libxml2` 依赖线；
- 新增 `packages/components/php/zstd/`（0.19.1）与 `packages/components/php/brotli/`
  （0.21.1），显式链接树内依赖；bundle 顶层增加扩展默认线，full-ext 加入默认组件；
- 扩展名与旧 dep 包同名会触发 Package id / catalog 源码段 / bundle 顶层与 `[deps]`
  冲突；按 `libprotobuf` 先例把 `packages/dep/zstd` / `brotli` 改名为
  `libzstd` / `libbrotli`，同步更新 libcurl / libzip / libtiff / GreatSQL / nginx /
  FrankenPHP / 平台 bundle 的依赖引用、测试和文档。

验证结果：
- 8 个系列 × 6 个组件 plan 全部通过；
- `OFFLINE=1 OPT_DIR=... BUILD_DIR=... test.sh`：PHP 7.4～8.6 每个系列一次安装编译
  6 个组件全部通过（内置 XML static fold，zstd / brotli shared），
  `extension_loaded` 与最小功能烟测通过：simplexml/xml/xmlreader/xmlwriter、
  zstd_compress/zstd_uncompress 往返、brotli_compress/brotli_uncompress 往返；
  shared 模块从安装树 `lib/phprt` 解析 libzstd / libbrotli；
- 7.4 额外以 `MODE=shared` 验证 XML 四件套 shared 编译、加载和功能通过；
- `audit php@8.6`：本批新组件上游选项全部处置（simplexml/xml/xmlreader/xmlwriter
  configure 或 ignored；zstd/brotli configure + ignored），仅余预存 parallel/ssh2
  源码未解压提示；
- `php-zts-embed@8.6` plan 通过；`php-full-ext@8.6` 已把内置 XML 四件套加入默认组件（连同 zstd/brotli，默认共 35 个扩展），plan 通过；
- `cargo fmt --check`、`scripts/check-bundles.py`、`scripts/check-docs.py check`、
  `git diff --check` 通过；全量 `cargo test -q` 通过（EXIT=0，含新增 XML + zstd/brotli 8 系列 plan 回归与依赖改名后的 frankenphp/greatsql/php 系列回归）。

没测：
- 7.4 以外系列的内置 XML shared 单独组合未逐一实跑；已由 7.4 shared + 各系列
  static fold 覆盖两套构建路径。XML + `dom` shared/static 的交叉组合未单独实跑。
