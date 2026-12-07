2026-12-07 19:44 全新根复核：不同 feature 下 libjpeg-turbo 生成两个 build_id

测试：新根 `/tmp/opencode/jpeg-fresh`，PHP 8.6 + gd（shared），
`dep:jpeg[simd]` 与 `dep:jpeg[-simd]` 各编一次。下载缓存复用
`/tmp/opencode/dep-neutral-dl`。

背景：上次 simd / 非 simd 的两个条目是在 `/tmp/opencode/dep-neutral` 里生成的，
当时第二次还借用了去掉 simd 默认值的 recipes 副本。这次用新实现的
`dep:jpeg[-simd]` 在全新根里复现，排除历史 opt 条目。

过程：
1. 新根最小安装：`install php@8.6 --sapi cli 'gd=mode:shared,dep:jpeg[simd]'`。
   完整方案列表不会套 `[component_presets]`，`gd.features` 为空；`dep:jpeg` 只打开
   集成，不会把 jpeg 拉进闭包（jpeg 由 `feature jpeg` 的 `needs` 引入），所以这次
   没有生成 jpeg 条目。这是已有语义，不是本次改动引入的。
2. `remove gd` 后重新 `add php@8.6 'gd=mode:shared,dep:jpeg[simd]'`（走 preset，
   jpeg 进闭包），生成 simd 条目。
3. `add php@8.6 'gd=mode:shared,dep:jpeg[-simd]' --force`，生成非 simd 条目。

结果（`/tmp/opencode/jpeg-fresh/.phprt/opt/libjpeg-turbo-3.1.4.1/`）：

| build_id | cmake SIMD 参数 | `libjpeg.so.62.4.0` |
| --- | --- | --- |
| `821dd7afd96e…` | `-DWITH_SIMD=ON -DREQUIRE_SIMD=ON` | 913,808 B |
| `3f9f34a44cb6…` | `-DWITH_SIMD=OFF` | 719,064 B |

- 两个 build_id 和 `/tmp/opencode/dep-neutral` 里的完全相同，说明 build_id 只由
  recipe + feature 决定，和根目录 / 编译次数无关。
- 每个 `build.json` 原始字节的 sha256 等于它所在目录名。
- 第二遍只重编 jpeg 和 gd：日志 `编译完成: 2 个，复用 4 个`；freetype / libpng /
  webp / zlib 都只有一个 build_id。
- state：`deps.jpeg.features = ["-simd"]`，`components.gd.deps = {"jpeg": ["-simd"]}`。
- php `.phprt-deps.json` 指向非 simd 的 `3f9f34a4…`；`lib/phprt/libjpeg.so.62.4.0`
  是 719,064 字节；`gd.so` 的 `ldd` 指向这棵树里的 `libjpeg.so.62`。
- `php -m` 有 gd，`imagecreatefromjpeg` 存在。

没测：
- `install` 完整方案列表不套 preset 产生的空 features（上表第 1 步）是既有行为，
  本次没有改；需要 jpeg 时同时写 `feature:[jpeg]`，或先 `add` 走 preset。
- 同一依赖被多个产品同时引用时两个 build_id 的并行复用（本根只有一个产品）。

日志：`/tmp/opencode/jpeg-fresh.log`（第一步）、`/tmp/opencode/jpeg-fresh2.log`
（remove + 两次 add 的完整输出）。
