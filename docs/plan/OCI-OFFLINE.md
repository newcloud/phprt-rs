# 离线构建：离线包与镜像的导出导入

状态：方案，未实现。

落地后同步：[../manual/OCI.md](../manual/OCI.md)（新命令、目录、输出）、
[../manual/USER.md](../manual/USER.md)（`export-repo` 参数）、`docs/README.md` 索引；
本页移到 `history/completed/`。

## 1. 目标

离线环境下用 phprt 构建产品。使用场景很多（宿主直接构建、内置 OCI、podman / docker、
有 DVD / 只有 Minimal ISO、构建机和目标机是否同一台），不按某一种场景设计流程。
phprt 只提供几个**互相独立、各自完整**的功能，特定场景由用户组合完成（第 7 节举例）：

| 功能 | 命令（暂定） | 单独用的意义 |
| --- | --- | --- |
| A. 生成离线包 | `phprt export-repo <产品@系列> [install 的参数] (--from <仓库> \| --baseline <基线>) -o <文件>` | phprt 知道这套产品配置要哪些系统包（编译器、工具），替用户挑出包和依赖，打成标准仓库 |
| B. 实例导出成镜像 | `phprt buildimages export <实例> -o <file.tar>` | 把装好包的构建环境带走 |
| C. 导入镜像 | `phprt buildimages import <file.tar> --name <别名>` | 离线时内置运行时拿到镜像的唯一方式（现在只能从 registry 拉） |
| D. 本地仓库配置进实例 | `phprt buildimages add-repo <实例> <仓库目录或压缩包>` | 实例里自动装包时用这个源；仓库可以是 A 的产物、挂载的 DVD、用户自己同步的仓库 |

全部是 CLI，不加 `phprt.toml` 配置项。

给专业用户的是独立的功能；给普通技术人员的是第 7 节能照着走的组合。

## 2. 职责边界

- **离线包是标准发行版仓库**，和使用环境无关：宿主、podman、docker、phprt 内置 OCI
  都能用。phprt 只在内置 OCI 实例里自动配置（功能 D）；宿主和其他容器里怎么用由用户
  决定，这和现在缺 gcc 时「OCI 实例自动 `dnf install`、宿主只打印命令」的区别一致。
- **每个功能不依赖其他功能**：D 不要求仓库来自 A，A 不要求之后用 OCI，C 不要求镜像来自 B。
- **离线包是否适用由用户判断**。`add-repo` 按实例的系统和版本决定配置方式，并假设离线包
  就是这个系统的；不比对 manifest，不校验包内容和仓库元数据。离线包能不能满足之后的
  `install`，也不归 phprt 管：用户知道这个离线包是为哪个产品配置生成的。
- **给用户的 agent 用**：技术人员越来越多让 agent 出方案。phprt 交付的不只是命令，还有 agent
  短时间内证明不了的事实（哪些镜像实测通过、为什么失败、某套产品配置要哪些系统包、DVD 里有
  什么）。agent 可能拿这些结论拼出一个完全不用 phprt 的方案，这也算 phprt 起了作用。所以：
  - 产物和文档区分验证状态：「实测」「待实测」「未核实」写清楚，原因附依据（源码文件和行号、
    官方清单地址）；
  - 只读的查询单独可用（如 3.4 的包清单），不强制和下载、配置绑在一起；
  - 结论可复现：测试脚本和记录放 `tests/ci/history/`，agent 能在自己的环境里重跑确认；
  - 文档写事实和约束，不规定流程；第 7 节只是举例。
- **不按场景加特例**：遇到某个场景走不通时，先看能不能由现有功能组合完成，组合不了再考虑
  加一个新的独立功能，而不是给某个功能加场景分支。
- **phprt 只保证自己的步骤成功**：解包、写仓库文件、改原有源这几步失败时报错；包装不装得上
  由之后的 dnf / apt 报告。
- **离线包只是压缩包**，不提供删除 / 列表命令。

## 3. 功能 A：生成离线包

```text
phprt export-repo <产品@系列> [--component …] [--dep …] [--toolchain …] [--lto] [--sapi …] \
  --image <镜像> (--from <仓库目录> | --baseline <发行版-点版本 | 清单文件>) -o <file.tar.gz>
```

包从哪里来有两种，二选一：

| 包源 | 适用 | 说明 |
| --- | --- | --- |
| `--from <仓库目录>` | 用户手上有仓库：挂载的 DVD、本地同步的仓库、局域网仓库 | 只从这个仓库挑包，不联网。DVD 本身就是 GA 版本，不需要基线计算。先做这一种 |
| `--baseline <基线>` | 用户没有完整仓库（如只有 Minimal ISO） | 联网按 GA 版本下载，见 3.1、3.2。后做 |

实测（2026-12）：官方 DVD 带完整编译工具链。AlmaLinux 9.4 DVD manifest 有 gcc / gcc-c++
11.4.1、clang / llvm 17.0.6（另有 16）、lld、cmake 3.26.5、binutils、make、m4、pkgconf、perl、
autoconf、bison，没有 patchelf、nasm。Debian 13.8 DVD 1–3 有 gcc、g++、make、perl、m4、pkgconf、
binutils、autoconf、cmake、clang-19、llvm-19、lld-19、nasm，没有 patchelf（phprt 自己从源码
构建）。Rocky、openEuler、Ubuntu 的 ISO 未查。

`--from` 不是多余的：DVD 有几千个包，普通技术人员不知道 `php@8.5 --toolchain clang --lto`
要装哪些；phprt 按解析结果挑出来，就是 A 的价值。

### 3.1 `--baseline` 的目标场景

目标机器用官方 ISO 安装、没有外网、从不升级。离线包里的每个包都必须能装在这台机器上，
而且不能把系统已有的包升级掉。

ISO 只用来提供**基线信息**：这个点版本发布（GA）时各个包的版本。不下载 ISO 文件
（DVD ISO 约 10 GB，实际只用几百 MB 的包）。

- 离线包里的包都是 GA 版本时，多带的包无害：目标机器已装同版本时 dnf / apt 跳过。
  所以 phprt 不需要知道用户装 ISO 时选了哪个安装组；依赖闭包按最小根系统算，把 glibc 这类
  基础包也放进去。
- 要避免的是比 GA 新的包（如 `glibc-2.34-100.el9_4.2`）：安装时会升级系统基础包。

### 3.2 `--baseline` 的基线

`--baseline <发行版-点版本>` 由用户声明，phprt 拿官方 GA 清单、确定包源；也可以直接给本地
清单文件。phprt 不判断基线和目标机器是否一致。

| 发行版 | GA 版本清单 | 包源 | 说明 |
| --- | --- | --- | --- |
| Debian | 点版本发布日期 | `snapshot.debian.org` 发布当天的快照 | 快照就是当天仓库完整状态，apt 直接解析 |
| AlmaLinux | DVD ISO 的 `.manifest`（如 `vault.almalinux.org/9.4/isos/x86_64/AlmaLinux-9.4-x86_64-dvd.iso.manifest`，列出 `/…/Packages/glibc-2.34-100.el9.x86_64.rpm` 等完整包名和版本） | vault 的点版本目录（`vault.almalinux.org/9.4/`；阿里云、南大有 `almalinux-vault/`） | vault 点版本目录里还有该周期内的更新，dnf 默认选最新，必须把解析限定在 manifest 列出的版本 |

实测（2026-12）：

- AlmaLinux 9.4 的 `minimal.iso.manifest` 54 KB，含 `glibc-2.34-100.el9.x86_64.rpm`、
  `openssl-libs-3.0.7-27.el9` 等；`vault.almalinux.org/9.4/BaseOS/x86_64/os/repodata/` 有
  comps.xml；阿里云、南大的 `almalinux-vault/9.4/` 返回 200。
- Debian `cdimage.debian.org/debian-cd/current/amd64/list-dvd/` 只有当前点版本（13.8）的
  `*.list.gz`，内容是 `.deb` 文件名；旧版本在 `cdimage/archive/`，未实测。
- `snapshot.debian.org/archive/debian/<时间>/` 返回 302，最终能否取到未验证。
- 容器镜像 `almalinux:9` 的 `$releasever` 是 `9`（`rpm -E %rhel`），包源永远取 9.x 最新；
  所以镜像只提供 dnf / apt，版本由基线决定。镜像用最新 tag 是否可行，待实测。

先支持 Debian 和 AlmaLinux，其他发行版（Rocky、openEuler、Ubuntu）之后再加。Ubuntu 官方
不保留旧点版本的仓库，列为已知限制。

### 3.3 步骤

1. **参数与 `install` 相同**，复用同一套解析和求解，保证需求和之后 `install` 一致。
2. **包清单由 phprt 算**，不需要先跑一遍构建：解析结果里的编译器族（`toolchain.toml` 的
   命令，如 clang / llvm / lld）、构建期工具（cmake、perl、make、m4、pkg-config…）、
   安装期工具（`install-tools.toml`），按 `packages/images.toml` 的 `[package_maps.<pm>]`
   映射成包名。phprt 从源码构建的依赖（swoole、gd 的库等）不进清单。
3. **包源**：`--from` 时只启用这个仓库（禁用实例原有源）；`--baseline` 时换成基线的包源，EL 把解析限定在 GA 版本（versionlock 锁住 manifest 版本，或先过滤
   仓库元数据，二者待实测）。
4. **下载**：`--from` 的仓库只读挂进实例。在 `--image` 镜像新建的实例里，用镜像的 dnf / apt 下载清单和按最小根系统算的完整
   依赖闭包，再生成仓库元数据（rpm：`createrepo_c`；deb：`dpkg-scanpackages` 生成
   `Packages.gz`）。生成工具在实例里装，不进离线包。
5. **解析失败报错**：`--from` 的仓库或 GA 版本满足不了需求时（如 GA 的 clang 低于产品要求）报错，写明哪个包、
   要什么版本、基线里是什么版本，提示换更新的点版本。不跳过、不退回最新包。
6. **输出**：

   ```text
   <名字>/
     Packages/ 或 pool/     # .rpm / .deb
     repodata/ 或 Packages.gz
     manifest.toml          # 基线（发行版-点版本）、目标架构 / 包管理器、包清单（含版本）、
                            # 生成用的镜像引用和 digest、完整命令行、生成日期
   ```

   打成 `tar.gz`。manifest 只给人看，`add-repo` 不读它做判断，只打印基线那一行。

待定：

- 依赖选了 `source:system`（如 `--dep icu=source:system`）时需要 `libicu-dev` 这类开发包。
  现在 `[package_maps]` 只有「命令 → 包名」，没有「system 依赖 → 开发包」。先报错不支持，
  还是新增映射。
- dnf 的 `--installroot`、apt 的空 `dir::state` + `--download-only` 能否按最小根系统拿到完整
  闭包，尚未实测。
- 不在 DVD 上的包（CRB、EPEL）：ISO 机器本来就没有，从同一点版本的 vault 取；取不到报错。
  vault 是否保留全部 GA 版本，尚未核实。
- 生成后是否做仓库自洽检查（dnf `repoclosure` 等），尚未实测。

### 3.4 只输出包清单

```text
phprt export-repo <产品@系列> [install 的参数] --list [--json]
```

- 只做 3.3 的第 1、2 步：解析产品配置，按 `[package_maps]` 映射出系统包名，输出清单后退出。
  不建实例、不下载、不生成仓库，也不需要 `--image` / `--from` / `--baseline`。
- 清单按包管理器分组（apt / dnf），每项写清来源：哪个命令需要它（如 `clang++ → clang`）、
  属于编译器族 / 构建期工具 / 安装期工具。映射不到包名的命令列出来并说明，不静默丢掉。
- 用途：用户或用户的 agent 拿到清单，自己决定怎么装（`dnf install`、写进 Dockerfile、从 DVD
  装）；这是 phprt 独有的知识，单独可用。
- `--json` 给 agent 解析；字段在实现时定，写进手册。

## 4. 功能 B：实例导出成镜像

```text
phprt buildimages export <实例> -o <file.tar>
```

- 把实例 rootfs 打成 OCI archive（`podman load` 可读）。
- 不打进去：运行时挂进实例的 `/phprt` 和项目目录（挂载点，先确认不在 rootfs 里）。
- 保留：phprt 写进实例的家族设置（apt 沙箱、chown 包装、删掉的组）、功能 D 配置的仓库。
  从导出镜像建新实例时家族设置会再写一次，结果相同。
- 镜像配置写 label `phprt.from=<原镜像 digest>`、`phprt.instance=<实例名>`，导入后能看出
  派生自哪里。
- 新镜像 digest 和原镜像不同，进方案指纹后第一次构建会按签名重编，这是预期行为。
- **使用约束（写进手册，phprt 不检查）**：产物链接构建环境的 glibc（OCI.md §10.1）。导出的
  实例要给不升级的目标机器用时，实例的原镜像不能比目标机器新，否则产物在目标机上跑不起来。

待定：

- 单层（整个 rootfs，实现简单、体积大；AlmaLinux 9 实例约 1.2G）还是「原镜像层 + 一层增量」
  （体积小，要自己算差异和 whiteout）。
- 是否清掉 `/var/cache/dnf`、apt 缓存。
- 是否同时支持 docker-archive。

## 5. 功能 C：导入镜像

```text
phprt buildimages import <file.tar> --name <别名>
```

- 读 OCI archive 和 `podman save` / `docker save` 的输出（docker-archive），解出层和配置，
  放进镜像缓存（`~/.local/share/phprt/buildimages/images/<digest>/`），和 `buildimages add`
  拉取的镜像同样存储，之后 `--image <别名>` 使用。
- 识别镜像家族的方式和 `add` 一样（读 rootfs 的 os-release）。
- 不联网。

## 6. 功能 D：本地仓库配置进实例

```text
phprt buildimages add-repo <实例> <仓库目录 | 压缩包> [--image <镜像>]
```

仓库不限来源：功能 A 的产物、挂载的 DVD（如 `/mnt/dvd`，含 `BaseOS/`、`AppStream/` 多个
仓库时逐个配置）、用户自己同步的仓库。

- 实例不存在时，带 `--image` 就先建实例（同 `install --image --instance-name` 的建法），
  再配置；不带 `--image` 报错。实例已存在时忽略 `--image`。
- 读实例的 `/etc/os-release` 和包管理器，按系统和版本选配置方式：
  1. 压缩包解到实例 rootfs 的 `/opt/phprt-repo/<名字>/`（复制进 rootfs，功能 B 导出时会
     一起带走）；目录（如 DVD）不复制，记进实例的挂载列表，运行时只读挂载到同一路径。
  2. dnf 写 `/etc/yum.repos.d/phprt-<名字>.repo`，`baseurl=file:///opt/phprt-repo/<名字>`；
     apt 写 `/etc/apt/sources.list.d/phprt-<名字>.sources`，`URIs: file:/opt/phprt-repo/<名字>`。
  3. 禁用实例原有的源：离线时原有源不可达，dnf / apt 可能直接报错退出，离线包也就用不上
     （dnf5 默认 `skip_if_unavailable` 的行为待实测）。dnf 把原 `.repo` 设 `enabled=0`，apt
     把原 `.sources` / `sources.list` 改名备份。只改实例 rootfs。
- 有 manifest（A 的产物）时打印基线一行，只显示，不比对；没有 manifest 不报错。
- 之后实例里自动装包（`src/buildenv.rs` 缺命令装包）就从这个仓库取，流程不用改。

待定：

- 目录挂载要记在实例里（每次启动重新挂），这是实例的新状态；挂载源路径在宿主上不存在时
  报错还是跳过。
- 禁用原有源是否默认，是否给参数保留。
- 和 `[package_mirror]` 的关系：配置了离线包的实例原有源已禁用，换源步骤找不到可替换的源只会
  打印警告；是否需要显式跳过。
- 离线包里的 GPG 校验：dnf 仓库文件写 `gpgcheck=1` 时用实例已有的发行版公钥即可（包来自
  官方源）；apt 的 `file:` 源没有签名的 Release 时要 `[trusted=yes]`。按发行版定死，尚未实测。

## 7. 组合用法（举例，不是限定流程）

**离线机就是目标机，直接在宿主构建，有 DVD**

```text
# 联网机器：源码
phprt install php@8.5 ... --downloads                         # 只下载源码到 downloads/
# 离线机器：挂 DVD，按 phprt 的缺命令提示从 DVD 装包（或先用 A 挑出离线包）
phprt install php@8.5 ... --offline
```

**离线机用内置 OCI，有 DVD**

```text
phprt buildimages import almalinux-9.4.tar --name alma94      # C：镜像来自联网机 podman save
phprt buildimages add-repo phpalma94 /mnt/dvd --image alma94  # D：DVD 作为实例的仓库
phprt install php@8.5 ... --instance phpalma94 --offline
```

**离线机没有 DVD，在联网机准备好**

```text
# 联网机器
phprt export-repo php@8.5 ... --image alma94 --baseline almalinux-9.4 -o alma94_repo.tar.gz   # A
phprt install php@8.5 ... --downloads
# 离线机器：宿主用离线包，或者 C + D 用 OCI
```

**构建环境直接搬走**

```text
# 联网机器：跑通一次后导出实例（原镜像不能比目标机器新）
phprt buildimages export phpalma94 -o phpalma94.tar          # B
# 离线机器
phprt buildimages import phpalma94.tar --name phpalma94      # C
phprt install php@8.5 ... --image phpalma94 --instance-name phpalma94 --offline
```

实现顺序：A（`--list`）→ C → A（`--from`）→ D → 本节写进手册 → B → A（`--baseline`）。
`--list` 不建实例、不下载，最简单，也最先能给 agent 用。`--baseline` 依赖的
EL GA 版本锁定、vault 完整性、Debian snapshot 都未实测，放最后。

## 8. 和现有功能的关系

- 源码离线已有：`install --downloads`（只下载）和 `--offline`（只用缓存），`downloads/`
  整目录可拷走。和本方案是两条线，互不依赖。
- 内置运行时将来做成 cargo feature、打包分「内置 / 不内置」两个版本时，B / C / D 属于内置
  版本的能力；A 生成的离线包两个版本都能用（不内置版本生成时需要镜像的方式另定）。
- `packages/images.toml` 的 `[support_oci.*]` 不参与：phprt 不读它。

## 9. 验收

- A `--list`：`php@8.5 --toolchain clang --lto` 在 apt / dnf 下输出的包名与 `[package_maps]`
  一致；`--json` 可被解析；映射不到的命令有说明。

- A：`--baseline debian-13.5`、`--baseline almalinux-9.4` 各生成一个 `php@8.5 --toolchain clang`
  的离线包；离线包里没有比 GA 新的包；manifest 包清单与 `[package_maps]` 映射一致。
- A `--from`：挂载 AlmaLinux 9.4 DVD 生成 `php@8.5 --toolchain clang` 的离线包，包都来自 DVD。
- A 的目标场景：用对应点版本的原版镜像（`debian:13.5`、`almalinux:9.4-20240506`）建实例、
  禁用原有源，只用离线包装包，确认没有包被升级。
- C：`podman save` 的 debian13 导入后能建实例并 `install nginx@1.31`。
- B → C：导出一个装好 clang 的实例，导入后新实例 `install` 不再装包。
- D：DVD 目录和 A 的压缩包各配置一次；断网（或禁用原有源后）的实例里 `add-repo` 后 `install php@8.5 --toolchain clang` 自动装包
  全部来自离线包。
- 测试脚本和记录放 `tests/ci/history/<时间戳>-oci-offline/`。
