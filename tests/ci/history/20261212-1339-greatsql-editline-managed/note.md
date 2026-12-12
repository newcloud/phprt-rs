2026-12-12 13:39 GreatSQL editline 切到 managed

分两步验证：先 `--dep 'editline=source:system'`，再 `--dep 'editline=source:managed'`。
两次都是完整构建（`--reinstall`），装完跑 `test.sh` 校对版本、scheme 往返、
libedit / ncurses 的解析，并把导出的命令再执行一次确认方案一致。

system：
- CMake 探测到宿主 libedit：`FOUND_EDITLINE_READLINE=/usr/include`、
  `EDITLINE_LIBRARY=/usr/lib64/libedit.so`。
- `bin/mysql` 链接系统的 `libedit.so.0`，`mysql --version` 正常，客户端能启动。

managed：
- 新增 `recipes/upstream/libedit.star`、`recipes/dep/libedit.star`，catalog 加
  `[libedit] 3.1`（版本 `3.1-20240808`，和源码包内置的 libedit 快照一致）。
- recipe 用 autoconf，shared / static 两个变体；`needs = ["ncurses"]`。
  ncurses 的头文件在 `include/ncurses` 下，configure 里额外传
  `CPPFLAGS=-I{dep:ncurses}/include/ncurses`，否则 `AC_CHECK_HEADER(ncurses.h)`
  找不到。
- 包名是 libedit，消费槽是 editline；recipe 加 `PROVIDES` 声明能填 editline 槽，
  bundle `[deps]` 写 `editline = "libedit@3.1"`。
- GreatSQL 的 `need("editline")` 支持 managed，configure 用
  `-DWITH_EDITLINE=system` + `-DFOUND_EDITLINE_READLINE={dep:editline}/include` +
  `-DEDITLINE_LIBRARY={dep:editline}/lib/libedit.so`。
- `tests/dep_source.rs` 加三来源断言；`docs/manual/GREATSQL.md` 同步来源表、
  示例和 CMake 限制。

结果：
- `mysqld --version`、`mysql --version` = GreatSQL Server 8.4.4-5。
- `ldd bin/mysql`：`libedit.so.0` 和 `libncurses.so.6` 都来自安装树
  `lib/phprt/`；`mysql --no-defaults -e 'select 1'` 能启动并到达服务
  （Access denied 是预期的凭据问题）。
- `scheme greatsql@8.4` 输出
  `phprt install greatsql@8.4 --dep editline=source:managed --dep lz4=source:managed --dep rapidjson=source:managed`；
  再执行一次返回“方案与本次一致”。
- `cargo test --workspace`、`clippy -D warnings`、`fmt --check` 全绿。

没测：
- 交互式历史和补全：本机没有可用的登录凭据，只验证到客户端启动和动态库解析。
- tirpc 的 managed（最后一段）。
- 默认来源没有切换，仍是 bundled。
