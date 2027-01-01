# wrapper 调用日志和泄漏审计（2027-01-01）

`test.sh`：复制资源目录，net-snmp recipe 去掉 `--without-nl`，`install --type=runtime-lib net-snmp@5.9 --lib-variant shared --dep openssl=3.5`。

| ccwrap_audit | rc | ccwrap.log 行数 | ccwrap-leak.log 行数 |
| --- | --- | --- | --- |
| 默认（开） | 0 | 3144 | 947 |
| `false` | 0 | 不生成 | 不生成 |

泄漏：946 行 `-I/usr/include/libnl3`（复现原型结论）；1 行 `-I/usr/local/include`，出自 configure 的一个
conftest 编译（net-snmp configure 自己加的探测路径，目录为空）。两者都只记录，构建照常成功。
