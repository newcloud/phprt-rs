# meson dep RPATH 清理（2027-01-02）

按 `CC-WRAPPER-MERGE.md` §9 选择做法 B：meson dep 在 Strip 后、写 `build.json` 前扫描 opt
前缀里的 ELF，调用 `src/elf.rs::clean_missing_rpath()` 原地改写 `DT_RPATH` / `DT_RUNPATH`
字符串表：删除指向不存在目录的绝对路径项，保留 `$ORIGIN` 等相对项、存在的绝对路径和重复项。
非 meson dep 不做，其他路径不变。

验证：

- 单测 `cleans_missing_absolute_rpath_entries` 和 `clean_missing_rpaths_removes_nonexistent_entries_in_tree`
  用宿主 cc 造带 `/nonexistent/phprt/x`、`/usr/lib`、`$ORIGIN/../lib` 的共享库，确认删两项保留两项，第二次无改动。
- 实际重编 `install --type=runtime-lib glib@2.86 --lib-variant shared`：
  日志出现 `清理 RPATH 中不存在的绝对路径: lib/libgio..., lib/libglib..., ...`；
  `readelf -d libgio-2.0.so.0.8600.5` 的 RPATH 无缺失绝对项（`/lib64` 等不存在目录已删，存在的 opt 目录和
  `$ORIGIN/...` 保留），`ldd` 正常。
- 注意：本做法不去重，`install_rpath` 被补丁关闭的风险仍在（§9 做法 A 未做）。
