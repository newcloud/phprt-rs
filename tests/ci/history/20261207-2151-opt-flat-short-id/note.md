2026-12-07 21:51 opt 条目改成扁平 `<包名>-<8 位 build_id>`，目录名去掉版本

测试根：`/tmp/opencode/jpeg-fresh`（PHP 8.6，gd 可重加），下载缓存
`/tmp/opencode/dep-neutral-dl`。

改动：
- `layout::opt_prefix()`：`opt/<包名>-<sha256(build.json) 前 8 位>`，不再有
  `opt/<包名>-<版本>/<build_id>/` 两级目录。
- 版本不写目录名；它已经在 `build.json` 里并参与 `build_id`，所以不同版本仍然
  是不同的条目。
- `static` 保持原样：`opt/<条目名>-static`，只在 `--static` + `static+shared` 时生成。
- `opt gc` 改成平铺扫描，按 `package + short(build_id)` 匹配关系文件。
- 8 位短名如果撞上已有目录里另一份完整 `build.json`，构建报错，不覆盖。

迁移按方案 B：直接删 `opt` 重编。实际还删了
`build/deps/src/freetype` 和 `build/build-php@8.6/gd`：旧的 `freetype2.pc`
和 `gd` Makefile 里写死了旧布局的绝对路径，只删 opt 会让 gd 编译时继续引用
`opt/freetype-2.13.3/8d476b.../include`，`ft2build.h` 找不到。

结果：
- 5 个条目：`freetype-8d476b93`、`libjpeg-turbo-3f9f34a4`、`libpng-005f91e8`、
  `webp-9472fd3a`、`zlib-ng-compat-cdd34a4a`。
- 每个目录名都等于 `package + sha256(build.json)[:8]`；版本在 `build.json` 里。
- `freetype2.pc` 的 `prefix` 已指向 `opt/freetype-8d476b93`。
- `gd` 可加载，`imagecreatefromjpeg` 存在；`gd.so` 的 `ldd` 指向树内
  `lib/phprt/*`。
- `plan php@8.6` 显示 `opt/zlib-ng-compat-<build_id>`，没有版本段。
- `opt gc`：手工放 3 个孤儿后输出 `删除 3 个条目，保留 5 个`，真实条目都在。
- 当前根 `default_static` 未设置，所以这次没有真实生成 `-static` 视图；
  `static_view_path()` 和 `write_static_view()` 的行为由单元测试覆盖
  （`static_view_is_a_sibling_of_the_flat_entry`、`static_view_hides_shared_objects`）。

没测：
- 同一个包多个版本并存时的短名碰撞；碰撞保护只有单元测试
  （`short_id_collision_is_rejected_only_for_a_complete_other_record`）。
- 真实 `--static` 构建下的 `-static` 视图；逻辑没改，只改了目录名推导。

日志：`/tmp/opencode/short-flat.log`（第一次失败）、`short-flat3.log`（成功）、
`opt-flat-gc.log`（gc）。
脚本：`tests/ci/history/20261207-2151-opt-flat-short-id/test.sh`
