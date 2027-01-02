# 2027-01-02 23:52 pgsql PL/Perl feature

新增默认关闭的 `pgsql` 产品 feature `plperl`：PG 18/19 通过 `--with-perl` 构建
PL/Perl 和 PL/PerlU，使用宿主 Perl，不新增 phprt 依赖。

## 文件

- `packages/product/pgsql/pgsql.star`：`plperl` feature
  - `configure = ["--with-perl"]`
  - `verify`：`pg_config --configure` 含 `--with-perl`、`lib/plperl.so`、
    `share/extension/plperl.control` 存在
- `packages/product/pgsql/share/plperl-test.sh`：PL/Perl / PL/PerlU 烟测脚本
- `docs/plan/PGSQL-PRODUCT.md`、`docs/manual/PGSQL.md`：方案和手册

## 验证

### 1. pgsql@18 + plperl

```bash
phprt install pgsql@18 --feature plperl --reinstall
TREE=.phprt/pgsql-18.7 PORT=55461 RUN=/tmp/opencode/pgsql-plperl-18 \
  bash packages/product/pgsql/share/plperl-test.sh
```

结果：

- 构建成功；`pg_config --configure` 含 `--with-perl`
- 产物：
  - `lib/plperl.so`
  - `share/extension/plperl.control`、`plperl--1.0.sql`
  - `share/extension/plperlu.control`、`plperlu--1.0.sql`
- `ldd lib/plperl.so`：`libperl.so.5.42 => /lib64/libperl.so.5.42`（宿主库，
  未复制到产品树）
- 启动临时实例：
  - `CREATE EXTENSION plperl;` 成功
  - `LANGUAGE plperl` 函数 `perl_add(2, 3)` 返回 `5`
  - `CREATE EXTENSION plperlu;` 成功
  - `LANGUAGE plperlu` 函数 `perl_upper('abc')` 返回 `ABC`
- share 脚本输出 `PLPERL_OK`

### 2. pgsql@19 + plperl

```bash
phprt install pgsql@19 --feature plperl --reinstall
TREE=.phprt/pgsql-19.0 PORT=55462 RUN=/tmp/opencode/pgsql-plperl-19 \
  bash packages/product/pgsql/share/plperl-test.sh
```

结果：构建成功，share 脚本输出 `PLPERL_OK`。

### 3. 默认关闭检查

```bash
phprt install pgsql@18 --feature= --toolchain gcc --reinstall
phprt install pgsql@19 --feature= --toolchain gcc --reinstall
```

结果（18 / 19 一致）：

- `pg_config --configure` 不含 `--with-perl`
- 不生成 `lib/plperl.so`、`share/extension/plperl*`、`plperlu*`
- 对默认树运行 `plperl-test.sh` 退出码 2，提示先启用 `plperl` feature

## 说明

- 宿主 Perl 为 5.42.3，`useshrplib = true`，`ExtUtils::Embed` 可用。
- 运行期 `plperl.so` 依赖宿主 `libperl.so`，开启 `plperl` 后产品树不满足纯
  product-local 自包含；默认关闭时不影响普通构建。
- `plperlu` 是非受信语言，实际部署只应授权给受信角色 / 超级用户。
- 本次验证只做 gcc 工具链；feature 本身与编译器族无关。
