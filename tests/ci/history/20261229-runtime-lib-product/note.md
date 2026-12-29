`--runtime-lib` 和产品一起装（2026-12-29）：product-local 下
`install php@8.5 --runtime-lib libvips@8.19` 把 libvips / glib 五个库 / expat / pcre2 / libffi /
zlib 复制进 `lib/phprt`，dlopen `libvips.so.42` 输出 `8.19.0`；`scheme` 导出
`--runtime-lib libvips@8.19`；重跑 install 判定「方案与本次一致，没有改动」；
`remove --runtime-lib libvips` 按「构建参数有变化」增量处理后 `lib/phprt` 为空、state 无
`runtime_libs`；`add --runtime-lib lmdb@0.9` 后只有 `liblmdb.so`，`show` 打印
`lmdb 0.9.36 .phprt/php-8.5.14/lib/phprt/liblmdb.so`。shared-opt + `--static`：`bin/php`
只 NEEDED libc / libm / libgcc_s，DT_RPATH 追加了闭包六个 opt `lib`，dlopen 输出 `8.19.0`；
`show` 的 path 是 opt 里的 `libvips.so`；remove 后 DT_RPATH 不变（安装期保留产物已有条目），
已在命令里打印说明。

可能问题：product-local 下 `zlib-ng-compat` 是 libvips 闭包带进来的，产品本身（只 cli、无默认
组件）不链 zlib，所以它也进了 `lib/phprt`；产品链 zlib 的情况（默认组件）没跑。
未测：PHP FFI 实际加载（用 C dlopen 代替，产品不带 ffi 组件）、OCI、clang、多个 `--runtime-lib`、
`--lock` / `update` 带 runtime-lib 的实例。
