# provider 的包名被当成 catalog 组件

现象：`phprt install nginx@1.31` 询问检查上游补丁后报
`[catalog] zlib-ng-compat ✗ catalog 里没有这个组件`。plan 里是 `dep:zlib`，
包名 `zlib-ng-compat`，catalog 段是 `zlib-ng`。

原因：`patch_items` 把 `Target::build_key()`（包名）写进 `patch_check::Item.name`，
`patch_check::check` 又直接把它当作上游组件名传给 `phprt_upstream::run`；上游按
catalog 段读版本和 `upstream/<组件>.star`，provider 的包名不是段名。provider 的
线过滤 `selected_lines` 也按组件名匹配，所以只改查表位置不够。

修复：`patch_items` 用 `Target::catalog_key()`（段 `zlib-ng`）写 `Item.name`。主线
补丁检查是 catalog 级操作，提示、`components` / `lines`、报告和写回都用段名；包名
`zlib-ng-compat` 只留在 plan / state / 安装前缀，槽 `zlib` 只留在 bundle、`needs`、
`--dep` 和 state `deps` 的 key。普通依赖的段名和包名相同，行为不变。

验证：`cargo test --bin phprt patch_items`；用 recipes 副本和临时 root 跑
`install nginx@1.31 --refresh --downloads`，检查输出为 `[catalog] zlib-ng ✓`，
不再有「catalog 里没有这个组件」；`catalog update --dry-run zlib-ng` 正常。

没测：真正编译 nginx；openssl 有新补丁时的下载和写回（本轮查到 3.5.9 → 3.5.10，
在临时副本里写回，未编译）。

可能问题：没有。
