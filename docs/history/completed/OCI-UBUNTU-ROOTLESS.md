# OCI 构建实例支持 Ubuntu（rootless 下 postinst chown 失败）

状态：已完成（2026-12-25，做法 B）。现行行为见 `docs/manual/OCI.md` §9.4；本文仅作实施记录。

落地后同步：[../manual/OCI.md](../../manual/OCI.md) §9 镜像家族、`packages/images.toml`
的 `[families.*]`、`tests/ci/history/` 下补一条 Ubuntu 24.04 的 nginx 验证记录；本页
移到 `history/completed/`。

## 1. 现象

Ubuntu 24.04（`docker.m.daocloud.io/library/ubuntu:24.04`）构建实例里执行
`install nginx@1.31 --toolchain clang`，自动装包 `apt-get install -y clang llvm` 失败：

```text
Setting up fontconfig-config (2.15.0-1.1ubuntu2) ...
chown: changing ownership of '/usr/local/share/fonts': Invalid argument
dpkg: error processing package fontconfig-config (--configure):
 installed fontconfig-config package post-installation script subprocess returned error exit status 1
...
E: Sub-process /usr/bin/dpkg returned an error code (1)
```

`clang` 依赖 `libc-devtools`，后者拉入 `libgd3` → `libfontconfig1` →
`fontconfig-config`。与包源镜像无关（官方源同样失败）。

## 2. 原因

- phprt 的构建实例是 rootless 容器：用户命名空间只把容器内 uid/gid 0 映射到宿主
  当前用户，其他 uid/gid 没有映射（与 [OCI.md](../../manual/OCI.md) §9.1 的
  `apt_sandbox = "root"` 同一个根源）。
- `fontconfig-config` 的 postinst 执行 `chown root:staff /usr/local/share/fonts`。
  `staff` 是 gid 50，在命名空间里没有映射，`chown` 返回 `EINVAL`；postinst 用
  `set -e`，失败即退出 1，dpkg 把包标记为未配置，后续依赖它的包全部失败。
- Debian 13 的同名包也会打印 `chown` 警告，但其 postinst 不把这一步当错误，所以装包
  成功；这个差异来自发行版脚本，不能靠换镜像源解决。

## 3. 可选做法

| 做法 | 内容 | 取舍 |
| --- | --- | --- |
| A. 映射更多 uid/gid | 创建实例时使用 `/etc/subuid` / `/etc/subgid` 的子 ID 范围（`--userns=keep-id` 之外的完整映射），让 `staff` 等组存在 | 最接近真实系统，所有 postinst 都能成功；但要求宿主配置了 subuid/subgid，改动实例创建方式，影响已存在实例和 rootfs 文件属主，范围最大 |
| B. 家族设置跳过 chown 失败 | Ubuntu 家族在实例 rootfs 写一个 dpkg 钩子 / `chown` 包装，把“没有映射的 id”导致的 `EINVAL` 当成成功 | 改动小、只作用于 Debian 系家族；但会掩盖真实的属主错误，构建期产物的属主本来也只在容器内有意义 |
| C. 装包后修复未配置的包 | 装包失败时检测“只因 chown EINVAL 未配置”的包，用 `DPKG_FORCE` / 修改 postinst 后 `dpkg --configure -a` 重试 | 只处理已知失败形态；规则依赖具体包脚本，脆弱 |
| D. 不装触发链的包 | 装包时加 `--no-install-recommends`，或把 `clang` 映射成不拉 `libc-devtools` 的包组合 | 只对 clang 有效；`libc-devtools` 是 `Depends` 还是 `Recommends` 要按发行版核实，不能当通用方案 |

倾向 **A 优先评估，B 作为没有 subuid 时的降级**：

1. 先查 podman rootless 在 `/etc/subuid` 配置存在时的默认映射（podman 默认就用
   subuid 范围，phprt 当前实例是否显式只映射了 0 要核实）；若能用完整映射，Ubuntu
   和 Debian 的 apt 沙箱问题可能一起消失，`apt_sandbox = "root"` 也可重新评估。
2. 宿主没有 subuid/subgid 时，按家族声明启用 B，并在 `plan` / 装包输出里明确提示
   “已忽略无映射 id 的 chown 失败”。

## 4. 验收

- Ubuntu 24.04 镜像全新实例：`install nginx@1.31 --toolchain clang --no-lto
  --no-lto-build-environment` 自动装包成功并完成构建；`nginx -V` 显示 clang。
- 同时验证 GCC 路径（不选编译器）不回退；Debian 13 / Fedora 43 行为不变。
- 包源镜像开启和关闭两种情况都通过（脚本：
  `tests/ci/history/20261224-2300-package-mirror-oci/test.sh` 的 ubuntu2404 用例）。
- 文档写清 Ubuntu 家族的设置和 reason，和 `apt_sandbox` 一样“有设置就写原因”。
