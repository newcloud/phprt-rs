# krb5 1.22（dep share）

krb5 1.22.5，为 libcurl 的 GSSAPI 后端提供 `libgssapi_krb5` 等库；recipe 关闭了
PKINIT、TLS、keyutils、lmdb、libedit 等自动探测，避免把宿主对应库带进闭包。

## 两个上游兼容选项

- `--without-system-verto`：上游 configure 不传时先用 pkg-config 探测宿主 libverto，
  找到就链系统的（本机是 `/lib64/libverto.so.1`）。recipe 固定关掉，改用它自带的
  `util/verto`，shared 产物里 `libverto.so.0` 从自己的 opt 前缀加载。
- `make CFLAGS="$CFLAGS -fcommon"`：上游 `kadmin/dbutil/kdb5_util.c` 和
  `lib/kadm5/srv/server_kdb.c` 都定义了全局 `master_keyblock`，`tests/create/kdb5_mkdums.c`
  等也有同名全局；GCC 10+ 默认 `-fno-common` 时静态链接报 multiple definition。
  `-fcommon` 恢复旧 C 的 tentative definition 合并，shared / static 都加。

## 验证（2027-01-02）

- wrapper / 环境变量两条路径各重编 shared 和 static，4 次全部通过。
- shared：`ldd libkrad.so.0.0` 的 `libverto.so.0` 解析到对应根目录的
  `opt/krb5-1.22.5-<id>/lib/libverto.so.0`，configure 日志为 `Using built-in libverto`；
  static：产物有 `libgssapi_krb5.a`，没有 `.so`。
