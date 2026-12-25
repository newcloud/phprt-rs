2026-12-25 17:00 共享工具复用时不再 Strip（ETXTBSY 修复）

现象：同一项目根下同时 `install greatsql@8.4 ...`（安装阶段长时间运行共享的
`/home/z/testphp/build/tools/patchelf-0.19.3/bin/patchelf`）和 `install nginx@1.29 --platform-bundle fedora43clang --lto`，
nginx 收尾报 `strip .../patchelf 失败：... 文本文件忙`。原因：build::run 末尾对 order 里所有工具（包括复用的）
统一 finish_tool（删标记 + strip），工具前缀没有锁。

修复：工具的 Strip 和写标记移到工具步骤的 Handler 里，在工具锁内、只在本次实际构建时做；prepare 在锁内复核
标记，已建好就复用。

验证：`busy.sh 900` 持续运行共享 patchelf，同时 `cargo run -- install nginx@1.29 --reinstall`：
安装成功，patchelf 显示「已复用」，inode / mtime 前后不变（43900155 / 1798186055）。
单元测试 `reused_tool_is_left_untouched_and_built_tool_is_stripped_once`。
