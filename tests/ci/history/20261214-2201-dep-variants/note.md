2026-12-14 22:01 bundle `[dep_variants]` 与 libxcrypt static/shared 实际构建

测试 nginx@1.31 的完整安装（plan 不是唯一判据），验证 bundle
`[dep_variants] libxcrypt = "static"` 与 CLI
`--dep 'libxcrypt=variant:static|shared'` 的实际链接结果。

`test.sh` 依次在同一个临时根执行：

1. 默认 `install nginx@1.31`：bundle 把 libxcrypt 定为 static；
   `readelf -d sbin/nginx` 的 NEEDED 没有 libcrypt，openssl / pcre2 / zlib 仍动态。
2. `install ... --dep 'libxcrypt=variant:static' --reinstall`：结果与默认一致。
3. `install ... --dep 'libxcrypt=variant:shared' --reinstall`：NEEDED 出现
   libcrypt.so.2，安装树 lib/ 下有运行时 libcrypt.so.2*，`nginx -v` 可启动。
4. 再 `--dep 'libxcrypt=variant:static' --reinstall`：回到静态链接。

结果：全部通过（临时根自动清理）。
- 默认 bundle：NEEDED 为 libpcre2-8.so.0 / libssl.so.3 / libcrypto.so.3 /
  libz.so.1 / libc.so.6，无 libcrypt。
- `--dep libxcrypt=variant:static`：与默认一致，无 libcrypt。
- `--dep libxcrypt=variant:shared`：实际编译出 shared 变体，NEEDED 含
  libcrypt.so.2，`tree/lib/phprt/` 下复制了 `libcrypt.so.2*`，`nginx -v` 正常。
- 切回 `--dep libxcrypt=variant:static`：重新静态链接，NEEDED 无 libcrypt。

实测发现 libxcrypt 的 `make install` 不会生成 `libxcrypt.so` 别名，shared
artifacts 只保留实际安装的 `lib/libcrypt.so.2.0.0`、`lib/libcrypt.so.2`、
`lib/libcrypt.so`。

没测：
- PHP 7.4 / 8.0 / 8.1 的实际构建（plan 和仓库测试覆盖 static 变体）；
- 其他 nginx 系列的实际构建（1.29 / 1.30 共用默认 bundle，plan 覆盖）。
