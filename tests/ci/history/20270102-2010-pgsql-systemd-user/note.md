# 2027-01-02 20:10 pgsql systemd --user 启动测试

新增 `packages/product/pgsql/share/systemd-user-test.sh`：用 `systemd-run --user`
以 `Type=notify` 启动临时 user service，验证 systemd 集成和启停。

## 文件

- `packages/product/pgsql/share/systemd-user-test.sh`
- `docs/plan/PGSQL-PRODUCT.md`、`docs/manual/PGSQL.md`：补充 systemd --user 测试说明

## 验证

### 1. pgsql@18 + systemd

```bash
phprt install pgsql@18 --feature systemd --reinstall
TREE=.phprt/pgsql-18.7 PORT=55458 RUN=/tmp/opencode/pgsql-systemd-user-18 \
  bash packages/product/pgsql/share/systemd-user-test.sh
```

结果：

- `systemd-run --user --unit=pgsql-systemd-user-test --collect --property=Type=notify`
  启动成功，输出 `Running as unit: pgsql-systemd-user-test.service`
- `ActiveState=active`、`Type=notify`、`MainPID` 对应 `postgres`
- 通过 Unix socket 用 `psql` 查询版本、建表写入 2 行并计数通过
- `systemctl --user stop` 后 postgres 退出
- 脚本输出 `SYSTEMD_USER_OK`

### 2. pgsql@19 + systemd

```bash
phprt install pgsql@19 --feature systemd --reinstall
TREE=.phprt/pgsql-19.0 PORT=55459 RUN=/tmp/opencode/pgsql-systemd-user-19 \
  UNIT=pgsql-systemd-user-test-19 \
  bash packages/product/pgsql/share/systemd-user-test.sh
```

结果：启动、psql 查询、停止通过，输出 `SYSTEMD_USER_OK`。

### 3. 默认关闭检查

```bash
phprt install pgsql@18 --feature= --toolchain gcc --reinstall
```

对默认树运行 `systemd-user-test.sh` 退出码 2，提示缺少 `--with-systemd`。

## 说明

- 测试需要可用的 `systemd --user` manager（本机 `XDG_RUNTIME_DIR=/run/user/1000`，
  `systemctl --user is-system-running` 为 `running`）。
- 测试在 `/tmp/opencode/pgsql-systemd-user*` 下初始化临时数据目录，服务停止后清理。
- 可用 `TREE` / `PORT` / `RUN` / `UNIT` 覆盖安装树、端口、运行目录和 unit 名。
