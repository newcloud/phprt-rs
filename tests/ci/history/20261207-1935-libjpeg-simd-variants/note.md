2026-12-07 19:35 libjpeg-turbo 的 simd / 非 simd 两个构建

测试：/tmp/opencode/dep-neutral，PHP 8.6，gd 用 shared 动态方式编译。
目标：libjpeg-turbo 一次带 simd、一次不带，观察是否生成两个 opt 条目。

结果：
- 生成两个条目：
  - `821dd7afd96e…`：`-DWITH_SIMD=ON -DREQUIRE_SIMD=ON`
  - `3f9f34a44cb6…`：`-DWITH_SIMD=OFF`
- 当前 php 的 `.phprt-deps.json` 指向非 simd 的 `3f9f34a44cb6…`。
- 两个条目产物不同：simd 的 `libjpeg.so.62.4.0` 913840 字节，非 simd 719064 字节。
- `php -m` 有 gd，`imagecreatefromjpeg` 存在。

过程里发现一个问题：先 `add gd=mode:shared,dep:jpeg[simd]`、再 `remove gd` +
`add gd=mode:shared`，第二次会**复用** simd 条目，不会生成非 simd 构建。原因是
`recipes/bundles/defaults.toml` 在 x86_64 上全局默认启用 simd：

```toml
[target.'cfg(target_arch = "x86_64")'.dep_features]
libjpeg-turbo = ["simd"]
```

依赖 feature 只增不减，bundle 默认值也不受 state.features 控制，所以去掉 `simd`
的唯一办法是改 bundle 默认。这次把 recipes 复制到 `/tmp/opencode/recipes-nosimd`，
只删掉这段默认，再用它执行 remove + add。

没测：
- 两个条目同时被不同产品引用（只有一个 php 项目）。
- `opt gc` 对旧 simd 条目的回收。
- gd 在运行期实际解码 JPEG 的像素结果（只确认函数存在）。

日志：`/tmp/opencode/gd-simd.log`、`/tmp/opencode/gd-nosimd.log`（复用）、
`/tmp/opencode/gd-nosimd2.log`（生成第二个条目）。

后续：同一天的 `20261207-1937-dep-feature-disable/` 实现了 `dep:依赖[-名字]`，
现在可以直接用 CLI 关掉 bundle 默认的 simd，不需要改 recipes 副本。
