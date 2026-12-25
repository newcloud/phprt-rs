2026-12-25 组件与依赖命名作用域修正：自然身份 / 无手写 id 的回归验收。

本目录验证 `383bb47`（恢复 lz4/zstd/brotli/protobuf 依赖名、删除 Package 手写
`id`、按作用域生成内部键与组件源码段、Product 可选逻辑 `product` 与 `(name, series)`
唯一、拆分 Bundle/Resolver/Bindings/State/Lock/Scheme）在最终自然身份版本上的行为，
以及之后接入的新扩展（snappy / maxminddb / simdjson / uuid / decimal / xlswriter /
uv）没有回退。

运行方式（构建产物已缓存时可只跑 FAST）：
- `test.sh`：全部（矩阵很慢）
- `FAST=1 test.sh`：静态检查 + 5.1 + 旧 state 迁移（不编译）
- `MATRIX=1 test.sh`：5.2 lz4 安装矩阵 + audit

结果：全部通过（PART 1 + PART 2 汇总 PASS=58 / FAIL=0）。运行日志是一次性的，
跑完已清理，只保留本脚本 `test.sh` 和本记录；需要复查时重跑 `test.sh` 即可
（构建产物缓存时可只跑 `FAST=1`）。

静态检查：
- `grep -rn '^id *=' packages --include=package.toml` 无结果。
- 无 `liblz4/libzstd/libbrotli/libprotobuf` 作为槽名或目录名；只剩库文件名
  （`lib/liblz4.so`、`lib/libzstd.a`、`libbrotlienc.so.1` 等）、configure 参数
  （`--with-liblz4` 等）和注释里的库名。`packages/dep/lz4|zstd|brotli|protobuf`
  已是恢复后的目录。
- 新扩展 package.toml 均为 `product = "php"`，无 `id`、无 `catalog`；
  `snappy` 作为同名组件 + 同名依赖 `dep:snappy` 正常工作（这正是本次修复的目的）。

5.1 Plan / State / Bundle：
- php@8.5 / 8.6，shared 与 `--static`：`--disable-default-component all --component lz4`
  均产出 `component:lz4` + `dep:lz4`，无 `dep:lib*`。
- php@8.5 一次选 zstd/brotli/protobuf/lz4：四个组件与同名依赖并存，bundle 默认线按
  恢复后的名字解析（zstd 0.19 / brotli 0.21 / protobuf 5.36 / lz4 0.8）。
- php@8.5 默认 bundle 经 libcurl 拉到 `dep:zstd`，按新名解析（不再是 `dep:libzstd`）。
- GreatSQL managed（`--dep lz4/zstd/protobuf=source:managed`）：`dep:lz4|zstd|protobuf`
  + `opt/lz4-|zstd-|protobuf-` 路径，无 lib* 槽。
- 同名 `--component lz4=version:0.8 --dep lz4=1.10`：state 里
  `component_bindings.lz4=0.8` 与 `bindings.lz4=1.10` 并存；`scheme` 同时导出
  `lz4=version:0.8` 与 `--dep lz4=1.10`；把 scheme 改写为 `install ... --downloads
  --offline` 在全新根回放，两条 lz4 都不丢。
- 用复制出来的 resources 测：`php-small`（`name="php-small"`、`product="php"`、
  `series="8.6"`，去掉重复的 source.toml 复用 php-8.6 的 8.6 线）与 `php@8.6` 并存，
  `php-small@8.6` 解析到逻辑产品 `product:php@8.6`；再放一个同名同系列的 `php@8.6`
  会报重复错误。仓库里的 packages 未改动。

5.2 lz4 安装矩阵（`--disable-default-component all --component lz4`）：
PHP 7.4 / 8.0 / 8.1 / 8.2 / 8.3 / 8.4 / 8.5 / 8.6，shared 与 `--static` 全部通过。
每个版本：
- block / raw / frame 往返烟测通过（`LZ4_VERSION_TEXT == 1.10.0`）；
- shared `lz4.so` 的 `ldd` 解析到树内 `lib/phprt/liblz4.so.1`，并写 `20-lz4.ini`；
- static `bin/php` 不动态链接 `liblz4`（也不链 libcurl/libz/libssl/libcrypto），不写
  `20-lz4.ini`；
- state：`components=[lz4]`、`deps.lz4={package:lz4,line:1.10}`；
- `scheme` 与 `scheme --lock` 都保留组件线与 `--dep lz4=1.10`（static 下组件渲染为
  `lz4=mode:static,version:0.8.2`）；
- 幂等复跑输出「方案与本次一致」。

audit：
- `audit php@8.5` / `php@8.6` 的 `component:lz4` 选项全部处置：`--enable-lz4`、
  `--with-lz4-includedir` 为 configure，`--enable-apcu`、`--enable-coverage` 为 ignored
  且有理由，无 stale。完整 audit 仍会因为本任务无关的其它组件（如 redis 的
  `--enable-redis-analyzer` 等未处置项、部分扩展源码未解压）返回非零，不属于本任务范围。

旧 state 迁移（提示词补充项）：
- 手写 v13 state（旧 `bindings` 里同时有组件 lz4 与依赖 openssl，`package_name=php-8.6`）
  可被 `show` 读入；`scheme` 证明内存迁移后 component lz4=0.8 与 dep openssl=3.5 分开。
- `add zstd` 触发落盘：版本升到 17，`package_name` 归一为 `php`，
  `component_bindings.lz4=0.8`、`bindings.openssl=3.5`，`bindings` 里不再有 lz4。

其它：
- `cargo build` 通过；`cargo test`（bin phprt 518 + compiler_policy 15 + lto_policy 9）
  全部通过；`scripts/check-bundles.py` 通过。

未做 / 边界：
- 未改仓库里的 `packages`（php-small 与重复包都在 `/tmp/opencode` 的复制目录里测）。
- 未跑完整 8.5/8.6 default 全组件安装的 audit 全绿（无关组件本就没处置）。
- `packages/components/php/uv`、`packages/dep/libuv` 是另一个会话的未跟踪 WIP，未改动。
