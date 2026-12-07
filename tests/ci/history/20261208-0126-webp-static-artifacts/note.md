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

脚本：`test.sh`（假设根已构建，直接断言上面的结果），`webp.php` 是 GD 的 webp 功能测试。

## PHP 里的 webp 功能测试

`webp.php` 在 `php-8.6.0` 上全部通过：

- 画 64x48 真彩图（带 127 全透明区域 + 红/蓝块），`imagewebp()` 写无损文件。
- `imagecreatefromwebp()` 读回：尺寸、RGB、alpha 逐点校验一致。
- 有损 `imagewebp($im, $f, 80)` 写入，读回红色 255,1,0（误差 ≤24）。
- `imagecreatefromstring()` 能从内存字节读取；`getimagesizefromstring()` 识别为
  `IMAGETYPE_WEBP`（18），尺寸 64x48。
- webp → png → webp 往返；`imagecopyresampled()` 缩到 32x24 再写读 webp。
- `file` 命令确认输出是 `RIFF ... Web/P image`，无损文件标 `lossless`。

一个写法上的坑：PHP 的 `imagewebp()` 只有 3 个参数，没有 `flags`；无损要用
`imagewebp($im, $f, IMG_WEBP_LOSSLESS)`（=101）。传 4 个参数会直接
`ArgumentCountError`；传 100 仍是质量 100 的有损编码。


## 附带说明

`opt` 里还留着旧的 `webp-9472fd3a`；`opt` 只增不减，需要空间时手工删。
共享产物仍然只声明 `lib/libwebp.so`；`deploy_libs()` 会复制前缀 `lib/` 下所有 `.so`，
动态构建的运行时不受影响。
