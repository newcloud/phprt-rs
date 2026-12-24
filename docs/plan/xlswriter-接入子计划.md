# xlswriter 接入子计划

父计划：[static-php-cli-剩余扩展接入方案](static-php-cli-剩余扩展接入方案.md) C3 `xlswriter` 一项。

## 目标

新增外部组件 `php/xlswriter`，支持 shared / static 两种模式，加入对应 PHP 版本的 Bundle，并完成最小验证、文档和提交。

## 约束

- `package.toml` 不手写 `id`；依赖用逻辑名；源码段默认 `php-xlswriter`。
- 不运行 `cargo test`，不恢复已删除的集成测试；C2 矩阵仍暂停。
- 在 `/home/z/testphp/phprtv3` 根目录测试，复用 `.phprt/opt`，用 `--disable-default-component all --component xlswriter --sapi cli` 减少编译。
- 只实现计划里写明的选项；其它选项先问用户。
- 提交按路径隔离，不暂存、不还原并行会话的 LTO/Clang 改动。

## 步骤

### 1. 上游分析

- [x] 选定版本：优先 PECL / GitHub 正式 release，记录版本与 sha256。
- [x] 读 `config.m4`：列出 `--with-xlswriter`、`--with-openssl`、`--enable-debug` 等选项和默认值；确认 3.0.0 已移除 `--enable-reader`（reader 无条件启用）和 `--with-libxlsxwriter`。
- [x] 确认内置的 libxlsxwriter、minizip、libxlsxio、expat 源码，及它们和内置 `zip`、`zlib` 的关系（是否有符号冲突、能否用外部 zlib）。
- [x] 确认 `openssl` 的作用（md5 / 加密），决定是否作为可选 feature。
- [x] 确认 compat 范围（上游最低 PHP 版本），和 PHP 8.6 的 API 变化。
- [x] 检查 module entry 名，判断 static fold 是否要补丁。
- [x] 分析结果写入 `tests/ci/history/20261224-1812-ext-xlswriter/analysis.md`。

### 2. 组件实现

- [x] 新增 `packages/components/php/xlswriter/package.toml`：modes、compat、依赖（`zlib`，可选 `openssl`）。
- [x] 新增 `source.toml`：URL、sha256。
- [x] 新增 `xlswriter.star`：configure 参数（`--with-xlswriter`、可选 `--with-openssl`），`prepare` 补丁（pkg-config 链接树内 zlib、PHP 8.6 `php_idate()` 兼容；module entry 名一致无需补丁）。
- [x] 如需新 dep 或 stub，放到 `packages/dep/` 下。

### 3. Bundle

- [x] 把 `xlswriter` 写入 compat 范围内的 `php@` / `php-full-ext@` Bundle 和 `php-zts-embed@8.6`。
- [x] `python3 scripts/check-bundles.py` 通过。

### 4. 验证

- [x] 先确认 `phprt` binary 和 resources 匹配；不匹配就用快照副本。
- [x] compat 范围内各 PHP 版本跑 shared 和 `--static` 最小构建。
- [x] PHP 8.5 / 8.6 跑 `audit`。
- [x] shared：`ldd xlswriter.so` 只依赖树内或系统基础库。
- [x] 烟测：写一个 xlsx（多 sheet、数字、字符串、公式），再用 reader 读回并比对；`php --ri xlswriter` 显示 reader 已启用。
- [x] 验证脚本和日志摘要放到 `tests/ci/history/20261224-1812-ext-xlswriter/`。

### 5. 文档与提交

- [x] 更新 `docs/manual/PHP.md` 外部扩展与 Bundle 列表。
- [x] 如有 8.6 补丁，更新 `docs/design/PHP-8.6-EXTENSIONS.md`。
- [x] 父计划中 `xlswriter` 勾选，更新“下一项”。
- [x] 按路径 `git add` 本计划涉及的文件，提交 `feat: 接入 C3 xlswriter 扩展`。

## 完成判据

shared / static 矩阵全部通过，audit 通过，读写烟测通过，文档与父计划已更新并提交。
