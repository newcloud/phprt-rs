# 2026-12-08 01:26 webp 补齐静态库产物

`recipes/dep/webp.star` 的 static artifacts 之前只写了 `lib/libwebp.a`，但 CMake 还会
装 `libwebpdemux.a`、`libwebpmux.a`、`libsharpyuv.a`。静态视图只按 artifacts 建软链，
所以 `-lwebpdemux` / `-lwebpmux` 找不到 `.a`，回退到真实 opt 的 `.so`。

## 改了什么

```python
static = {
    "on": ["-DBUILD_SHARED_LIBS=OFF"],
    "artifacts": [
        "lib/libwebp.a",
        "lib/libwebpdemux.a",
        "lib/libwebpmux.a",
        "lib/libsharpyuv.a",
    ],
},
```

artifacts 进 `build.json`，所以 webp 的 `build_id` 变了（`9472fd3a` → `a67bf6b8`），
重建 webp 后 gd / PHP 跟着重链。

## 怎么测的

在 `/tmp/opencode/jpeg-fresh` 里走 `add` 路径：

```bash
# 旧树是 gd=static，add 会拒绝换挂载方式，所以先移除
phprt ... remove php@8.6 gd --force
phprt ... add php@8.6 'gd=feature:[freetype,jpeg,webp],dep:jpeg[-simd]' --force
```

state 里记着静态意向，`add` 直接把 gd 折进 PHP（输出 `已加入 gd（static）并完成编译`）。

## 结果

- 视图 `.phprt/build/build-php@8.6/views/static/deps/webp-a67bf6b8/lib/` 里
  4 个 `.a` 都在（+ `pkgconfig`），没有 `.so`。
- 链接命令里 `-lwebp` / `-lwebpdemux` / `-lwebpmux` 先在视图命中静态库。
- `readelf -d php` 只剩 `libm` / `libgcc_s` / `libc`；`ldd` 里没有 webp / jpeg / png / freetype。
- `php -m` 有 gd，`imagecreatefromwebp()`、`imagecreatefromjpeg()` 为 true，
  `php -i` 显示 `WebP Support => enabled`。

脚本：`test.sh`（假设根已构建，直接断言上面的结果）。

## 附带说明

`opt` 里还留着旧的 `webp-9472fd3a`；`opt` 只增不减，需要空间时手工删。
共享产物仍然只声明 `lib/libwebp.so`；`deploy_libs()` 会复制前缀 `lib/` 下所有 `.so`，
动态构建的运行时不受影响。
