# 2026-12-07 23:57 静态链接视图移到产品构建根

测试根：`/tmp/opencode/jpeg-fresh`（PHP 8.6.0，gd 之前是 shared）。
下载缓存：`/tmp/opencode/dep-neutral-dl`。

## 做了什么

按「将 Static View 从 opt 移至产品构建 View」方案实现后，用静态构建复核：

```bash
phprt --root /tmp/opencode/jpeg-fresh \
  --recipes /home/z/testphp/phprtv3/recipes \
  --download-dir /tmp/opencode/dep-neutral-dl \
  install php@8.6.0 --static --reinstall
```

`--static` 把 gd 展开成 `mode:static`（fold 进 PHP），依赖仍是 `static+shared`。

## 结果

- 视图生成在
  `.phprt/build/build-php@8.6/views/static/deps/<包名>-<短 build_id>/`，
  共 5 份：freetype、libjpeg-turbo、libpng、webp、zlib-ng-compat。
- 每份视图的 `lib/` 里只有 `.a` 和 `pkgconfig`，没有 `.so`；
  `include`、`lib/pkgconfig`、`share/pkgconfig` 都软链到真实 opt 条目。
- `.phprt/opt` 里只有 5 个真实条目，没有 `*-static`。
- `.phprt/php-8.6.0/.phprt-deps.json` 仍然生成，记录 5 个真实 `build_id`。
- `php -m` 有 gd；`imagecreatefromjpeg()` 返回 true。
- `readelf -d php` 里没有 `libfreetype` / `libjpeg` / `libpng` 的 `NEEDED`，
  说明这些静态库按视图链接进了产品。

## 没测 / 可能的问题

- webp 的 `libwebpdemux` / `libwebpmux` 没有写进 recipe 的 `artifacts`
  （`recipes/dep/webp.star` 只声明 `lib/libwebp.a`），所以视图里没有它们的 `.a`，
  gd 链接时仍走真实前缀的 `.so`。这是原本的产物声明范围，不是这次移动引入的；
  需要完全静态的 webp 时再补 artifacts。
- 动态构建没有专门复核；逻辑上 `prepare_views` 在视图集合为空时直接返回。
- 视图删除只在同一个产品系列内做；切到别的系列不影响其他系列。

脚本：`test.sh`（假设根已构建，直接断言上面的结果）。
