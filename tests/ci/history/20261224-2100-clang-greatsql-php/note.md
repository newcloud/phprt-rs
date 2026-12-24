# Clang 构建 PHP full-ext 与 GreatSQL（2026-12-24，Fedora 43，Clang 21.1.8）

两项都通过（`--no-lto --no-lto-build-environment`，`--parallel 8`）：PHP 8.5.14 CLI ZTS
104 个模块；GreatSQL 8.4.4-5 `mysqld` 由 clang 编译，初始化数据目录、启动、执行
`select version()` 正常。state 记录 `compiler=clang`、`binutils=llvm`、Strip `llvm`。

过程中修复两处：

- CMake 依赖（brotli）链接失败 `Error running link command: no such file or directory`：
  `-DCMAKE_AR=llvm-ar` 这类裸命令名 CMake 不按 PATH 查找。改为不向 CMake 传
  `CMAKE_AR` / `CMAKE_RANLIB` / `CMAKE_NM`，由 CMake 按编译器 ID 自选 `llvm-ar` 等。
- GreatSQL `buf0rea.cc`：`ut::allocator` 默认构造函数为 `explicit`，libstdc++ 15 的
  `_Hashtable_alloc` 以 `_M_alloc{}` 拷贝列表初始化，Clang 报 “chosen constructor is
  explicit in copy-initialization”。recipe `prepare` 在 `$CC` 含 clang 时去掉该 explicit。

不限并发（默认 CPU 数 - 1 = 23）时 GreatSQL Clang 构建会 OOM。
