# odbc / pdo_odbc 接入验证（2026-12-26）

- 脚本：`test.sh`；完整日志 `/tmp/opencode/odbc-matrix.log`（未入库）；结果摘要 `results.log`。
- 烟测：`tests/php-ext/odbc.php`、`tests/php-ext/pdo_odbc.php`。
- 结果：19/19 PASS；每个用例安装阶段 0 条 `警告:`；矩阵场景日志没有 PHP
  Warning / Notice / Fatal / Deprecated，也没有烟测 `FAIL` 行。
- unixODBC 2.3.14 单独构建测试（`make`）日志 0 条 `warning:`。

| 用例 | 数量 | 结果 |
| --- | --- | --- |
| 7.4～8.6 × 产品 shared / `--static`，`odbc` + `pdo_odbc` | 16 | PASS |
| 7.4 / 8.4 / 8.6 `odbc=mode:shared` + `pdo_odbc=mode:shared`（`odbc.so` / `pdo_odbc.so`） | 3 | PASS |

每个用例检查：

1. 安装成功；日志里无安装 `警告:`。
2. `bin/php -m` 包含 `odbc`、`PDO_ODBC`；`--ri odbc` 为 `ODBC Support => enabled`（产品级
   用例还检查 `ODBC library => unixODBC`）；`--ri pdo_odbc` 为
   `PDO Driver for ODBC (unixODBC) => enabled`。
3. shared 产品用例的 `bin/php` 把 `libodbc.so.2` 解析到 `{tree}/lib/phprt`（`readlink -f`
   比较）；shared module 用例的 `odbc.so` / `pdo_odbc.so` 同样解析到树内 `libodbc.so.2`，
   且存在 `etc/conf.d/20-odbc.ini` / `20-pdo_odbc.ini`；static 用例的 `bin/php` 不动态
   链接 `libodbc`。
4. 烟测连接两条路径：SQLite3 内存库（`Driver=SQLite3;Database=:memory:` 与别名
   `sqlite3dsn`）、临时 GreatSQL 8.4.4-5（直连 `Driver=MariaDB;...;Database=odbc_smoke;User=root`
   与别名 `greatsql`），覆盖建表、增删改查、预处理参数、`fetch_array` / `fetch_object` /
   `fetch_into` / `fetch_row`、`odbc_result`、字段元数据、事务回滚 / 提交、错误路径；
   PDO 覆盖 `PDO::getAvailableDrivers()`、`exec` / `query`、命名与位置参数、三种取行
   方式、`rowCount`、事务和异常。
5. `phprt audit php@<系列> --json` 中 `component:odbc` / `component:pdo_odbc` 无
   `missing` 或 `stale` 选项（`odbc` 的 7.4～8.4 11 项 ignored，8.5/8.6 3 项 ignored；
   `pdo_odbc` 的 `--with-pdo-odbc` 1 项 configure）。整个 audit 命令因其它组件源码未解压
   仍退出 1，与这两个组件无关。

测试夹具（均不在产品依赖里，仅本次验证使用）：

- SQLite ODBC 驱动：`sqliteodbc` 0.99991，内嵌下载缓存里的 `sqlite-autoconf-3550000`
  （SQLite 3.55.0），构建见 `analysis.md` 第 4 项；`odbcinst.ini` 注册 `[SQLite3]`。
- MySQL 类驱动：MariaDB Connector/ODBC 3.2.11（Connector/C 3.4.12）构建
  `libmaodbc.so`，构建见 `analysis.md` 第 5 项；`odbcinst.ini` 注册 `[MariaDB]`。
- 临时 GreatSQL：`phprt` 的 `.phprt/greatsql-8.4.4-5/bin/mysqld`，临时 datadir
  `/tmp/opencode/odbc-greatsql-data`，端口 33999，`--mysql-native-password=ON`，创建
  `odbc_smoke` 库；脚本退出时 `mysqladmin shutdown`。未触碰 3306 上的现有实例。

未测 / 已知上游行为：

- 未跑上游 `ext/odbc/tests` / `ext/pdo_odbc/tests` 的 MySQL 类 PHPT 子集（本次只跑自写
  烟测与 SQLite3 相关路径）；未跑 ZTS；未跑 `php-full-ext@8.6` 完整静态安装。
- 7.4 / 8.4 的 shared module 中 `--ri odbc` 的 `ODBC library` 显示为空；原因是这两个
  版本的 `PHP_ODBC_TYPE` 来自 PHP 本体构建时的 `main/build-defs.h`，PHP 本体未选 odbc
  时为空。扩展功能、链接与烟测正常，详见 `analysis.md` 第 8 项。
- PHP 本身不附带数据库驱动，产品只安装 unixODBC 驱动管理器；运行时仍需用户自行安装
  并配置具体 ODBC 驱动。
