# libjpeg-turbo 替换 jpeg 槽

2026-12-03：把 `jpeg` 槽的包名和 catalog 段改成上游名 `libjpeg-turbo`，槽仍是 `jpeg`。

解析层（`test.sh`，不编译）：

- `plan php@8.5`、`plan php@7.4 --component gd`、`plan php@8.5 --component imagick`
  都出现 `dep:jpeg ... package libjpeg-turbo`，没有「jpeg 自动使用唯一可用线」；
- `--dep jpeg=3.1` 和 `--dep jpeg=libjpeg-turbo@3.1` 都能解析；
- `--dep libjpeg-turbo=3.1` 报 provider 包错误；
- `--dep jpeg=libjpeg-turbo@3.2` 报 catalog 里没有这条线；
- `plan --json` 的前缀是 `deps/libjpeg-turbo-3.1.4.1`，不是 `deps/jpeg-*`。

构建层：

- `install php@8.5 --reinstall` 新建了 `deps/libjpeg-turbo-3.1.4.1`；
  `readelf -d .../lib/libjpeg.so` 的 SONAME 是 `libjpeg.so.62`；
- `install php@8.5 --component 'gd=feature:[jpeg,webp,freetype]' --reinstall`
  后 `gd_info()` 的 JPEG / PNG / FreeType / WebP Support 都是 1，
  `ldd` 的 `libjpeg.so.62` 来自安装树；
- `install php@7.4 --component 'gd=mode:shared,feature:[jpeg]' --reinstall`
  编出并加载了 gd，`gd_info()` 的 JPEG Support 为 1，`ldd gd.so` 链接安装树的
  `libjpeg.so.62`；
- `install php@8.6 --component 'gd=mode:shared,feature:[jpeg]' --reinstall`
  同样编出并加载 gd，JPEG Support 为 1，`gd.so` 链接 `libjpeg.so.62`；
- 旧 state 的 `deps.jpeg.package: jpeg` 在加载时迁移为 `libjpeg-turbo`。

没测 / 边界：

- 旧 `deps/jpeg-*` 目录和旧下载缓存不会自动删除。
- 构建验证用的是仓库根已有的 PHP 树，会留下 `*-backup-*` 安装树。
