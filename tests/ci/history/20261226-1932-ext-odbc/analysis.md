# odbc / pdo_odbc 接入问题记录

1. **unixODBC 依赖只有 2.3 线**：官网 `unixodbc.org` 上 2.3.15 及以后版本不存在（2.3.12 /
   2.3.13 / 2.3.14 返回 200，2.3.15+ 返回 404），选 2.3.14（sha256 `4e2814de…`）。上游
   `DriverManager/odbc.pc.in` / `odbcinst/odbcinst.pc.in` 的 `Libs.private` 写
   `@LIBLTDL@`，configure 替换成构建目录里的 `$(top_build_prefix)libltdl/libltdlc.la`，
   直接给 `pkg-config --static` 用会报错；`libltdl` 是 convenience 库，对象已并入
   `libodbc.a` / `libodbcinst.a`，recipe 安装后把 `Libs.private` 改成 `-lpthread`。
   依赖只保留 `libodbc` / `libodbcinst`、头文件和 pc；不装 `libodbccr`、命令行工具和示例 ini。
2. **`pdo_odbc` 7.4～8.3 不支持 pkg-config 路径**：这 5 个系列的
   `ext/pdo_odbc/config.m4`（md5 `edfbcb…`）里 `unixODBC` flavour 把
   `pdo_odbc_def_libdir` / `pdo_odbc_def_incdir` 固定成 `/usr/local/lib` 和
   `/usr/local/include`，只有 `--with-pdo-odbc=unixODBC,DIR` 的第二段才指向安装前缀；
   按 `--with-pdo-odbc=unixODBC` 构建会报
   `configure: error: Cannot find header file(s) for pdo_odbc`（第一轮矩阵 7.4～8.3
   全部失败）。8.4 起 `config.m4`（md5 `b25528…`）才增加 pkg-config 分支。
   处理：7.4～8.3 recipe 传 `--with-pdo-odbc=unixODBC,{dep:unixodbc}`，8.4～8.6 仍传
   `--with-pdo-odbc=unixODBC`。
3. **`odbc` shared 独立构建被 phpize 强制打开所有 flavour**：
   - 现象：`--component odbc=mode:shared` 时 configure 报
     `checking for IBM DB2 support... yes, shared` /
     `configure: error: ODBC header file '/home/db2inst1/sqllib/include/sqlcli1.h' not found!`。
   - 原因：`ext/odbc/config.m4` 的 flavour 选项都是三参数 `PHP_ARG_WITH([name],…)`，
     没给第 4 参数默认值和第 5 参数 extension-or-not。`build/php.m4:678-696` 的
     `PHP_ARG_WITH` 第 5 参数默认 `yes`，走 `PHP_ARG_ANALYZE_EX`；phpize 生成的
     configure 定义 `PHP_ALWAYS_SHARED` 后会把值强制改成 `yes, shared`（生成出的
     `configure` 里是 `test "$PHP_IBM_DB2" = "no" && PHP_IBM_DB2=yes`），所以传
     `--without-ibm-db2` 也会被改回 yes，第一个分支就占用了 `ODBC_TYPE`。
   - 处理：`odbc` 的 `prepare` 用 `perl -0pi` 给非 unixODBC flavour 的 `PHP_ARG_WITH`
     调用补上 `[no], [no]`（标记 `phprt: odbc unixodbc only`，重复执行无变化；已用
     7.4 / 8.5 的 `config.m4` 连续跑两次验证幂等），并在 `configure` 固定传对应
     `--without-*`。static fold 走产品 configure，第 5 参数默认行为不同，原本就不受影响。
4. **测试夹具 `sqliteodbc` 0.99991（sha256 `4d94adb8…`）在 GCC 15 上编不过**：驱动源码 `sqlite3odbc.h` 用
   旧式 `void (*rowfree)()`，GCC 15 默认 gnu23 把 `()` 当 `(void)`，赋值
   `s->rowfree = sqlite3_free` / `freerows` 报 incompatible-pointer-types 错误。
   夹具构建用 `CFLAGS="-O2 -std=gnu17 -Wno-error=incompatible-pointer-types
   -Wno-error=int-conversion -Wno-error=implicit-function-declaration"`，内嵌
   `sqlite-autoconf-3550000` 的 SQLite 3.55.0。产物
   `/tmp/opencode/sqliteodbc-src/.libs/libsqlite3odbc.so` 只作烟测夹具，不进产品依赖。
5. **测试夹具 MariaDB Connector/ODBC 3.2.11（`73a05109…`）依赖 Connector/C 3.4.12（`212f15c9…`）**：
   - Connector/C 3.4.5 的 `mariadb_stmt.h` 没有 `STMT_ATTR_CB_RESULT_EX`，3.2.11 的
     `driver/cppmini/class/ResultSetBin.cpp` 用到它，编译失败；改用 3.4.12。
   - Connector/C 3.4.5 / 3.4.12 的 `include/ma_global.h:687` 在 GCC 15 默认 gnu23 下
     `typedef char bool;` 报 `bool cannot be defined via typedef`，夹具用
     `-DCMAKE_C_FLAGS=-std=gnu11`；Connector/C 3.4.x 的 `CMakeLists.txt:418-425` 默认
     追加 `-Werror`，夹具另设 `-DCMAKE_COMPILE_WARNING_AS_ERROR=OFF`。
   - 构建命令：Connector/C 装到 `/tmp/opencode/mariadb-c-inst`；Connector/ODBC 用
     `-DUSE_SYSTEM_INSTALLED_LIB=ON`（目录里没有 `libmariadb` 子模块时上游自动打开）、
     `-DODBC_INCLUDE_DIR=<unixodbc opt include>`、`-DODBC_LIB_DIR=<unixodbc opt lib>`，
     target `maodbc` 得到 `/tmp/opencode/mariadb-odbc-b/driver/libmaodbc.so`。
6. **GreatSQL 测试实例**：`--initialize-insecure` 的 root 使用
   `caching_sha2_password`；MariaDB Connector/C 首次连接报
   `Plugin 'mysql_native_password' is not loaded`（服务端没加载该认证插件）。临时实例
   按用户现有实例的配置加 `--mysql-native-password=ON` 启动后正常；不触碰 3306 上原有
   实例。测试库 `odbc_smoke` 由测试脚本创建，端口 33999，结束时 `mysqladmin shutdown`。
7. **烟测脚本自身修正（不是扩展问题）**：
   - `odbc_fetch_into()` 返回列数（2），不是 `true`；按返回 `2` 和数组内容判断。
   - `pdo_odbc` 新建表前用 `DROP TABLE IF EXISTS`；否则首次运行 `DROP TABLE` 抛
     `no such table` 异常。
   - PHP 7.4 的 `odbc_connect()` 参数声明是 `"sss"`，传 `null` 会变成空字符串；7.4 的
     `odbc_sqlconnect` 在 uid 非 NULL 且 DSN 里没有小写 `uid` / 大写 `UID` 时会追加
     `;UID=;PWD=`，覆盖 DSN 里的 `User=root`，MariaDB 驱动退回 OS 用户 `z` 而报
     `Access denied for user 'z'@'localhost'`。烟测统一用显式
     `ODBC_SMOKE_USER`（默认 `root`）/ `ODBC_SMOKE_PASS`（默认空），并在直连 DSN 里
     不写 `User`/`Password`；别名在 7.4 用裸 DSN 名（`greatsql` / `sqlite3dsn`），
     不用 `DSN=` 前缀。
   - 第一轮矩阵的 ldd 检查直接比较字符串 `$tree/lib/phprt/libodbc.so.2`，而 ldd 输出是
     `$tree/bin/../lib/phprt/libodbc.so.2`（或扩展的 `../../../phprt/libodbc.so.2`）
     带 `..` 的路径，导致 7.4 shared 误报 `php-not-tree-libodbc`；改成 `readlink -f`
     标准化后比较。
8. **shared 模块下 `--ri odbc` 的 `ODBC library` 在 7.4 / 8.4 为空（上游行为）**：
   - 7.4～8.4 的 `ext/odbc` 没有在 `config.m4` 里 `AC_DEFINE(PHP_ODBC_TYPE)`；`PHP_ODBC_TYPE`
     来自 PHP 源码树生成的 `main/build-defs.h`（`#define PHP_ODBC_TYPE "@ODBC_TYPE@"`）。
     `odbc=mode:shared` 时 PHP 本体构建没有选 odbc，安装树里的 `build-defs.h` 是
     `#define PHP_ODBC_TYPE ""`，扩展独立构建（phpize）只给自己的 config.h 写
     `HAVE_UNIXODBC`，因此 `--ri odbc` 显示 `ODBC library =>`（空值），但功能、链接和
     烟测都走 unixODBC（`ldd` 解析到树内 `libodbc.so.2`，SQLite/GreatSQL 烟测通过）。
   - 产品级构建（odbc 为 static fold）时 `main/build-defs.h` 由产品 configure 填入
     `"unixODBC"`；8.5/8.6 的 `ext/odbc/config.m4` 已改为直接
     `AC_DEFINE_UNQUOTED([PHP_ODBC_TYPE], ["$ODBC_TYPE"], ...)`，shared 模块也显示
     `unixODBC`。矩阵脚本按此区分：所有用例检查 `ODBC Support => enabled`，产品级
     用例额外检查 `ODBC library => unixODBC`。
9. **8.2 / 8.3 直连 DSN 带空密码不带用户名会丢凭据（上游 PHP 行为）**：
   - 8.2/8.3 的 `ext/odbc/php_odbc.c`（8.2.37 第 2094-2145 行）用 `strstr(db, "=")` 判断
     direct 连接串，只有 `uid` 和 `pwd` 都非空才追加 `;UID=...;PWD=...`；空密码时
     `is_pwd_set` 为 false，整个 `UID/PWD` 都不追加。若 DSN 本身没写 `User=`/`UID=`，
     MariaDB 驱动退回 OS 用户 `z` 而报 `Access denied for user 'z'@'localhost'`。
     测试脚本的 `MARIA_DIRECT` 补 `;User=root` 后通过；别名走 `SQLConnect` 并提供
     uid，不受影响。
   - 其它系列在同样的空密码、DSN 不带用户名条件下实测没有触发该失败（本次未逐版对比
     该分支的源码差异）。这不是 recipe 链接或驱动缺失：同版 SQLite 与 `greatsql`
     别名均通过。
10. **运行环境探测**：宿主只有 unixODBC 2.3.14 运行时（`/usr/lib64/libodbc.so.2`、
   `libodbcinst.so.2`、`isql`、`odbcinst`），没有 `/usr/include/sql.h`、没有 `libodbc.a`，
   也没有可用的 SQLite3 ODBC 驱动；机器上有 GreatSQL 8.4.4-5（`phprt` 树与运行实例），
   所以数据库端用临时 GreatSQL + SQLite 内存库（SQLite 用夹具驱动，不需要服务端）。
