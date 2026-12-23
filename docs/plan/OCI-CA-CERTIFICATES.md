# OCI 构建实例自动准备 CA 证书方案

状态：方案，未实现。

本方案保持当前 PHP 产品把系统 CA 复制到安装树 `etc/ssl/cert.pem` 的方式不变，只改
OCI 构建环境下的准备顺序：执行 `copy_ca_bundle` 时，如果构建实例里没有候选系统 CA
文件，先在实例内安装发行版 `ca-certificates` 包，再执行原有的复制逻辑。宿主构建行为
保持不变，不改成运行时读取系统 CA。

## 1. 背景

PHP profile 的 `post_install` 仍然声明：

```python
copy_ca_bundle("etc/ssl/cert.pem", [
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/cert.pem",
])
```

当前 `src/actions.rs` 的实现是：

- 目标文件已存在：跳过；
- 找到第一个存在的候选文件：复制到 `{tree}/etc/ssl/cert.pem`；
- 所有候选都不存在：打印警告 `注意: 没找到系统 CA，HTTPS 校验会失败`，不失败。

2026-12-23 的 Debian 13 OCI 实测暴露了问题：

- 镜像 `docker.m.daocloud.io/library/debian:13`（digest
  `sha256:bfc36aecdece0387418759dba474aa856c026ca8087da3606b41b90ab0509c99`）
  默认没有安装 `ca-certificates`；
- 第一次 `install` 只出现上面的警告，安装树缺少 `etc/ssl/cert.pem`；
- 生成的最小镜像里也没有系统 CA，只有清空 CA 的负向测试结论，HTTPS 实际不可用；
- 当时的临时处理是手工执行：
  ```bash
  phprt __container-exec --instance phprt-debian13-php-net --workdir / -- \
    /bin/sh -c 'apt-get update && apt-get install -y ca-certificates'
  ```
  再执行 `install --reinstall --offline` 重跑 `post_install` 才得到
  `222073` 字节 / `148` 张证书的 `cert.pem`。

本方案要消除这个“首次安装成功但证书缺失、需要手工补装再重装”的流程。

## 2. 目标与非目标

目标：

- 保持当前复制证书到安装树的方式：镜像仍自带 `{tree}/etc/ssl/cert.pem`，继续使用
  `SSL_CERT_FILE`、`00-ssl.ini` 和 `entry.sh` 的现有约定；
- OCI 构建实例缺少系统 CA 时，在实例内部安装发行版 `ca-certificates` 包，再复制；
- 不复制宿主证书到实例或镜像，证书仍与构建环境同源；
- 一次正常 `install` 即可完成，不需要用户手工 `__container-exec` + `--reinstall`；
- 实例已有 CA 时不执行包管理器，不引入额外网络请求；
- 离线且实例缺少 CA 时给出明确错误，不生成 HTTPS 必然失败的镜像。

非目标：

- 不改成 static-php-cli 那种运行时读取系统 `/etc/ssl` / `/etc/pki` 的方式；
- 不删除 `copy_ca_bundle` 动作，不删除 `etc/ssl/cert.pem`，不改
  `SSL_CERT_FILE` / `00-ssl.ini` / `entry.sh`；
- 不把系统 CA 目录加入最小镜像 base 层；
- 不在宿主构建上自动执行包管理器，不改变宿主缺少 CA 时的现有警告行为；
- 不改变 `copy_ca_bundle` 的 recipe 语法和候选路径；
- 不处理运行镜像的非 root / read-only / 挂载证书等后续能力。

## 3. 设计

### 3.1 触发位置

改 `src/actions.rs` 的 `Action::CopyCaBundle` 执行逻辑，保持动作仍是固定原语，不改
recipe 和 `post_install` 顺序。

流程：

```text
Action::CopyCaBundle(to, candidates)
  1. 目标路径 {tree}/{to} 已存在 → 跳过（保持现状）
  2. candidates 中第一个 is_file() → fs::copy（保持现状）
  3. 候选都不存在：
     a. 不在容器里（宿主构建）→ 打印现有“没找到系统 CA”警告，继续（保持现状）
     b. 在容器里且 --offline → 报错，不静默生成无 CA 的树
     c. 在容器里且可联网 → 安装 ca-certificates 包
        └─ 安装成功后重新检查 candidates
           ├─ 找到 → 复制到 {tree}/{to}
           └─ 仍找不到 → 报错（列出候选路径和已执行的安装命令）
```

判断是否处于 OCI 构建实例使用现有 `crate::buildenv::in_container()`
（`PHPRT_IN_CONTAINER=1`）。宿主进程不会进入该分支。

### 3.2 安装包命令

在 `packages/images.toml` 的 `[package_maps.apt]` / `[package_maps.dnf]` 中登记
包名映射（两个发行版目前都叫 `ca-certificates`），由 `host_commands::Env` 根据
实例自己的 `/etc/os-release` / 包管理器生成安装命令；不要在 `actions.rs` 里写死包
管理器。

需要新增/复用的能力：

- `host_commands::Env` 暴露一个按包名键取安装命令的方法，或
  `buildenv::install_system_packages` 接收包名键；
- 复用 `buildenv::transform_install` 的变换规则：
  - 去掉 `sudo`
  - `apt-get` 前补 `apt-get update &&`
  - `install` 补 `-y`
- 实际命令形态：
  - Debian / Ubuntu 实例：
    ```text
    apt-get update && apt-get install -y ca-certificates
    ```
  - Fedora / RHEL 实例：
    ```text
    dnf install -y ca-certificates
    ```
- 执行前打印一行，例如：
  ```text
  容器里安装 CA 证书：apt-get update && apt-get install -y ca-certificates
  ```
- 安装命令失败时 `bail!`，错误包含包名、完整命令和退出状态；不要继续生成无证书树。

### 3.3 把 `offline` 传到动作执行层

当前 `actions::Options` 只有 `root` / `backup`，`build::Options` 没有 `offline`。
需要：

- `build::Options` 增加 `offline: bool`；
- `main.rs` 构造 `build::Options` 的几处（install / update / add / remove）从对应
  `download.offline` 填入；
- `actions::Options` 增加 `offline: bool`；
- `build.rs` 调用 `actions::run` 时传进去；
- 更新相关单元测试里的 `Options` 构造。

`--downloads` 只下载源码、不执行 `build::run`，因此不会触发动作；`plan` 也不执行
动作，不会安装包。

### 3.4 错误与边界

- **宿主构建缺失 CA**：保持现有警告，不自动 `apt-get` / `dnf`，因为宿主可能没有
  root / sudo，且当前约定只提示。
- **OCI 构建非离线**：自动安装 `ca-certificates`；如果实例已有候选文件，不执行
  包管理器。
- **OCI 构建 `--offline`**：
  - 候选文件已存在（例如实例之前装过包）→ 直接复制；
  - 候选文件不存在 → 报错，提示去掉 `--offline` 重试或在实例里安装
    `ca-certificates` 后再安装；
- **无法识别包管理器 / 无映射**：报错说明不能自动安装，要求手工安装或换镜像；
- **安装成功但候选仍不存在**：报错，列出已尝试的候选路径；
- **目标文件已存在**：保持跳过，不改变重复安装语义；
- **非 PHP 产品**：任何使用 `copy_ca_bundle` 的产品动作都复用同一行为，不新增
  产品名分支。

## 4. 改动清单

| 文件 | 改动 |
| --- | --- |
| `src/actions.rs` | `Action::CopyCaBundle` 缺候选时按 `in_container()` / `offline` 走安装 CA 包再复制；更新 `actions::Options` |
| `src/buildenv.rs` | 新增安装单个系统包的入口，复用 `transform_install`；补充命令构造单元测试 |
| `src/build.rs` | `build::Options` 增加 `offline`，调用 `actions::run` 时传递 |
| `src/main.rs` | 各处 `build::Options` 填 `download.offline` |
| `src/host_commands.rs` | 增加按包名键取安装命令的接口（或等价 helper） |
| `packages/images.toml` | `[package_maps.apt]` / `[package_maps.dnf]` 登记 `ca-certificates` |
| `tests/...` | 单元测试 + OCI 验收记录；不把完整 Debian 构建塞进默认测试 |
| 文档 | 见第 6 节 |

## 5. 验收

### 5.1 全新 Debian 13 实例（主验收）

使用缓存镜像 `docker.m.daocloud.io/library/debian:13`（digest
`sha256:bfc36aecdece0387418759dba474aa856c026ca8087da3606b41b90ab0509c99`），
新建实例（例如 `debian13-ca-auto`），确认实例初始没有：

```text
/etc/ssl/certs/ca-certificates.crt
/etc/ssl/cert.pem
/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem
```

执行一次：

```bash
phprt install php@8.5.13 --disable-default-component all \
  --component 'openssl,curl' --sapi cli \
  --image sha256:bfc36aecdece0387418759dba474aa856c026ca8087da3606b41b90ab0509c99 \
  --instance-name debian13-ca-auto --ui plain
```

期望：

- 日志出现 `容器里安装 CA 证书：apt-get update && apt-get install -y ca-certificates`；
- 同一次 `install` 内完成复制，不需要 `--reinstall`；
- 安装树：
  - `etc/ssl/cert.pem` 存在
  - 约 `222073` 字节、`148` 张证书（以实例 `ca-certificates` 版本为准）
  - `etc/conf.d/00-ssl.ini` 仍存在且 `openssl.cafile` / `curl.cainfo` 指向
    `${SSL_CERT_FILE}`
- `phprt build php@8.5 --tag php:8.5.13-ca-auto` 的 `manifest.json` 含
  `opt/php-8.5.13/etc/ssl/cert.pem`，`base` 仍是 Debian digest；
- `podman load` 后运行 `tests/ci/history/20261223-1900-runtime-image-https/net-smoke.php`，
  22 项全部 `PASS`（openssl/curl、三站 HTTPS、openssl 直连握手、空 CA 负向对照）。

### 5.2 复用已有实例

在 `debian13-ca-auto` 再次执行 `install --reinstall --offline` 或增量安装：

- 不再执行 `apt-get update` / `dnf install`；
- `copy_ca_bundle` 直接从实例已有候选文件复制；
- 安装成功，证书文件保持存在。

### 5.3 离线且实例缺 CA

新建未装 `ca-certificates` 的 Debian 实例，执行同一 `install` 并加 `--offline`：

- 在 `copy_ca_bundle` 处失败并报出清晰错误；
- 不输出“没找到系统 CA”后继续成功；
- 不生成缺少 `cert.pem` 的完成安装树。

### 5.4 已有 CA 的非 Debian 实例

使用已有证书的 Fedora 43 OCI 实例（或检查 `packages/images.toml` 的 dnf 映射）：

- 候选文件存在时跳过包安装，直接复制；
- 打印的安装命令（如需验证）为 `dnf install -y ca-certificates`，不带 `sudo`。

### 5.5 宿主构建

宿主正常有 CA 时复制行为不变；宿主候选缺失时仍打印原警告、不执行包管理器。

### 5.6 单元测试

- `transform_install` 对 apt / dnf 生成的命令正确（含 apt `update`、`-y`、无 `sudo`）；
- `CopyCaBundle` 的纯决策逻辑（目标已存在 / 有候选 / 容器缺候选 / 离线 / 宿主缺候选）
  可测试，避免把真实包管理器装进单元测试；
- 更新 `build::Options` / `actions::Options` 构造相关测试。

## 6. 文档与记录

落地后同步：

- `docs/design/PRODUCT.md`：
  - `copy_ca_bundle` 字段行从“候选都不存在时警告，不失败”更新为宿主 / OCI 分支行为；
  - 第 5 节 CA 说明补充 OCI 自动安装 `ca-certificates` 再复制的流程；
- `docs/manual/OCI.md`：
  - 增加“OCI 构建实例的 CA 证书”小节，说明自动安装条件、命令、离线报错和
    如何手工预装；
- `packages/defs.star`：`copy_ca_bundle` 文档字符串同步；
- `docs/manual/USER.md` 如提到 post_install / CA 的具体警告行为，同步更新；
- 验收脚本与结果记录到 `tests/ci/history/<时间戳>-oci-ca-certificates/`；
- 本方案落地后按文档规则删除 `docs/plan/OCI-CA-CERTIFICATES.md` 并将条目从
  `docs/README.md` 的未实现方案表移除（若只完成部分则只保留剩余项）。

## 7. 风险

- 容器里执行包管理器需要网络；离线构建需要实例预先有 CA，否则按 5.3 明确失败；
- `apt-get update` 会受实例 sources / 代理影响，失败时错误必须显示实际命令，便于排查；
- CA 包安装发生在 `post_install` 阶段（编译结束之后），离线首次构建会先编译再失败，
  时间成本较高；若需要更早失败可在 `prepare_order` 预检并转为前置安装，但第一版先
  保持动作内最直接的“缺失即装再复制”，避免改动构建前流程；
- 安装证书不改变构建签名；同一安装树的可复现性仍受构建环境 `/etc/ssl` 证书版本影响，
  这是当前复制方式的既有约束。
