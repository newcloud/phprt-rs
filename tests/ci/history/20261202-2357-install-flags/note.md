# install 的 --reinstall / --reset

把 install 的 `--force` 拆成两个按结果命名的参数：

- `--reinstall`：按已安装的方案和版本线重装，旧树备份；相当于原来的 `--force`。
- `--reset`：忽略已安装的组件、版本线和段配置，按当前 bundle 默认 + 命令行参数重新
  求解，再备份重装；解决“bundle 默认线已变、旧 state 还固定旧线”的问题。

命名参考：apt / dnf / pip 用 `reinstall` 表示重装同一套；Helm 用 `--reset-values` 表示
重置为 chart 默认值，Terraform 用 `-reconfigure` 表示忽略已保存配置。CMake 的
`--fresh` 也表达从零配置，但用户反馈不如 reset 直观。

`add` / `remove` / `buildimages` 的 `--force` 不变。

验证：用临时 root 写一份 nginx 1.31 的旧 state（zlib 1.3），只跑到补丁检查提示就结束：

- `--reinstall` 提示 `zlib 1.3`；
- `--reset` 提示 `zlib-ng 2.3`；
- `--reinstall --reset`、`--reset --lock`、`install --force` 都报错。

没测：真正跑完整安装；`--reset` 对 PHP 的 `--sapi` / 加装组件的清理（state 单元测试
覆盖了字段清理）。
