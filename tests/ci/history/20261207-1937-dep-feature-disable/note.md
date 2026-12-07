2026-12-07 19:37 CLI 关闭 bundle 默认的依赖 feature（dep:依赖[-名字]）

测试：/tmp/opencode/dep-neutral，PHP 8.6，gd = shared，依赖 libjpeg-turbo 3.1.4.1。

目标：给 `dep:依赖[...]` 加负号写法，显式关闭 bundle 默认 Feature（x86_64 上
libjpeg-turbo 默认开 `simd`），并让关闭项能持久化。

改动：
- `parse_dep`：方括号里接受 `-名字`；同一列表里同时开和关同名 feature 报错；
  关闭项不检查 `requires.commands`（不需要 nasm 才能关）。
- `Selection::features()`：同一依赖被多个组件同时开/关时关闭优先。
- `state::effective_selection` / `merged_features`：签名感知合并；CLI 显式项覆盖
  state，显式 `[simd]` 能去掉历史 `-simd`，反之亦然。
- `plan::children` / `plan::with_dep_defaults`：关闭项既挡住 bundle 默认值，也不进
  needs；`with_dep_defaults` 返回前剥掉 `-名字`，render / build 只看到真正的 feature。
- `state::validate`：state 里的 `-名字` 按 feature 名校验，关闭项不要求宿主命令。
- 文档：USER.md（§3.3 规则、§5.5、错误表）、FEATURES.md、SOLVER.md、DEP-STORE.md、
  CONTRACT.md、PHP.md、GLOSSARY.md、AGENTS.md。

结果：
- `plan php@8.6 --component 'gd=dep:jpeg[-simd]'` → `-DWITH_SIMD=OFF`。
- `add ... dep:jpeg[simd]` 后 state `deps.jpeg.features = ["simd"]`，plan → ON。
- 再 `add ... dep:jpeg[-simd]`（`--force`）后 state = `["-simd"]`；不带 CLI 的
  `plan php@8.6` 仍然是 `-DWITH_SIMD=OFF`，jpeg 复用非 simd 条目 `3f9f34a4…`。
- `.phprt/opt/libjpeg-turbo-3.1.4.1/` 下两个条目：`821dd7af…`（ON/REQUIRE_SIMD）、
  `3f9f34a4…`（OFF）；php `.phprt-deps.json` 指向非 simd。
- `php -m` 有 gd，`imagecreatefromjpeg` 存在。

过程里注意到的：
- `add` 对已在方案里的组件默认直接返回（`gd 已在方案里…`），要改写 dep 选项需要
  `remove` 后重加，或 `add --force`。
- 切换 simd 后 `gd.so` 重新链接；`ldd` 指向安装树 `lib/phprt/libjpeg.so.62`，
  部署的是 719064 字节的非 simd 版本。
- 通过 `install --component` 切回 simd 会被方案判定拦下，要求 `--reinstall`
  （旧树备份 + 全新安装）；本次改用 `add --force`，只重编 gd。

没测：
- 只验证了 libjpeg-turbo；其它依赖的 `-feature` 走同一套求解，没有逐个跑。
- 旧 simd 条目仍留在 opt，需要 `phprt opt gc` 回收。

脚本：`tests/ci/history/20261207-1937-dep-feature-disable/test.sh`
日志：`/tmp/opencode/gd-disable2.log`、`gd-enable2.log`、`gd-disable3.log`
