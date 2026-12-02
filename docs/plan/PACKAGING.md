# Linux x86_64 发行包与本地打包

状态：方案，未实现。落地后本文移到 `docs/`，并同步 README、`docs/CLI.md` 和
`docs/DESIGN.md` 的目录与索引；代码与本文冲突时以代码实际行为为准。

## 1. 目标与边界

提供一个免安装 Rust 的 Linux x86_64 预编译包：

- 下载、解压后直接运行 `<发行包>/phprt`；
- 不装 Rust，不需要手动传 `--recipes`；
- 不要求把发行包里的 `phprt.toml` 复制到项目目录；
- 本地打包脚本和 CI 使用同一个入口。

平台范围：

```text
x86_64-unknown-linux-gnu
```

构建基线是 **AlmaLinux 8（glibc 2.28）**，支持下限按 **Ubuntu 20.04+** 算；基线比
20.04 的 2.31 还低，所以 20.04 及更新的宿主都能运行。

| 宿主 | glibc | 结果 |
| --- | --- | --- |
| Ubuntu 20.04+ | 2.31+ | 支持下限 |
| Debian 10+ | 2.28+ | 可用（基线顺带覆盖） |
| RHEL / Alma / Rocky / CentOS 8+ | 2.28+ | 可用（基线顺带覆盖） |
| Ubuntu 18.04 | 2.27 | 不承诺 |
| CentOS 7 / RHEL 7 | 2.17 | 不承诺 |

支持范围只承诺 Ubuntu 20.04 及更新的发行版；更老的（18.04、CentOS 7）不再评估。

不在范围内：

- musl、ARM64、macOS；
- 交叉编译（脚本只接受上面这一个 target，且要求 `rustc` host 与 target 一致）；
- 把 GitHub 上传逻辑写进打包脚本；
- 改变 `phprt.toml` / `phprt.local.toml` 的加载规则和 `-c/--config` 语义；
- 改变产品、组件、依赖和 recipe 的声明。

## 2. 发行包布局（扁平，无 `bin/`）

```text
phprt-<version>-x86_64-unknown-linux-gnu/
├── phprt                 # 0755
├── phprt.toml            # 0644，项目配置模板
├── LICENSE               # 0644，MIT
└── recipes/              # 完整复制，包含 catalog.toml / bundles / components / dep /
                          # products / tools / upstream / images.toml / defs.star
```

- 可执行文件在包根，不放 `bin/`；`PATH` 直接指向包目录。
- `phprt.toml` 只是模板：程序仍然从 `<root>/phprt.toml` 和 `<root>/phprt.local.toml`
  读配置，**不会**因为二进制旁边有 `phprt.toml` 就自动加载它。
- exe 同级只用来定位 `recipes/`。
- 不打包：`phprt.local.toml`、`target/`、`.phprt/`、`dist/`、构建缓存、Rust 源码和
  workspace crates、任何开发机个人配置。

## 3. recipes 自动定位

### 3.1 优先级

```text
1. --recipes <目录>
2. 项目 phprt.toml 的 recipes
3. 项目根 <root>/recipes
4. 可执行文件同级的 recipes/
5. 报错
```

规则：

- 1、2 是显式指定：路径不存在时直接报错，并指出来源（`--recipes` 还是
  `phprt.toml`），不向发行包回落。
- 3、4 只在 `<候选>/catalog.toml` 是文件时才算命中，避免把无关的 `recipes/` 当成
  recipe 目录。
- 全部落空时给出一条错误，列出尝试过的路径，而不是只报
  `读不到 recipes/catalog.toml`。
- `--recipes ""` 和现在一样按「没写」处理。
- 第 3 步用项目根而不是进程 CWD：配置里的相对 `recipes`、state、构建目录都已经按
  `--root` 解析；`--root` 默认 `.`，所以普通用法和现在的 `./recipes` 完全一致，只有
  「在 A 目录执行、`--root` 指向 B」时才会不同。

### 3.2 exe 同级目录

```rust
std::env::current_exe()
    .ok()
    .and_then(|exe| exe.parent().map(|dir| dir.join("recipes")))
```

即：

```text
/opt/phprt/phprt      -> /opt/phprt/recipes
```

- Linux 上 `current_exe()` 走 `/proc/self/exe`，符号链接会解析到真实路径，所以
  `ln -s /opt/phprt/phprt ~/.local/bin/phprt` 仍能定位。
- `current_exe()` 失败时跳过这个候选，不 panic。
- 发行包被拆开使用（只把 `phprt` 拷到别处）时找不到 recipes，属于预期行为；错误里
  提示用 `--recipes` 指向一份 recipes。

### 3.3 开发模式不受影响

`cargo run` 的 exe 在 `target/debug/`（本机因 `~/.cargo/config.toml` 的
`build.target-dir` 实际在 `~/.cargo/target/debug/`），同级没有 `recipes/`，所以第 4 步
不命中；第 3 步命中仓库根的 `recipes/`。`cargo build` 的 `target/release/phprt`
和 `cargo install` 的 `~/.cargo/bin/phprt` 同理，不会误命中。

### 3.4 实现位置

沿用 `src/main.rs` 里的 `effective_recipes`（已有单测），改造成可测试的纯函数：

```rust
fn resolve_recipes(
    cli: Option<&Path>,          // --recipes，"空" 视为未指定
    config: &Config,             // phprt.toml 的 recipes
    root: &Path,                 // --root
    exe: Option<&Path>,          // current_exe()
) -> Result<PathBuf>
```

不直接读 `current_exe()`，便于单测；`main` 里传 `std::env::current_exe().ok()`。
命中 exe 同级时返回绝对路径。

`buildenv` 的 OCI 转发已经会对 recipes 做 `canonicalize` 并按原路径只读挂载，不需要
额外改动；发行包在 `/opt` 或 `$HOME` 下都能挂进容器。

### 3.5 发行包 recipes 的写操作

`catalog update` 和 `install` 的在线补丁提示（`[catalog] ask_before_online_update`）
都会写回 `recipes/catalog.toml`。发行包里的 recipes 按只读资源对待，但**不做特殊
处理**：写入失败时沿用现有的「写 catalog 失败 / 拒绝访问」错误，不新增只读检测，也
不自动复制到项目目录。读取类命令（`list` / `plan` / `install` / `add` / `audit` /
`scheme` 等）不受影响。

## 4. 本地打包脚本

新增 `scripts/package.sh`，是唯一的发行包构建入口。

### 4.1 接口

```bash
./scripts/package.sh                  # 输出到 <repo>/dist
./scripts/package.sh --help
./scripts/package.sh --target x86_64-unknown-linux-gnu
./scripts/package.sh --output ./dist
```

- `--target` 只接受 `x86_64-unknown-linux-gnu`，其它值明确报错，不做交叉编译。
- `--output` 相对调用者当前目录解析；默认 `<repo>/dist`。
- 脚本不依赖 `GITHUB_REF`、`GITHUB_TOKEN`、`gh` 或任何 CI 环境变量。

### 4.2 前置检查

1. `set -Eeuo pipefail`。
2. 用 `BASH_SOURCE` 定位脚本目录，`repo_root = script_dir/..`，不依赖 CWD。
3. 必需命令：`cargo`、`tar`、`gzip`、`sha256sum`；缺一个就报名字退出。另外用到
   `rustc`（随 cargo 提供）和 `git`（只用于 §6 的 `SOURCE_DATE_EPOCH` 默认值）。
4. 平台：`uname -s` 为 Linux、`uname -m` 为 `x86_64`；`rustc -vV` 的 `host` 必须是
   `x86_64-unknown-linux-gnu`，否则报「需要在该平台上原生构建」。
5. `tar --version` 必须包含 `GNU tar`（脚本用到 `--sort=name` / `--mtime`）。
6. `Cargo.lock` 必须存在（`--locked` 依赖它）。

### 4.3 版本与产物路径

不使用 `grep`/`sed` 解析 `Cargo.toml`：

```bash
pkgid=$(cargo pkgid -p phprt)      # path+file:///...#phprt@0.1.0
version=${pkgid##*@}               # 0.1.0

target_dir=$(cargo metadata --format-version 1 --no-deps \
  | grep -o '"target_directory":"[^"]*"' | head -1 | cut -d'"' -f4)
```

产物路径：

```text
$target_dir/$TARGET/release/phprt
```

不能写死 `target/`：本机 `~/.cargo/config.toml` 把 target-dir 改到了
`~/.cargo/target`，容器里又可能是 `/tmp/target` 或 `/src/target`。

构建命令：

```bash
cargo build --locked --release --target "$TARGET" -p phprt
```

只构建 CLI package，不构建整个 workspace。构建后检查产物存在且可执行。

### 4.4 组装与归档

1. `mktemp -d` 建临时 staging，`trap 'rm -rf "$tmp"' EXIT`。
2. 组装 `<tmp>/phprt-<version>-x86_64-unknown-linux-gnu/`：
   - `phprt`（`install -m 0755`）；
   - 仓库根 `phprt.toml`、`LICENSE`（`install -m 0644`）；
   - 完整 `recipes/`（`cp -a`，与仓库结构一致）；
   - 目录权限显式 0755，文件权限不受 umask 影响。
3. 归档：

```bash
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" \
    --owner=0 --group=0 --numeric-owner --format=gnu \
    -C "$tmp" -cf - "$NAME" | gzip -9n > "$out/$NAME.tar.gz"
```

4. 校验文件（在 `$out` 内生成相对文件名，`sha256sum -c` 可直接用）：

```bash
( cd "$out" && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256" )
```

5. 最后打印归档和校验文件的绝对路径。

预期产物：

```text
dist/
├── phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz
└── phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256
```

## 5. 构建环境（AlmaLinux 8）

新增 `scripts/package.Containerfile`，本地 podman 和 CI 共用：

```dockerfile
ARG ALMA_IMAGE=almalinux:8
ARG RUST_IMAGE=rust:1.100.0-bookworm

FROM ${RUST_IMAGE} AS toolchain

FROM ${ALMA_IMAGE}
RUN dnf install -y \
      gcc gcc-c++ make cmake perl nasm binutils \
      tar gzip git curl ca-certificates \
 && dnf clean all
COPY --from=toolchain /usr/local/rustup /usr/local/rustup
COPY --from=toolchain /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH
```

- 基础镜像和 Rust 都用固定 tag；`ALMA_IMAGE` 可换成国内镜像（如
  `docker.m.daocloud.io/library/almalinux:8`）。
- Rust 版本固定 `1.100.0`，本地和 CI 一致；不从 `static.rust-lang.org` 现装，直接
  复用官方镜像里的工具链，避免每次发布都依赖 rustup 网络。
- 只在容器里做**链接和打包**；运行时依赖仍是宿主 glibc，符号下限由 AlmaLinux 8 的
  2.28 决定。
- 需要 cmake / perl 是因为 aws-lc-sys（rustls 的加密后端）要现编 C 代码。
- 如果复制进来的工具链在 Alma 8 上缺库跑不起来，退路是在镜像里用 rustup 装同一个
  版本（`<pin>` 不变），不要换浮动版本。

## 6. 可复现性

- `SOURCE_DATE_EPOCH` 已设置时直接使用；未设置时用 `git log -1 --format=%ct`；不在
  git 仓库或没有 git 时报错，不静默用当前时间。
- tar 固定排序、mtime、owner/group，`gzip -n` 不记录原始文件名和时间。
- 只保证打包层稳定：Rust 二进制里仍有源码绝对路径、build id 等，换目录或换机器不会
  逐字节相同。文档和 Release 说明不承诺 bit-identical。
- 构建镜像的 `almalinux:8` / `rust:1.100.0-bookworm` 是 tag，不是 digest；发布脚本
  不对镜像摘要做校验，属于已知取舍。

## 7. 本地验收（podman / AlmaLinux 8）

```bash
podman build -t phprt-package -f scripts/package.Containerfile scripts

podman run --rm -e CARGO_TARGET_DIR=/tmp/target \
  -v "$PWD":/src:Z -w /src phprt-package \
  ./scripts/package.sh

cd dist && sha256sum -c phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256

mkdir -p /tmp/phprt-pkg
tar -xzf phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz -C /tmp/phprt-pkg

# 1) 目录内容
ls /tmp/phprt-pkg/*/phprt /tmp/phprt-pkg/*/phprt.toml \
   /tmp/phprt-pkg/*/LICENSE /tmp/phprt-pkg/*/recipes/catalog.toml
# 2) 不含开发文件
if tar -tzf dist/phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz \
   | grep -qE 'phprt.local.toml|/target/|/\.phprt/'; then
  echo '发行包里混入了开发文件'; exit 1
fi
# 3) glibc 上限（期望 2.28 或更低）
objdump -T /tmp/phprt-pkg/*/phprt | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1
# 4) 在 AlmaLinux 8 里直接运行
podman run --rm -v /tmp/phprt-pkg:/pkg:Z -w /tmp almalinux:8 \
  bash -lc '/pkg/*/phprt --version'
# 5) 从非仓库目录定位发行包 recipes
cd /tmp && /tmp/phprt-pkg/*/phprt list php@8.5
# 6) 开发模式仍用仓库 recipes
cd <repo> && cargo run -q -- plan php@8.5
```

`podman` 为 rootless 时容器 root 会映射成当前用户，`target/`、`dist/` 属主仍是自己；
SELinux 宿主需要 `:Z`。

## 8. GitHub Actions

保留现有 `test` job（Format / Test / Clippy / Release Build），新增 `package` job。

触发规则：

```yaml
on:
  push:
  pull_request:
```

`package` job：

```yaml
package:
  needs: test
  if: startsWith(github.ref, 'refs/tags/v')
  runs-on: ubuntu-latest
  permissions:
    contents: write
  steps:
    - uses: actions/checkout@v4
      with:
        fetch-depth: 0
    - name: 构建打包镜像
      run: docker build -t phprt-package -f scripts/package.Containerfile scripts
    - name: 校验 tag 与 Cargo 版本
      run: |
        tag="${GITHUB_REF_NAME#v}"
        pkgid=$(docker run --rm -e CARGO_TARGET_DIR=/tmp/target \
          -v "$PWD":/src -w /src phprt-package cargo pkgid -p phprt)
        ver="${pkgid##*@}"
        test "$tag" = "$ver" || { echo "tag $tag != Cargo 版本 $ver"; exit 1; }
    - name: 打包
      run: |
        docker run --rm -e CARGO_TARGET_DIR=/tmp/target \
          -v "$PWD":/src -w /src phprt-package \
          ./scripts/package.sh --output /src/dist
        sudo chown -R "$(id -u):$(id -g)" dist
    - name: 上传 Release
      env:
        GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
      run: |
        gh release create "$GITHUB_REF_NAME" --verify-tag --title "$GITHUB_REF_NAME" \
          dist/*.tar.gz dist/*.sha256 \
          || gh release upload "$GITHUB_REF_NAME" --clobber \
               dist/*.tar.gz dist/*.sha256
```

要点：

- 普通 push / PR 只跑 `test`；只有 `v*` tag 才打包和建 Release。
- `permissions: contents: write` 只在 `package` job 上。
- runner 上 `gh` 已预装，上传用官方 CLI；脚本本身不含发布逻辑。
- 容器以 root 运行，产物 `dist/` 用 `chown` 还给 runner 用户；`target` 放在容器的
  `/tmp/target`，不污染 workspace。
- 版本一致性用同一镜像里的 `cargo pkgid`，不解析 TOML，也不依赖 runner 自带的 Rust。
- 容器里仓库挂在 `/src`，所以 `--output` 写 `/src/dist`；写宿主绝对路径在容器里不存在。

## 9. 文档同步

README 只放最短可执行步骤和一张小配置表，不写长段落，详细规则链到 `docs/CLI.md`。

| 文件 | 改动 |
| --- | --- |
| `README.md` | 安装章节增加「预编译包」子节，见下方固定结构；现有源码构建说明保留；现有「要把 recipe 目录指过来」限定为源码构建 |
| `docs/CLI.md` | `--recipes` 行与「项目配置」补回落顺序、`catalog.toml` 标记、显式路径不回落 |
| `.gitignore` | 增加 `/dist/` |
| `docs/DESIGN.md` | 落地时把本文移出 `plan/` 并更新 §14 索引 |
| `docs/CATALOG-MODEL.md` | 补一句发行包里的 catalog 只读、更新要用可写副本 |

README 的「预编译包」子节保持这个结构（命令为主，正文不超过十来行）：

````markdown
### 预编译包（Linux x86_64）

需要 Ubuntu 20.04+（glibc 2.31+）。从 Release 下载、校验、解压，把包目录加进 PATH：

```bash
V=0.1.0
base=https://github.com/newcloud/phprt-rs/releases/download/v$V
curl -LO $base/phprt-$V-x86_64-unknown-linux-gnu.tar.gz
curl -LO $base/phprt-$V-x86_64-unknown-linux-gnu.tar.gz.sha256
sha256sum -c phprt-$V-x86_64-unknown-linux-gnu.tar.gz.sha256
tar -xzf phprt-$V-x86_64-unknown-linux-gnu.tar.gz
export PATH="$PWD/phprt-$V-x86_64-unknown-linux-gnu:$PATH"
phprt --version
phprt list php@8.5
```

phprt 自动使用包里的 `recipes/`，不需要 `--recipes`，也不需要复制 `phprt.toml`。
需要固定本机路径或代理时，在项目根写 `phprt.toml`（相对路径按项目根解析，
本机差异可写 `phprt.local.toml`）：

```toml
download_dir = "downloads"            # 相对路径；空时用 .phprt/downloads
enable_github_proxy_download = "enable"
# proxy_urls = ["https://gh-proxy.com/"]
# goproxy_enable = "enable"
# goproxy = "https://goproxy.cn,direct"
```

各键的完整含义见 [docs/CLI.md](docs/CLI.md) 的「项目配置」。
````

## 10. 代码改动清单

| 文件 | 改动 |
| --- | --- |
| `src/main.rs` | `effective_recipes` 改成 `resolve_recipes`：加入 `<root>/recipes`、exe 候选、`catalog.toml` 标记、错误列出候选；新增单测（CLI、配置、root、exe、显式不存在、全部不存在、空 `--recipes`） |
| `scripts/package.sh` | 新增，§4 |
| `scripts/package.Containerfile` | 新增，§5 |
| `.github/workflows/ci.yml` | 新增 tag 触发的 `package` job，§8 |
| `README.md` / `docs/CLI.md` / `docs/CATALOG-MODEL.md` / `.gitignore` | §9 |

不改 `src/config.rs`、`src/buildenv.rs` 的配置加载和容器转发逻辑。

## 11. 取舍

1. **AlmaLinux 8 基线（glibc 2.28）**：支持下限写成 Ubuntu 20.04+，基线比它低，
   顺带覆盖 Debian 10 / RHEL 8，不用为老宿主单独维护构建环境；更老的宿主不承诺。
2. **发行包 recipes 只读**：`catalog update` 和 `install` 的在线补丁写回按现有错误
   处理，不加只读检测；普通用户很少用到，先不扩展。
3. **不做 strip**：当前二进制 36M，`strip --strip-unneeded` 后约 25M，压缩后 11M → 9.6M，
   收益有限，保留符号便于排查问题。
4. **LICENSE 随包分发**：MIT 许可要求保留版权声明，成本只有一个文件。

## 12. 验收清单

```bash
# 打包（容器）
podman build -t phprt-package -f scripts/package.Containerfile scripts
podman run --rm -e CARGO_TARGET_DIR=/tmp/target \
  -v "$PWD":/src:Z -w /src phprt-package ./scripts/package.sh
# 校验
cd dist && sha256sum -c *.sha256
# 内容
tar -tzf phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz | head
# 解压并在任意目录使用
mkdir -p /tmp/phprt-pkg
tar -xzf phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz -C /tmp/phprt-pkg
cd /tmp && /tmp/phprt-pkg/phprt-0.1.0-x86_64-unknown-linux-gnu/phprt list php@8.5
# 开发模式
cd <repo> && cargo run -q -- list php@8.5
```

全部通过后：把本文从 `plan/` 移到 `docs/`，按 §9 更新文档，再提交。
