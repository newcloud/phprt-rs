openssl 3.5.10 `feature:[apps]`（2026-12-29）：shared 条目的 `bin/openssl` 动态链接自己的
libssl.so.3 / libcrypto.so.3（RPATH 指向自己的 lib，ldd 解析到 opt），static 条目的
`bin/openssl` 静态链进 libssl / libcrypto，只 NEEDED libc.so.6；static 条目按设计
只静态链 phprt 编的依赖，glibc 不在范围内（`docs/design/DESIGN.md` 第 55 行）。命令行 `bin/openssl` 的链接方式跟 dep variant 走，不另有开关。
