# dep 审核后续修复（2027-01-02）

- krb5 recipe 加 `--without-system-verto`：`configure: Using built-in libverto`；
  wrapper 和环境变量路径重编 shared 成功，`ldd libkrad.so.0.0` 的 `libverto.so.0` 解析到
  自己 opt 前缀（`.../opt/krb5-1.22.5-.../lib/libverto.so.0`），不再指向 `/lib64/libverto.so.1`。
- wrapper 泄漏审计过滤：编译器默认搜索目录由 `gcc -print-search-dirs` / `-E -Wp,-v`
  探测（占位符 `PHPRT_WRAP_AUDIT_IGNORE`），Go `go-build<数字>` 临时目录忽略。
  - 新编 libenchant 2.8 shared（libtool 带出 `-L/lib` / `-L/usr/lib` / gcc 目录）：
    `ccwrap-leak.log` 无条目。
  - 新编 libcoraza 1.9 shared（Go cgo `/tmp/go-build…`）：`ccwrap-leak.log` 无条目。
  - 单测确认 `/usr/local/include`、`/usr/lib/foo` 等非默认/非基础路径仍记录。
- `tests/ci/dep-audit.py`：
  - 新增 `--deps-variant shared|static`、`--dep-lines 槽=线,...`，参数写 `meta.json`，同目录换参数报错；
  - 系统库依赖只写备注，不算失败；meson 闭包传递的 build_id 差异标为预期；
  - 实测 `--only lmdb --deps-variant static --paths wrapper,env`：2 组 ok；
    `--only libcurl --dep-lines openssl=3.5 --paths wrapper`：3 条线 ok（`meta.json` 记录 openssl=3.5）。

## krb5 static 修复（同日追加）

- 原因：上游多处定义同名全局变量（`master_keyblock`、`master_princ` 等，包括 tests），
  GCC 10+ 默认 `-fno-common`，静态链接报 multiple definition。
- 处理：recipe 的 make 命令传 `CFLAGS="$CFLAGS -fcommon"`（shared/static 都传）；
  不改上游源码。
- 验证：wrapper / 环境变量两条路径分别重编 krb5 shared 和 static，4 次全部 rc=0；
  shared 的 `libverto.so.0` 解析到自己的 opt 前缀（`Using built-in libverto`），
  static 产出 `libgssapi_krb5.a` 且无 `.so`。
