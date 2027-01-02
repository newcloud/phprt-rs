# 2027-01-02 19:05 pgsql libnuma / SELinux / systemd feature

新增三个默认关闭的 `pgsql` 产品 feature：

- `libnuma`：`--with-libnuma`，使用新增 managed dep `libnuma`（numactl 2.0.19）。
- `selinux`：`--with-selinux`，构建 contrib/sepgsql，使用宿主 libselinux-devel。
- `systemd`：`--with-systemd`，postmaster `sd_notify`，使用宿主 systemd-devel。

## 文件

- `packages/product/pgsql/pgsql.star`：三个 feature
- `packages/product/pgsql/package.toml`：18 / 19 允许线 `libnuma = ["2.0"]`
- `bundles/product/pgsql/pgsql@18.toml` / `pgsql@19.toml`：
  `[deps] libnuma = "2.0"`、`[dep_sources] libnuma = "managed"`
- `packages/dep/libnuma/{package.toml,source.toml,libnuma.star}`：numactl 2.0.19
  dep recipe（只安装库 / 头文件 / pkg-config）
- `packages/tools/pkg-config/pkg-config.star`：新增 `libselinux` 具名检查
- `packages/product/pgsql/share/numa-test.sh`
- `packages/product/pgsql/share/selinux-test.sh`
- `packages/product/pgsql/share/systemd-test.sh`
- `docs/plan/PGSQL-PRODUCT.md`、`docs/manual/PGSQL.md`

## 验证

### 1. pgsql@18 + libnuma,selinux,systemd

```bash
phprt install pgsql@18 --feature libnuma,selinux,systemd --reinstall
TREE=.phprt/pgsql-18.7 bash tests/ci/history/20270102-1905-pgsql-system-features/test.sh
```

结果：

- 构建成功；新增 dep `libnuma` 2.0.19 构建并安装
- `pg_config --configure` 含 `--with-libnuma`、`--with-selinux`、`--with-systemd`
- `pg_config.h`：`USE_LIBNUMA 1`、`HAVE_LIBNUMA 1`、`USE_SYSTEMD 1`
- `ldd postgres`：
  - `libnuma.so.1 => .../.phprt/pgsql-18.7/bin/../lib/phprt/libnuma.so.1`
  - `libsystemd.so.0 => /lib64/libsystemd.so.0`（宿主库）
- 产物 `lib/sepgsql.so`、`share/contrib/sepgsql.sql`；
  `ldd lib/sepgsql.so`：`libselinux.so.1 => /lib64/libselinux.so.1`
- `SELECT pg_numa_available();` 返回 `true`，基本连接正常
- `NOTIFY_SOCKET` 测试收到 `READY=1`、`STOPPING=1`
- share 脚本输出 `NUMA_OK`、`SELINUX_OK`、`SYSTEMD_OK`

### 2. pgsql@19 + libnuma,selinux,systemd

```bash
phprt install pgsql@19 --feature libnuma,selinux,systemd --reinstall
TREE=.phprt/pgsql-19.0 bash tests/ci/history/20270102-1905-pgsql-system-features/test.sh
```

结果：构建成功；三个 share 脚本输出 `NUMA_OK`、`SELINUX_OK`、`SYSTEMD_OK`；
`ldd` 中 libnuma 解析到产品树，libsystemd / libselinux 解析宿主库。

### 3. 默认关闭检查

```bash
phprt install pgsql@18 --feature= --toolchain gcc --reinstall
phprt install pgsql@19 --feature= --toolchain gcc --reinstall
```

结果（18 / 19 一致）：

- `pg_config --configure` 不含 `--with-libnuma` / `--with-selinux` / `--with-systemd`
- `pg_config.h` 中 `USE_LIBNUMA` / `HAVE_LIBNUMA` / `USE_SYSTEMD` 未定义
- 不生成 `lib/sepgsql.so` / `share/contrib/sepgsql.sql`
- `postgres` 不链接 libnuma / libsystemd
- 三个 share 脚本对默认树均退出码 2，提示先启用对应 feature

## 说明

- `libnuma` 使用 managed dep，运行时 `libnuma.so.1` 收集到产品树。
- `selinux` / `systemd` 使用宿主开发包；运行时分别依赖宿主 `libselinux.so.1` /
  `libsystemd.so.0`，不复制到产品树。
- `selinux` 只验证 `sepgsql.so` / `sepgsql.sql` 构建安装和链接；实际 sepgsql 使用需要
  SELinux 策略、`shared_preload_libraries='$libdir/sepgsql'` 和加载 `sepgsql.sql`，
  本次未启用策略测试。
- `systemd` 烟测用 python3 建立临时 Unix datagram socket 接收 `NOTIFY_SOCKET` 通知。
- 本次验证只做 gcc 工具链；feature 本身与编译器族无关。
