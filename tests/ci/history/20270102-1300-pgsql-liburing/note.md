# 2027-01-02 13:00 pgsql liburing / io_uring feature

新增默认关闭的 `pgsql` 产品 feature `liburing`：PG 18/19 通过 `--with-liburing`
启用 io_uring 异步 I/O，依赖 managed `liburing` 2.15，不默认启用。

## 文件

- `packages/product/pgsql/pgsql.star`：`liburing` feature
  - `needs = ["liburing"]`
  - `configure = ["--with-liburing"]`
  - `requires.platform = cfg(target_os = "linux")`
  - `verify`：`pg_config --configure` 包含 `--with-liburing`
- `packages/product/pgsql/package.toml`：18 / 19 允许线 `liburing = ["2.15"]`
- `bundles/product/pgsql/pgsql@18.toml` / `pgsql@19.toml`：
  `[deps] liburing = "2.15"`、`[dep_sources] liburing = "managed"`
- `packages/product/pgsql/share/io-uring-test.sh`：io_uring 烟测脚本
- `docs/plan/PGSQL-PRODUCT.md`、`docs/manual/PGSQL.md`：方案和手册

## 验证

### 1. pgsql@18 + liburing

```bash
phprt install pgsql@18 --feature liburing --reinstall
TREE=.phprt/pgsql-18.7 PORT=55449 RUN=/tmp/opencode/pgsql-io-uring-18 \
  bash packages/product/pgsql/share/io-uring-test.sh
```

结果：

- 构建成功；`liburing` 2.15 作为 dep 构建并安装
- `pg_config --configure` 含 `--with-liburing`
- `include/server/pg_config.h`：`USE_LIBURING 1`、
  `HAVE_IO_URING_QUEUE_INIT_MEM 1`
- `ldd .phprt/pgsql-18.7/bin/postgres`：
  `liburing.so.2 => .../.phprt/pgsql-18.7/lib/phprt/liburing.so.2`
- 以 `-c io_method=io_uring` 启动成功，`SHOW io_method` = `io_uring`
- 20,000 行写入、扫描、`CHECKPOINT` 后重查、`pg_aios` 查询通过
- share 脚本输出 `IO_URING_OK`

### 2. pgsql@19 + liburing

```bash
phprt install pgsql@19 --feature liburing --reinstall
TREE=.phprt/pgsql-19.0 PORT=55450 RUN=/tmp/opencode/pgsql-io-uring-19 \
  bash packages/product/pgsql/share/io-uring-test.sh
```

结果：构建成功，share 脚本输出 `IO_URING_OK`。

### 3. 默认关闭检查

```bash
phprt install pgsql@18 --feature= --toolchain gcc --reinstall
phprt install pgsql@19 --feature= --toolchain gcc --reinstall
```

结果（18 / 19 一致）：

- `pg_config --configure` 不含 `--with-liburing`
- `postgres` 不链接 `liburing`；`pg_config.h` 中 `USE_LIBURING` 未定义
- 默认树以 `-c io_method=io_uring` 启动失败：
  `FATAL: invalid value for parameter "io_method": "io_uring"`，
  `HINT: Available values: sync, worker.`
- 对默认树运行 `io-uring-test.sh` 退出码 2，提示先启用 `liburing` feature

## 说明

- 默认 `io_method = worker`；`io_uring` 只在 `--with-liburing` 且未启用
  `EXEC_BACKEND` 时加入枚举（`src/include/storage/aio/aio.h` 的
  `IOMETHOD_IO_URING_ENABLED`、`src/backend/storage/aio/aio.c` 的
  `io_method_options`）。
- 运行期需要 Linux 5.1+ 内核且允许 io_uring；本次验证的宿主内核 7.0.10 支持，
  容器 / seccomp 禁用时启动会报错。
- 本次验证只做 gcc 工具链；feature 本身与编译器族无关。
