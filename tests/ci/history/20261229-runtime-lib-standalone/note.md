`--type=runtime-lib` 单独构建依赖库到 opt（2026-12-29，替换 2026-12-28 的 `lib:` 前缀）：
lmdb 0.9、libtirpc 1.3、`zstd --static`（static 条目）、`openssl@3.5 --static --dep
openssl=variant:shared,feature:[apps]`（openssl shared、zlib-ng-compat static，`bin/openssl`
NEEDED libssl/libcrypto）、`lmdb@0.9 --lto --strip`（新 build_id）检查都通过；lmdb 1.0 按预期报
「DT_RPATH 缺自己的目录（实际：无）」，exit 1（未修）。`plan` 层报错：Platform 无主线、
Platform 主线指向别的包（zlib）、写成槽名（tirpc）、产品、组件、`--dep` 根写版本、闭包外 `--dep`。

未测：`--image` / `--instance`（OCI 转发路径只改了 state 不写），`--toolchain clang`、
`--linker mold`；主线补丁检查只在非交互环境跑过（直接跳过），交互询问没测；
和产品构建同条件下是否命中同一 opt 条目没对比。
