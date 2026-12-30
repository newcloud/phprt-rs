# mysqli / pdo_mysql 补 zlib 依赖验证

2026-12-25 修复 `mysqli` / `pdo_mysql` 的 mysqlnd 压缩协议依赖声明。

## 改动范围

- `packages/product/php-7.4`～`php-8.6` 的 `ext/mysqli.star`：
  `needs = ["zlib"]`。
- 同系列 `ext/pdo_mysql.star`：`needs = ["zlib", component("pdo")]`；
  更新 `--with-zlib-dir` 的 `ignored` 理由为 mysqlnd 固定使用 `zlib` 依赖槽。
- 各 `package.toml` 增加 `[components.mysqli.deps]` /
  `[components.pdo_mysql.deps]`，允许 `zlib = ["1.3"]`。
- 原因：`--with-mysqli=mysqlnd` / `--with-pdo-mysql=mysqlnd` 默认启用 mysqlnd
  压缩协议，上游 configure 独立探测并链接 zlib，不跟随 PHP 的 `--with-zlib`；
  PHP 产品没有把 `zlib` 写入自身 `needs` 时，声明闭包与实际 `DT_NEEDED`
  (`libz.so.1`) 不一致，运行时审计打印非致命警告。

## 计划验证

7.4～8.6 共 16 个计划（每系列 `mysqli` / `pdo_mysql` 各一），日志只保留在本地、
不随仓库提交，命令为：

```bash
phprt --resources /home/z/testphp/phprtv3 plan php@<系列> \
  --disable-default-component all --component <mysqli|pdo_mysql>
```

16/16 通过，构建顺序均为 `dep:zlib` 早于对应组件与 PHP 产品。

## 实际构建与运行验证

脚本与日志：

- `test.sh`：3 个定向安装用例；运行日志 `/tmp/opencode/mysqli-zlib-test.log`。
- 8.2 合并 shared 复测树额外运行烟测，日志见分析记录；树路径
  `/tmp/opencode/mysqli-zlib-smoke/.phprt/php-8.2.37`。

结果：

1. `php@8.2` shared 合并用例
   `--disable-default-component all --component xz --component fastchart
   --component mysqlnd_ed25519 --component mysqlnd_parsec`：
   安装成功，无声明闭包警告；`ldd bin/php` 的 `libz.so.1` 解析到
   `.phprt/php-8.2.37/bin/../lib/phprt/libz.so.1`；`smoke-mysqlnd.php`、
   `smoke-xz.php`、`smoke-fastchart.php default` 全部通过；`--ri` 显示
   `mysqlnd_ed25519` 1.0.1、`mysqlnd_parsec` 1.0.2。
2. `php@8.6` shared 最小用例，仅 `pdo_mysql`：
   安装成功，无警告；`ldd bin/php` 的 `libz.so.1` 解析到树内
   `lib/phprt/libz.so.1`；`php -v` 正常。
3. `php@7.4` `--static` 最小用例，仅 `pdo_mysql`：
   安装成功，无警告；`ldd bin/php` 不链接 `libz.so.1`；`php -v` 正常；
   产物 `php -n --ri pdo_mysql` 显示 `PDO Driver for MySQL => enabled`、
   `Client API version => mysqlnd 7.4.33`，状态记录依赖 `zlib` 为 static
   变体。

## 边界

- 本次为依赖声明修复，未重跑完整 C2 24 用例矩阵；已完成 16 个系列的只读
  `plan` 检查与 3 个代表性实际安装（shared 合并 8.2、shared 最小 8.6、
  static 最小 7.4）。
- 未重跑 `audit`、上游 PHPT、真实 MariaDB 认证、ZTS 与
  `php-full-ext@8.6` 完整静态安装；`mysqlnd_ed25519` 的 `--ri` 仍显示
  上游源码内版本号 1.0.1，包状态版本 1.0.2。
