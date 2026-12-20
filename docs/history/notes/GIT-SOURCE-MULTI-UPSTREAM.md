# 多 upstream 与 Git 源方案

一次性记录，不作实施依据。多 upstream（HTTP 规则）已实现，现行行为见
[CATALOG-MODEL.md](../../design/CATALOG-MODEL.md)、
[CATALOG-UPDATE.md](../../design/CATALOG-UPDATE.md) 和
[RECIPES.md](../../manual/RECIPES.md)；示例见 `packages/dep/libpq/source.toml`（18 / 19
线分别引用 `[upstreams.pg18]` / `[upstreams.pg19]`，正则限定 18.x / 19.x）。Git 源部分
未实现，仅保留设计记录。

目标：让同一个 `source.toml` 可以按版本线配置不同的 `[upstream]` 更新规则，并支持
用系统 `git` 按固定 commit 获取源码。下方 luajit 相关内容保留为 Git 源原型设想，尚未
实现。

落地后需要同步更新：

- [../design/CATALOG-MODEL.md](../../design/CATALOG-MODEL.md)
- [../design/CATALOG-UPDATE.md](../../design/CATALOG-UPDATE.md)
- [../design/ADD-RECIPE.md](../../design/ADD-RECIPE.md)
- [../manual/RECIPES.md](../../manual/RECIPES.md)
- [../manual/USER.md](../../manual/USER.md)
- [../design/DEP-STORE.md](../../design/DEP-STORE.md)（如 cache / build 路径有变化）

## 1. 目标与非目标

### 1.1 目标

1. **同一个 `source.toml` 支持多个 upstream**：每条版本线可以选择自己的更新方式。
   例如一条线从 GitHub tag 归档下载，另一条线从 Git 仓库的滚动分支获取。
2. **支持 Git 源**：源码不再只有 HTTP 压缩包，也可以按仓库 + 固定 commit 获取。
   Git 只作为下载/获取协议，不要求保留仓库：`downloads/` 缓存和构建工作区都不包含
   `.git` 目录或 Git 元数据，最终源码形态与 HTTP 下载的 tarball 解压结果一致。
3. **保持可复现**：`install` / `add` / `remove` / `update` / `--lock` / `--offline`
   永远使用 catalog 中已固定的 commit，不直接跟踪远端 `main`。
4. **不破坏现有 source.toml**：现有 `[upstream]` 和纯 `url + sha256` 的 artifact
   不需要迁移。

### 1.2 非目标

- 不在构建阶段执行任意 shell git 操作（不把 clone 逻辑写进 recipe）。
- 不新增 Git 仓库托管、认证管理、SSH 私钥管理或 Git submodule / Git LFS 支持；
  `git archive` 的打包内容只包含该 commit 跟踪的普通文件（不含 submodule 内容和
  LFS 实体，和上游 release tarball 的边界一致）。
- 不支持从一个 Git 分支直接产生没有固定 commit 的构建产物。
- 不在 v1 引入 Cargo Git 客户端依赖（见 §4.3）。

## 2. 代表性依赖：`luajit`

`luajit` 选作原型和验收对象，原因是：

- 它已经是真实依赖，被 `lua-nginx-module` 使用，`nginx@1.29~1.31` 的依赖闭包可以覆盖
  `install` / `add` / `remove` / `update` 四条用户路径。
- 构建很小，recipe 只有 `make -j1 PREFIX=... TARGET_CFLAGS=-fPIC install`，不依赖
  autoconf/CMake 生成物，适合快速反复验证 clone、缓存和重建。
- 仓库本身同时有稳定的 tag 快照和活跃的滚动分支，天然适合测试“同文件不同源”：
  - 现有 `2.1` 线：GitHub tag 归档 tarball + `git info/refs` 查询规则；
  - 测试新增 `2.1-git` 线：从 `https://github.com/openresty/luajit2.git` 的
    `refs/heads/v2.1-agentzh` 获取固定 commit。
- `luajit` 的源码树可以由 Git 导出的文件树直接构建；不需要生成脚本，也不会引入
  额外构建工具，能单独验证 Git 下载/打包/解压路径是否通畅。

原型中 `lua-nginx-module` 的 `luajit` 约束临时允许
`["2.1", "2.1-git"]`；正式落地时是否把 `2.1-git` 留作可选线，还是只在测试夹具中使用，
在验收后再定。默认 bundle 的 `luajit = "2.1"` 保持不变。

建议的测试 fixture 形态：

```text
packages/dep/luajit/source.toml
  [versions."2.1"]       # 现有 tag tarball，保持不动
  [versions."2.1-git"]   # 新增 git 线
  [upstreams.release]    # 原来的 [upstream] 规则迁移或并存
  [upstreams.git-main]   # kind = "git" 的新规则
```

## 3. 第一部分：同一个 source.toml 多个 upstream

### 3.1 数据格式

保留现有单 `[upstream]` 作为兼容默认值，新增命名规则表 `[upstreams.<名字>]`，
版本线可以显式引用：

```toml
[versions."2.1"]
upstream = "release"
artifacts = [
  { version = "2.1-20261117", url = "...", sha256 = "..." },
]

[versions."2.1-git"]
upstream = "git-main"
artifacts = [
  {
    version = "2.1-git-20261220153000-c1abd73",
    git = "https://github.com/openresty/luajit2.git",
    commit = "c1abd73cceb8b1decb1d0a1db04103e5850b0999",
  },
]

[upstreams.release]
# 与现有 [upstream] 字段完全一致，可省略 kind，默认按现有的 HTTP/索引规则处理
url = "https://github.com/openresty/luajit2.git/info/refs?service=git-upload-pack"
link = "refs/tags/(?P<link>v2\\.1-[0-9]+)\\n"
version = "^v(?P<version>2\\.1-[0-9]+)$"
join = "https://github.com/openresty/luajit2/archive/refs/tags/{link}.tar.gz"

[upstreams.git-main]
kind = "git"
url = "https://github.com/openresty/luajit2.git"
ref = "refs/heads/v2.1-agentzh"
```

规则：

- 版本线写了 `upstream = "<名字>"` 时，只在该 `source.toml` 的
  `[upstreams]` 中解析，找不到直接报加载错误，不静默回退。
- 版本线没写 `upstream` 时，继续使用顶层 `[upstream]`；两者都没有时，该线没有
  update 规则（`catalog update` 跳过，用户补丁检查失败，和现在一致）。
- `kind = "http"` 可显式写，也允许省略；`kind = "git"` 必须写 `url` 和 `ref`。
  HTTP 字段和 Git 字段不能混写；未知字段、未知 `kind` 加载时报错。
- 同一逻辑组件的多个 `source.toml`（如 PHP 各系列）不再要求 `[upstream]` 完全一致；
  按“文件拥有哪些版本线”分别解析每条线的规则。仍然保证同一 `(组件, 版本线)` 只能由
  一个文件提供。
- 一个文件内允许多条版本线共享同一个 `[upstreams.<名字>]` 规则，避免重复。

### 3.2 数据模型与查询接口

需要把当前 `Source` / `Upstream` / `Script` 的“组件级一份”改成“版本线级一份”：

- `src/package.rs`：
  - `SourceFile` 增加 `upstreams: BTreeMap<String, UpstreamRule>`；
  - `SourceVersion` 增加 `upstream: Option<String>`；
  - `Source` 从 `upstream: Option<Upstream>` 改为按版本线解析出的规则映射，
    同时保留旧 `[upstream]` 的解析结果。
  - `validate_source_shape` 继续校验线、compat、series 的一致性，并新增对命名规则引用
    和字段组合的校验。
- `crates/upstream`：
  - `Script` 拆成规则枚举：`Script::Http(HttpScript)` / `Script::Git(GitScript)`；
    HTTP 规则保持现有 `url/link/version/join` 行为；
  - `Backend` 的 `script(component)` 改为 `script(component, line)`，返回该线所属规则；
  - `Backend.lines(component)` 仍然列出全部线，但每条线附带自己的规则来源。
- `src/patch_check.rs` / `src/main.rs`：传入的 `lines` 不变，仍按 `(组件, 线)` 过滤；
  不需要用户命令知道规则类型。

### 3.3 对 `catalog update` 的影响

`check_component` 不再假设一个组件只有一个脚本，改成：

1. 对选中组件读取全部选中线及其规则；
2. 按规则分组查询：
   - HTTP 规则沿用“同 URL 不带 `{line}` 时一次查询覆盖同规则的多条线；带 `{line}` 时按
     线查询”的现有优化；
   - Git 规则按 `(repo, ref)` 查询一次，再分别比较该规则下的版本线；
3. 逐条线产出 `Step` / `Row`；单条规则的查询失败只影响使用该规则的线，不影响同文件
   其它规则的线（现有报告状态、退出码规则不变）；
4. `--dry-run` 对 Git 规则只查询远端并生成待写入的 commit/version，不 clone 工作树、
   不写文件；
5. `--fill-sha256` 跳过 Git artifact（Git 没有 `sha256` 字段，commit 就是内容标识）；
6. 写回时仍走 `source.toml` 所在文件的 `versions.<line>.artifacts`，保留原注释、缩进、
   `[upstreams]` 表；`append_patch_to_array` 按规则类型写 HTTP 字段或 Git 字段。

版本线归属：

- HTTP 规则保持现有 `belongs_to_line` / 稳定版本过滤 / 文件名版本核对 / 可达性探测；
- Git 规则的 commit 快照版本由线名生成，天然属于该线，不做 HTTP 文件名核对和
  `final_url` 探测；详细版本格式见 §4.2。

### 3.4 对 `install` / `add` / `remove` / `update` 的自动补丁检查影响

现有用户路径不变：只有本次闭包里出现、且本次会下载或编译的 `(组件, 线)` 才检查，
仍然问一次、只写回对应线所在文件、写后返回 `Retry` 重新求解。差异：

- `patch_check::check` 仍传 `components + lines`；`phprt_upstream::run` 内部按线选规则，
  不再要求“一个组件一个查询”。
- 例如 `nginx` 只用 `luajit` 的 `2.1` 线时，即使 `source.toml` 里还有 `2.1-git` 线，
  安装 nginx 也不会查询或下载 Git 源；只有显式选择 `--dep luajit=2.1-git` 才会触发
  Git 线的检查和 clone。
- `add` 加入组件、`remove` 导致重编时沿用相同逻辑；`remove` 默认不检查的交互规则不变。
- HTTP 线发现新补丁仍要下载源码包计算 sha256 后写回；Git 线发现新 commit 只需固定
  commit 和生成快照版本，无需为了写 catalog 下载完整源码树（查询阶段只读取 commit
  元数据，见 §4.4）。
- 检查失败时保留本地数据并继续安装的行为不变；`--refresh` 的失败退出码规则不变。
- 并发检查时，同一组件不同规则的状态汇总仍按组件顺序输出，不因规则不同改变报告格式。

**Git 线的补丁检查可以和现有补丁升级一样跳过**：

- 回答 `n`、`--no-refresh`、`ask_before_online_update = false`、非交互环境、
  `--offline`、`--lock` 时都不联网查询远端分支，直接使用 `source.toml` 里已有的固定
  commit artifact 安装。
- `--refresh` 跳过询问直接查；查到新 commit 就写回新 artifact 并 `Retry`，失败按
  `--refresh` 规则报错。
- `--lock` 固定的是已记录的 snapshot `version`，不会因为远端 `main`/分支前进而移动。
- 用户命令只需要选择版本线，不需要手写 commit；构建用的 commit 必须由 catalog 中的
  artifact 提供（见 §4.1），缺 commit 的 Git artifact 在加载/求解阶段报错。

Git artifact 的 `commit` 不是可选项：如果允许 artifact 只有 `git = repo` 或只写分支，
构建结果会随远端变化，无法满足 cache、`--lock`、`--offline` 和 build_id 的确定性。
“不指定 commit”只适用于编写 upstream 规则时只写 `ref`，由 `catalog update` / 补丁
检查把当前 ref 解析成具体 commit 写入 artifact。

## 4. 第二部分：Git 源（Git 仅作下载方式）

### 4.1 artifact 格式与兼容性

`source.toml` 的 artifact 变成两种互斥形态：

```toml
# 现有压缩包
{ version = "2.1-20261117", url = "https://...tar.gz", sha256 = "..." }

# Git 源：仓库 URL + 固定完整 commit，不需要 url 和 sha256
{
  version = "2.1-git-20261220153000-c1abd73",
  git = "https://github.com/openresty/luajit2.git",
  commit = "c1abd73cceb8b1decb1d0a1db04103e5850b0999",
}
```

- 解析时要求 `url + sha256` 或 `git + commit` 二选一；混写、缺字段、commit 不是完整
  十六进制哈希都报错。
- `commit` 存完整 SHA（不存短哈希）；`version` 中的短哈希只用于展示和排序，不代替
  commit 校验。
- Git artifact 必须同时有 `git` 和 `commit`；只有仓库地址、没有 commit 的条目不能
  进入构建，加载时直接报错。用户选择版本线时不需要手写 commit，由 catalog 写入。
- `Artifact` / `Source` 相关结构增加类型区分，`Catalog::get`/`artifact_for` 对两种
  artifact 都能按版本线取最大版本或精确版本；`--lock`、显式补丁版本仍按 `version`
  查找后得到完整 commit。

### 4.2 Git 快照版本格式

Git 分支没有天然数字版本，采用固定宽度的可比较快照号：

```text
<line>-<UTC YYYYMMDDHHMMSS>-<commit 前 7 位>
```

例如 `2.1-git-20261220153000-c1abd73`。

- 时间取 commit 的 committer 时间（UTC），不是本地当前时间；dry-run 和正式写回对同一
  commit 生成同一版本。
- 如果远端 commit 时间 <= 当前线内最大版本时间（例如 rebase/时钟异常），取当前最大
  时间 + 1 秒，保证追加的新 artifact 始终是线内最大版本；完整 commit 仍保存。
- 现有版本比较器已能比较这种 `<line>-<时间>-<短哈希>` 形式；落地时补单元测试明确
  覆盖：属于该线、不被 `is_unstable` 过滤、按时间递增、同秒由短哈希稳定排序。
- `commit` 相同即视为当前版本，不生成重复 artifact。

### 4.3 获取方式选择：系统 `git` CLI，不新增 Cargo Git 依赖

结论：**v1 使用系统自带的 `git` 命令，通过子进程调用；不引入 `git2` / `gix` 等
Cargo 依赖。**

当前 phprt 真正需要的能力很少：查询远端 ref 对应的 commit、按固定 commit 获取源码、
打包成普通 `.tar.gz`、校验 commit、复用缓存和离线运行。系统 `git` 的
`ls-remote` / `fetch` / `archive` 已经能完成这些操作；上层 `source.toml`、缓存、
构建和补丁检查只依赖内部 Git 接口，不需要知道底层是 CLI 还是 Rust 库。

方案对比：

| 方案 | 优点 | 代价 |
| --- | --- | --- |
| 系统 `git` CLI | 无新增 Cargo 依赖；协议、HTTPS/SSH、代理、证书、凭据、浅克隆和按 commit fetch 都已成熟；实现和维护成本最低 | 宿主或镜像环境必须有 git；需要探测、错误提示和少量输出解析 |
| `git2` | Rust API 调用 libgit2，功能完整 | 需要编译 libgit2 及 TLS/SSH 等依赖，构建时间、二进制体积和依赖维护成本明显增加 |
| `gix`（gitoxide） | 纯 Rust，无 C 库构建 | 依赖树和编译面仍远大于“只是下载源码”；浅 fetch、认证、代理等 feature 组合和 API 维护成本较高 |
| 自实现 Git 协议 | 可控 | 需要处理 smart HTTP 等协议细节，明显超出当前需求 |

选择系统 `git` 的其他依据：

- 当前项目本身就在 Git 开发环境中运行，用户主机通常也已有 git；缺少 git 时明确报错
  并提示安装，不静默降级。
- 把 Git 操作封装在内部模块中，上层只依赖
  `ensure_git` / `ls_remote` / `fetch_commit` / `archive_commit`；以后如果明确要求
  “宿主不能装 git、phprt 必须完全自包含”，可以只替换内部实现为 `gix` 等 Cargo 库，
  不影响 `source.toml` 格式、catalog 更新、缓存和构建链路。
- 如果只使用 `git` 作传输但宿主没有 git，当前方案不假装支持；按 §4.3 的探测和错误
  提示处理。

实现要求：

- 新增内部 Git 模块（可放在 `crates/source` 或独立 workspace crate `phprt-git`，
  不依赖第三方 Git crate），封装：
  - `ensure_git()`：执行 `git --version` 探测；失败时错误信息说明“缺少 git 命令”，
    并通过 `packages/images.toml` 的 `[package_maps.*]` 增加 `git = "git"`，让宿主机
    提示可给出安装命令；
  - `ls_remote(repo, ref) -> commit`；
  - `fetch_commit(repo, commit, dest)`；
  - `archive_commit(repo, commit, dest)`（`git archive` 打包成单个 `.tar.gz`）；
  - `read_commit_time(repo, commit)`（查询阶段读取元数据用）。

**宿主是否有 git 的确认方式**：

1. **不只看文件或 PATH 猜测**：在实际要调用 git 的进程环境里执行
   `git --version`，要求退出码为 0，且 stdout 第一行匹配 `git version <X.Y...>`；
   不能仅检查 `command -v git` 或某个固定路径 `/usr/bin/git`。
2. **检查的环境必须是实际执行下载的环境**：本地模式是 phprt 进程的 PATH；构建镜像/容器
   模式下是真正运行 git 子进程的镜像实例 PATH，不能用宿主的探测结果代替实例。
3. **按需检查，失败前置**：
   - `catalog update` 只有在选中的组件里存在 `kind = "git"` 的 upstream 时才检查；
   - `install` / `add` / `remove` / `update` 只有本次源码闭包实际选中了 Git artifact
     时才检查；
   - `--downloads` 只对本次有 Git 源的任务检查；
   - 普通 HTTP/压缩包安装不受影响，宿主没有 git 也可以照常工作；
   - 检查发生在远端查询、写回 `source.toml`、创建缓存目录和修改 state 之前，缺 git 时
     直接失败，不留下半成品。
4. **错误提示**：明确说明哪一步需要 git（查询 ref / 下载 Git 源码），并复用
   `host_commands::Env` 和 `packages/images.toml` 的包名映射提示宿主安装命令；宿主模式
   只提示、不执行 `sudo` 安装；镜像模式沿用现有自动装包流程。
5. **测试**：把 PATH 改成不含 git 的临时目录，验证 Git 查询/安装返回清晰错误且普通
   HTTP 操作仍可通过；再验证 PATH 中放一个假的 `git --version` 失败或输出不是
   `git version ...` 时同样判为不可用。

**GitHub 仓库的镜像回退（复用现有 GitHub 镜像配置）**：

Git 源不直接使用镜像地址，而是和 HTTP 下载共用同一套 GitHub 镜像配置，并保持
“原始 GitHub 地址优先，失败后才按顺序重试镜像”的顺序：

- 复用 `enable_github_proxy_download` 开关、`proxy_urls` 列表（`phprt.toml` /
  `phprt.local.toml`，含内置 4 个默认镜像）和 `PHPRT_GITHUB_MIRRORS` 覆盖规则
  （非空覆盖列表，空字符串关闭），语义与 HTTP 下载一致。
- 只有仓库地址以 `https://github.com/` 开头的 Git 源才追加镜像；其他 Git 主机只有
  原始 URL。
- 候选顺序固定为：先 `https://github.com/...` 原始仓库地址；只有直连失败（非零退出、
  超时、TLS/连接错误等）才按配置顺序尝试 `镜像前缀 + 原始URL`。直连成功时绝不访问
  任何镜像。
- `ls_remote`、`read_commit_time`/`fetch_commit` 每次联网操作都独立按这个候选顺序
  尝试；每个候选使用全新的临时仓库，失败后清理再换下一个，避免上一次失败的 fetch
  残留影响下一次。
- 每个候选有有界超时：`ls-remote` 等元数据查询的直连沿用 30 秒预算和
  `PHPRT_GITHUB_DIRECT_TIMEOUT`；下载/打包的 fetch 沿用现有下载超时 `--timeout`。
  超时终止 git 子进程并按失败处理，继续下一个候选。
- 只有 git 命令层面的失败才切换候选；如果直连 `ls-remote` 成功返回但 ref 不存在或
  返回多个结果，属于确定性错误，直接报错，不再重试镜像。
- 无论直连还是镜像，fetch 后都必须校验 commit 精确等于 catalog 中的完整 commit；
  不一致时该候选失败且不写缓存。切换候选时日志打印当前候选地址（不带凭据）和失败
  原因；全部候选失败时汇总报告，不静默改用其他分支或 commit。
- `--offline` 下绝不调用 git 访问网络，也不尝试候选；只检查本地缓存是否已有精确
  commit。`--lock` 只使用已固定 commit，不触发远端查询或镜像重试。
- 现有 `--proxy` 的本地 HTTP 代理仍通过 `-c http.proxy=...` 传给 git；它和上述仓库
  镜像列表相互独立，可以同时使用（走本地代理时通常直连候选即可成功）。

其他约束：

- 子进程环境设置 `GIT_TERMINAL_PROMPT=0`，禁止交互卡住；错误输出保留 git 的关键 stderr
  并带上 repo/ref/commit，不打印无界日志。

如果以后明确要求“宿主没有 git 也能运行”，再单独评估 `gix`；本方案不提前引入。

### 4.4 更新查询：`ls-remote` + commit 元数据

Git upstream 规则：

```toml
[upstreams.git-main]
kind = "git"
url = "https://github.com/openresty/luajit2.git"
ref = "refs/heads/v2.1-agentzh"
```

查询步骤（`catalog update` 和用户补丁检查共用）：

1. `git ls-remote <url> <ref>` 得到目标 commit（`<url>` 按 §4.3 的候选顺序：直连
   GitHub 优先，失败后才重试镜像）；ref 不存在或返回多个结果时该线失败。
2. 当前线已有最大 artifact 且 `commit` 相同：直接报告 `无更新`，不再 fetch。
3. commit 不同：在临时目录初始化 bare 仓库并浅 fetch 该 commit（只为读取 commit
   元数据和生成版本，不检出工作树，也不保留仓库目录）：
   `git fetch --depth 1 --no-tags <repo> <commit>`（服务端不支持按 commit fetch 时
   回退到浅 clone 后 fetch），读取 `git show -s --format=%ct <commit>`，按 §4.2 生成
   版本。
4. 生成新 artifact `{ version, git = url, commit }`；写回 `source.toml`（备份、临时文件
   复检、原子替换沿用现有流程）。Git 线不需要下载源码包计算 sha256。
5. `--dry-run` 只打印将要追加的版本和 commit，不写文件。

### 4.5 下载、缓存与解压

数据流仍然保持“下载阶段准备单个源码文件 → 解压阶段解到构建工作区”，Git 源在写入
`downloads/` 前打包成单个 `.tar.gz`，**不在 downloads 里保留 checkout 目录或大量
小文件**：

```text
collect -> download
             ├─ HTTP: 下载到 downloads/<组件>/<文件名>（不变）
             └─ Git:  fetch 固定 commit 后用 git archive 打包成
                      downloads/<组件>/git-<完整 commit>.tar.gz
          -> extract（两种源都走现有压缩包解压流程）
          -> build（工作区源码根不变）
```

打包细节：

- 缓存文件：`<download-dir>/<组件>/git-<完整 commit>.tar.gz`，每个 commit 一个文件；
  文件名带完整 commit，不按分支名命名，不产生额外目录、.git 或标记文件。临时仓库只
  建在缓存目录外的临时目录，结束后删除。
- 固定 commit 获取并打包：
  ```text
  git init --bare <tmp>
  git -C <tmp> fetch --depth 1 --no-tags <repo> <commit>
  git -C <tmp> cat-file -e <commit>^{commit}   # 必须精确命中 catalog commit
  git -C <tmp> archive --format=tar --prefix=<name>/ <commit>
  # 将 tar 流用 gzip（mtime=0）写到 <cache>/<component>/git-<commit>.tar.gz.tmp
  # 成功后原子 rename 为 git-<commit>.tar.gz
  ```
  服务端拒绝按 commit fetch 时回退为 `git clone --no-checkout --filter=blob:none`
  到临时目录后再 fetch 同一 commit；仍失败则报错，不改为跟踪分支。回退用的临时仓库
  同样在生成归档后删除，不会进入 `downloads/` 或工作区。`git archive` 只打包该
  commit 跟踪的文件，天然不包含 `.git`，只包含普通文件/权限/符号链接，不包含
  submodule 内容和 Git LFS 实体（与上游发布 tarball 相同边界）。
- 解压阶段不需要新增“复制目录”分支：`.tar.gz` 直接复用 `phprt_extract` 的现有
  解压、顶层目录 flatten、临时目录原子替换和 `build-session` 状态逻辑；`--downloads`
  生成的缓存文件也能被后续离线安装直接复用。
- `--downloads` 触发 fetch + 打包；`--offline` 只检查
  `git-<commit>.tar.gz` 是否存在且非空，缺失时提示先运行 `--downloads`；损坏的包在
  解压阶段报错并清理，不静默改用别的 commit。
- 并行/进度：Git 任务复用现有下载队列的进度行和限流，但按仓库主机 bucket 限流；
  输出显示 `[dep] name commit`；打包完成后进度口径是单个归档文件大小。

### 4.6 构建签名、state 与锁

- `build.json` / build_id / `.phprt-sig` / `.phprt-deps.json` 记录 Git 源的
  `(git repo, commit)`（可以同时记录 version），commit 变化一定触发新 build_id 和重编；
  不再把空 `url/sha256` 当作普通压缩包签名。
- 下载缓存路径、解压路径、构建请求都从 `Source` 的新类型取信息；缓存文件统一是
  `git-<commit>.tar.gz`，UI/plan 显示 `git <repo>@<commit>`，同时保留 version 便于
  阅读。
- state 仍记录版本的 `line/version`（不复制大块源码字段）；`--lock` 从 catalog 的精确
  版本解析出 commit，保证锁定的版本对应唯一 commit；`scheme` 输出的命令也保持可用。
- 现有 `layout::archive_path` 的 HTTP 命名逻辑不改；Git 使用独立的 cache_path 生成函数，
  避免 URL basename 为空或 `v2.1.tar.gz` 同名冲突。

### 4.7 在 Bundle、`--dep` 和 `state.json` 中的表达

Git 源只增加“源码获取方式”，不新增一种版本选择语法。下面以线名 `main` 为例
（测试 `luajit` 也可以命名为 `2.1-git`，规则完全相同）：

**Bundle**：只写版本线名，不写快照版本和 commit：

```toml
[deps]
luajit = "main"
```

- 线名是 `source.toml` 的 `[versions."main"]` 键；不写
  `main-20261220153000-c1abd73` 这样的快照版本，也不写 commit（遵守现有
  “bundle 只写默认线、补丁号只写在 source.toml”的规则）。
- 消费方约束也必须允许该线，例如 `lua-nginx-module` 的
  `[compat."0.10".deps] luajit = ["2.1", "main"]`；否则求解阶段按现有规则报线冲突。
- 线选定后，默认使用该线内版本最大的 artifact（即最新写入的快照）。

**`phprt --dep`**：

```bash
# 选线：由当前线内最大快照决定实际 commit
phprt install nginx@1.30 --component lua-nginx-module --dep luajit=main

# 精确锁定某个已写入 catalog 的快照（和精确补丁版本一样，版本字符串属于 main 线）
phprt install nginx@1.30 --component lua-nginx-module \
  --dep luajit=main-20261220153000-c1abd73

# 属性写法等价
phprt install nginx@1.30 --component lua-nginx-module --dep 'luajit=version:main'
```

- 值先匹配版本线名；匹配不到时按 artifact 的 `version` 在所有线里反查，因此精确
  快照写法会解析为 `line = "main"`、`version = "main-..."`。省略 provider 包名时
  用默认提供者，与现有 `--dep` 规则一致。
- `--lock` / `scheme --lock` 仍按 `state.deps.<slot>.version` 精确锁定；锁定的快照
  版本必须在 catalog 的 `main` 线里能找到对应 artifact，找不到时报错，不回落。

**`state.json`**：

```json
{
  "bindings": {
    "luajit": { "line": "main" }
  },
  "deps": {
    "luajit": {
      "line": "main",
      "version": "main-20261220153000-c1abd73"
    }
  }
}
```

- `bindings` 只记录用户显式选择（`--dep luajit=main` 或精确快照），值仍是线名；
  bundle 默认线不写入 `bindings`。
- `deps.<slot>.line` 是 `source.toml` 的版本线名 `main`；
  `deps.<slot>.version` 是实际解析到的快照版本。
- **state 不新增 `commit` / `git` 字段**：state 继续只记录 line 和 version；
  commit 属于 catalog artifact，由 `catalog.get(..., line, version)` 唯一查出。
  `--lock`、离线重装和 `scheme --lock` 都通过 `line + version` 找到同一个 Git
  artifact，再使用其中的完整 commit。
- 外部组件使用 Git 源时同样写在 `components.<名字>.line` / `.version`；bundled
  组件仍跟随产品版本，没有自己的 Git 线。现有 schema 版本 10 不需要升级，字段类型
  和可选值都是现有字符串。

## 5. 实施阶段

1. **M1：schema 与读取**
   - `source.toml` 支持 `[upstreams.<name>]`、版本线 `upstream` 引用、Git artifact
     字段解析；
   - `SourceIndex` 合并多文件时按线保存规则，保持现有单 `[upstream]` 兼容；
   - 补全部解析/校验单元测试，先不改命令行为。
2. **M2：规则分发与更新**
   - `Script` 枚举化、`Backend.script(component, line)`、按规则分组查询；
   - `catalog update` 支持 Git 线（ls-remote + commit 元数据 + 写回），
     支持 `--dry-run`、`--fill-sha256` 跳过、部分失败隔离；
   - `patch_check` 传线过滤和 `Retry` 流程适配 Git 线。
3. **M3：Git 获取与构建链路**
   - 新增内部 Git 调用模块与 `ensure_git`；`packages/images.toml` 补 `git` 映射；
   - `Source` 区分归档/Git，下载阶段按“直连优先、失败后按配置顺序重试镜像”fetch
     固定 commit 并 `git archive` 打成单个 `git-<commit>.tar.gz`，校验、原子落盘、
     离线复用；
   - 解压阶段复用现有压缩包流程；build_id/签名/日志/plan 展示适配。
4. **M4：`luajit` 原型与用户路径验收**
   - 用临时/可切换的 `luajit` 测试线跑完整用户流程；
   - 补 README 和对应 design/manual 文档；完成后本方案移入 `history/completed/`。

## 6. 验收标准

### 6.1 `luajit` 混合源验收

使用 `2.1`（HTTP tag 规则）和 `2.1-git`（Git 分支规则）两条线：

| 场景 | 预期 |
| --- | --- |
| 读取/加载 | 旧 `[upstream]` 文件全部通过；同一文件两个命名规则互不干扰 |
| `catalog update luajit --dry-run` | 两条线分别显示无更新/待更新；不联网修改文件 |
| 本地 bare 仓库新增 commit 后更新 `2.1-git` | 只追加新 Git artifact，保留旧 commit；`2.1` 线不变 |
| `--fill-sha256` | 只补 HTTP artifact，不碰 Git artifact |
| 关闭网络（`--offline`） | 命中已缓存 commit 成功；无缓存时明确报错且不调用 git 联网 |
| downloads 缓存形态 | 下载后只新增一个 `git-<commit>.tar.gz`，不残留临时仓库、`.git` 或 checkout 小文件目录 |
| 缺少 `git` 命令 | 在 clone / git 查询前报清楚缺 `git` 及安装提示，不产生半成品缓存 |
| GitHub 镜像回退 | 直连成功时不访问镜像；模拟直连失败后按 `proxy_urls` / `PHPRT_GITHUB_MIRRORS` 顺序重试，候选失败清理临时仓库，commit 校验通过才落缓存 |

### 6.2 `install` / `add` / `remove` / `update` 与自动补丁检查

以 `nginx@1.30` + `lua-nginx-module` + `luajit=2.1-git` 为例：

- 首次 `install` 时选择 `2.1-git`：检查 Git 线、写回 commit、按精确 commit 获取并打成
  `.tar.gz` 后解压编译成功，nginx 的 lua 模块可以链接同一份 luajit。
- 远端分支新增 commit 后：
  - 交互式 `install` / `add` / `update` 回答 `y` 时只更新闭包里的线，写回新 commit；
  - 回答 `n`、`--no-refresh`、`--offline`、`--lock` 时跳过 Git 线查询，继续使用本地
    已固定的 commit；
  - `remove` 的默认不检查行为保持不变；
  - 仅选择 `2.1` 的默认 nginx 安装不会触发 `2.1-git` 的查询或 clone。
- `--lock` 固定已安装的 snapshot version 后，即使远端分支前进，重装仍获取同一
  commit。
- 下载缓存和构建工作区都不存在 `.git`（或 Git 元数据目录）；再次构建签名未变时复用，
  commit 改变时重编。

### 6.3 非功能回归

- `cargo fmt --all`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`；
- `python3 scripts/check-bundles.py`；
- 现有全部 `source.toml` 的 `phprt-upstream` 自检和 `catalog update --dry-run` 行为不变；
- 旧 HTTP artifact 的下载、sha256、缓存、离线、锁测试全部不回归。

## 7. 风险与边界

- **Git 分支速度/时钟**：snapshot 版本只用于选择最新 artifact；真正不可变的是完整
  commit，比较/锁/构建都不能只看短哈希。
- **大仓库获取成本**：优先浅 fetch 精确 commit；部分服务器不支持按 commit fetch 时
  需要回退到临时仓库，日志要说明回退原因；临时仓库在打包后删除，不在构建阶段做增量
  工作区，也不在源码树保留 `.git`。
- **代理与镜像**：Git 源复用现有 GitHub 镜像配置，但始终直连 GitHub 优先，只有直连
  失败才按顺序重试镜像；公网镜像对 Git smart HTTP 的支持程度和可用性会变化，失败的
  候选会被跳过，用户可通过 `enable_github_proxy_download = "disable"` 或
  `PHPRT_GITHUB_MIRRORS` 调整，也可使用 `--proxy` 或系统 git 的代理/URL 重写配置。
- **多文件同组件**：同一逻辑组件分散在多个 `source.toml` 时，规则按文件/线归属解析，
  写回仍只能改拥有该线的文件；同一 `(组件, 线)` 重复仍报错。
- **不自动新增线**：Git upstream 只更新已有线；新增 Git 线仍由开发者手工写入
  `source.toml` 和消费方约束。
