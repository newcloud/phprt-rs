# 依赖布局：product-local 与 shared-opt

状态：已完成（2026-12-10，本次工作区提交）。仅作历史；现行行为见
[manual/USER.md §2.2](../../manual/USER.md#22-完整配置) 的 `dependency_layout` 和
[design/PRODUCT.md](../../design/PRODUCT.md) 的 `runtime.self_managed`。

本文件自成一体：定义运行时依赖布局（`dependency_layout` 配置和产品自管依赖声明）及其实现边界；不引用、不修改其他方案或文档。

## 1. 目标

在 `phprt.toml` 增加项目级配置：

```toml
dependency_layout = "product-local"   # 默认
# dependency_layout = "shared-opt"
```

两种取值只决定同一件事的落地方式：**运行时共享库从哪里找**。

| 值 | 行为 |
| --- | --- |
| `product-local` | 共享依赖复制到产品树的 `lib/phprt`，安装后用 `$ORIGIN` RPATH 指向这个扁平目录 |
| `shared-opt` | 不复制；编译期给入口 ELF 写指向 `opt/<包>-<build_id>/lib` 的 RPATH |

约束：

- 默认 `product-local`，现有安装行为不变。
- 配置是项目级、显式选择，不提供同名 CLI 开关；`phprt.local.toml` 按现有配置优先级覆盖。
- 配置进入构建身份；切换后必须重建，不能走“已安装、无需改动”。
- 方案只改依赖库的运行时布局，不改 `--static` 语义，不改组件 mode 解析。

与 `dependency_layout` 正交，产品 profile 的 `runtime(...)` 块新增 `self_managed` 名单
（第 3.4 节），声明哪些依赖由产品自己装进产品树目录、不由 phprt 复制或写 rpath。

## 2. 问题：运行时布局被拆成“算路径”和“复制目录”两段

当前运行时库处理分散在两处：

- `src/build.rs` 的 `build_env()` 生成 `LDFLAGS=-L...` 和构建期 `LD_LIBRARY_PATH`。
  它不自己求闭包，闭包由调用方用 `link_closure()` 算好、作为 `deps` 参数传入。
- `src/build.rs` 的 `deploy_libs()` 用 `runtime_deps()`（`link_closure()` 对全部
  非 dep / tool 节点的并集）再算一遍，扫每个依赖前缀 `lib` / `lib64` 下所有含
  `.so` 的文件复制到 `lib/phprt`，最后 `patchelf --force-rpath`。

两处都源自同一个 `link_closure()`（`needs` 闭包），口径本身一致；真正的三个问题：

- `deploy_libs()` 按目录整扫，复制的是“依赖前缀里有什么 `.so`”，不是“产物实际
  链了哪些”——会复制没被链接的库；
- 闭包是**声明图驱动**（`needs`），不是 **ELF 驱动**（真实 `DT_NEEDED`）：声明为
  need 但构建系统没实际链接的依赖仍会进闭包；
- 产品 profile 里硬编码 `$ORIGIN/../lib/phprt`（`recipes/products/*/_profile.star`），
  布局变化时无法复用同一套计算。

本方案把这件事收敛成一个模型：**先算运行时闭包，再决定路径怎么落地**。复制和
rpath 都从同一份闭包生成，不再各写一套。

## 3. 统一模型

### 3.1 RuntimeClosure

`RuntimeClosure(node)` 表示一个节点运行时要用的共享库集合。元素包含：

- 依赖槽名；
- 实际 variant（只收 `shared`，`static` 不进入）；
- opt 前缀；
- 产物文件（见下）；
- 管理归属：`phprt-managed` / `product-managed`（见 3.4）；
- 直接依赖关系（用于审计）。

产物文件：优先取 `BuildType.shared.artifacts`，从每个声明产物沿软链解析到真实
文件，连同中间整条 `.so` 软链一起纳入；再补同目录里指向这些真实文件的 SONAME /
开发别名软链（例如 `libpcre2-8.so.0`、`libz.so.1` 可能不在声明产物里，也不是声明
软链的目标链，但 `DT_NEEDED` 用的正是它们）。缺失，或只声明了 SONAME 软链而解析
不到真实文件时，回退到该前缀 `lib` / `lib64` 下的 `.so*` 整目录。

计算规则：

- 从 `link_closure(node)` 出发，按当前 `Requests` 解析每个依赖的 variant。
- 只保留实际 variant 为 `shared` 的依赖；`static` 和不区分变体的 dep 不产生运行时目录。
- 产品 profile 的 `runtime.self_managed` 列出的依赖槽标记为 `product-managed`，从
  phprt 的复制 / rpath 里排除，编译期照常链接（第 3.4 节）。
- 闭包是传递的：`curl.so → libcurl.so → libssl.so` 中，`libssl` 也必须在闭包里。
- 顺序稳定：按依赖槽名排序；同一依赖先 `lib` 后 `lib64`；去重。
- 闭包里出现两个不同前缀提供同一 SONAME 时直接报错，不做“先到先得”。

边界：复制按声明图（`needs`）求**上界**，不按真实 `DT_NEEDED` 精确裁剪；声明为
need 但构建系统没实际链接的依赖仍会进闭包。读 ELF **只做诊断、不做复制**（已定，
依据：Spack 用声明图跑了十几年、从不读 ELF 决定依赖集，见第 13 节）：第 7.3 节的
**双源对照诊断**（声明闭包 vs 实际 `DT_NEEDED`）默认开启，读 ELF 只用于对照和告警。

### 3.2 RuntimeView

`RuntimeView(node, layout)` 是 `RuntimeClosure` 的落地结果，包含：

- `rpath`：写进 ELF 的路径串（即运行时搜索目录的序列化）；
- `materialize`：需要复制到产品树里的文件（只有 `product-local` 非空）；
- `mode`：`link-time` / `install-time` / `prebuilt-fallback`，用于 plan 和审计。

两种布局都只消费同一份 `RuntimeClosure`。复制、链接期 rpath、安装期 patchelf 都是
`RuntimeView` 的实现方式，不再各自计算依赖。

### 3.3 入口产物与库产物

- **入口产物**：会被直接执行或被 `dlopen` 的 ELF，包括产品主二进制、`libphp.so`、
  standalone 组件产物（PHP 扩展 `.so`）、nginx `modules/*.so`。
- **库产物**：`libcurl.so`、`libssl.so` 这类只作为依赖被加载的共享库。按管理归属再分：
  - `phprt-managed`：phprt 复制到 `lib/phprt`（product-local）或写 opt rpath（shared-opt）；
  - `product-managed`：产品自己装进产品树目录（如 `lib/private`），phprt 不碰（见 3.4）。

`shared-opt` 的 rpath 主要加在入口产物上；`phprt-managed` 库产物默认保持 opt 原样，
`product-managed` 库产物保持产品放置的原样。

### 3.4 产品自管依赖

`dependency_layout` 之外还有一条正交的轴：某个运行时依赖由 **phprt 管理**还是
**产品自管**。两者正交——不管 product-local 还是 shared-opt，产品自管的依赖都不该
被 phprt 复制、也不该写 opt rpath；它不是第三种布局值。

声明方式：产品 profile 的 `runtime(...)` 块加名单：

```text
runtime(
    lib_dir = "lib/phprt",
    rpath = {...},
    self_managed = ["openssl"],
)
```

语义：

- 编译期照常链接：`needs`、`-L`、`-DWITH_SSL={dep:openssl}` 都不变，只改运行时
  放置归属；
- product-local 下从 `materialize` 排除（不复制到 `lib/phprt`）；
- shared-opt 下从 opt rpath 排除（不写 opt 路径）；
- phprt 不 patch 产品自管的库：`runtime.rpath` 里不该出现针对产品私有目录
  （如 `lib/private/*.so*`）的 patch 条目，只保留入口产物指向该目录的 rpath。

典型例子：GreatSQL 把自己的 openssl 装进 `lib/private`，入口 `bin/*` 的 rpath
`$ORIGIN/../lib/private` 已覆盖它，入口的 `DT_RPATH` 再覆盖 libssl → libcrypto 的
传递链，所以 `lib/private/libssl.so` 不需要 phprt 改 rpath，也不需要再复制一份到
`lib/phprt`（否则两份同名库靠 rpath 顺序二义地挑一个）。

必须声明、不能靠检测：phprt 读不到产品把依赖装到了哪（第 11 节排除 ELF 解析）。
声明错了由第 7.3 节审计兜底：`ldd` 清空 `LD_LIBRARY_PATH` 后解析失败即安装失败，
不会静默坏。名单里写了某系列不需要的依赖槽是无害空操作。

## 4. 配置

本节只讲 `phprt.toml` 里的 `dependency_layout`；产品自管依赖 `self_managed` 在
product profile 的 `runtime(...)` 块（第 3.4 节），不在 `phprt.toml`。

### 4.1 字段

```toml
# 依赖布局：product-local（默认）/ shared-opt
#
# product-local：共享依赖复制到产品树的 lib/phprt，安装后用 $ORIGIN RPATH；
#   产品树自包含，opt 可删除，整树可搬迁。
# shared-opt：不复制；编译期给入口 ELF 写指向 opt 的绝对 RPATH。
#   产品树依赖 opt 存活，不能单独搬走；--global 下要求 opt 是稳定绝对路径。
dependency_layout = "product-local"
```

### 4.2 校验

- 只接受 `product-local` / `shared-opt`，其他值在配置加载时报错，文案带实际值。
- `phprt.toml` 与 `phprt.local.toml` 按现有规则合并；`phprt.local.toml` 优先。
- `shared-opt` 下，`--global` 且 opt 是项目内相对路径时直接报错：
  全局安装树不能依赖某个项目的私有 opt 目录。
- `shared-opt` 下，`opt_dir` 必须稳定；`opt_dir` 变化视为构建身份变化。
- `product-local` 下，`opt_dir` 仍只影响构建存储，不影响产品运行时。

### 4.3 不提供 CLI 覆盖

不为 `install` / `plan` 增加 `--dependency-layout`。布局是项目级决定，命令行临时覆盖
会让同一棵安装树的来源不可追踪。

## 5. 两种布局的行为

### 5.1 product-local

- 收集产品内所有入口产物的 `RuntimeClosure` 并集，再排除 `self_managed`（第 3.4 节）。
- 把并集里的共享库复制到 `{tree}/<runtime.lib_dir>`：
  - 按第 3.1 节的产物文件规则复制，含整条软链，不扫无关 `.so`；
  - 保留软链；
  - 扁平化后重名报错；
  - 只复制实际 variant 为 `shared` 的产物；
  - `product-managed` 依赖不复制。
- 安装期写 RPATH：
  - 每个入口产物写 `$ORIGIN/<从该产物所在目录到 lib_dir 的相对路径>`；`$ORIGIN`
    即产物所在目录，PHP 的 `bin/*` → `$ORIGIN/../lib/phprt`、`lib/*.so` →
    `$ORIGIN/phprt`、`lib/php/extensions/*/*.so` → `$ORIGIN/../../../phprt` 都是
    同一条规则的实例；
  - 复制进来的每个 `.so` 写 `$ORIGIN`，让同目录库互相解析；
  - 使用 `DT_RPATH`，不是 `DT_RUNPATH`。
- `runtime.lib_dir` 为空时保持现有“不收集依赖库”的语义。
- `runtime.rpath` 只保留产品自己的额外路径（例如 `lib/private`、`php_path` 相关目录）；
  指向 `lib/phprt` 的条目由布局自动生成，不再写死在 recipe 里。
- `patchelf`（或等价 rpath 设置后端）仍在安装期使用。

### 5.2 shared-opt

- 不复制依赖库；`lib/phprt` 存在时删除，不保留旧副本。
- 对每个入口产物，在链接阶段追加：

  ```text
  -Wl,--disable-new-dtags,-rpath,<dep1>/lib:<dep2>/lib:...
  ```

  - `dep*` 是该产物 `RuntimeClosure` 里的 opt 前缀，按稳定顺序排列；
  - `self_managed` 依赖不进 `dep*`，只靠产品 profile 的额外 rpath（如
    `$ORIGIN/../lib/private`）覆盖；
  - 使用 `DT_RPATH`，让传递依赖走同一条搜索路径（前提见 §6.1）。
- 产品 profile 的额外 rpath 仍按相对 glob 在安装期合并到最终 `DT_RPATH` 前面；
  这样 `$ORIGIN` 相对路径能按产物自己的位置解析。
- 构建系统自己写进入口产物的 rpath（如 swoole 的 `--with-openssl-dir`）只作补充：
  最终 `DT_RPATH` 以闭包的 opt 目录为准，已有路径去重后追加在后面。
- 库产物默认不写 rpath；由入口产物的 `DT_RPATH` 覆盖整条闭包（前提见 §6.1）。
- 构建系统忽略链接参数（如 nginx 的 `--with-ld-opt` 不透传环境 `LDFLAGS`）或
  预编译 / Go 产物，在安装期用 `patchelf --force-rpath` 补齐 opt rpath，即
  `prebuilt-fallback`。
- 没有共享闭包时（如 `--static` 把依赖都静态链进产物），shared-opt 会移除入口
  产物上旧的 product-local `lib_dir` rpath，不留下指向已删除目录的路径。

#### 示例：PHP 扩展 curl.so

```text
component:curl 产物: lib/php/extensions/.../curl.so
  NEEDED: libcurl.so
  RuntimeClosure: libcurl, openssl
  RPATH: /.../opt/libcurl-def456/lib:/.../opt/openssl-abc123/lib

dep:libcurl 产物: lib/libcurl.so
  NEEDED: libssl.so
  默认不写 RPATH，由 curl.so 的 DT_RPATH 覆盖
```

审计按第 6.2 节规则检查 `libcurl.so`：它若自带 `DT_RUNPATH`，会截断 `curl.so` 的父级
`DT_RPATH` 对 `libssl.so` 的解析（实测用例 3）。这时看 `libcurl.so` 自己的 RUNPATH
能不能解析到 `libssl.so`：能就通过（实测用例 4），不能才报错。

## 6. RPATH 规则

### 6.1 必须用 RPATH（实测已确认）

`-Wl,-rpath` 在现代 binutils 上默认生成 `DT_RUNPATH`。`DT_RUNPATH` 只对直接依赖
生效，不覆盖依赖的依赖。`shared-opt` 的“入口产物一条路径覆盖整条闭包”依赖
`DT_RPATH`，所以链接参数必须带：

```text
-Wl,--disable-new-dtags
```

实测（本机 glibc，第 13 节）：

- 入口用 `DT_RPATH`：传递依赖能解析（`a → libyyy → libzzz` 全解析）；
- 入口用 `DT_RUNPATH`：直接依赖解析、传递依赖 `libzzz` not found。

但“入口一条路径覆盖整条闭包”**有前提**：闭包里每个非系统库自己**不带** rpath /
runpath。只要中间库自带 `DT_RPATH` / `DT_RUNPATH`，它自己的依赖就改由它自己解析，
父入口的 `DT_RPATH` 不再插手（实测用例 3）。phprt 自己编的共享库不带 rpath 时成立；
预编译 / 第三方库带了 rpath 就不保证，必须靠审计验证（第 7.3 节）。

验收时 `readelf -d` 必须看到 `RPATH`，不能是 `RUNPATH`。

### 6.2 子库自带 rpath / runpath（实测已确认）

子库自带 `DT_RPATH` / `DT_RUNPATH` 时，它自己的依赖改由它自己解析，父入口的
`DT_RPATH` 不再覆盖（实测用例 3）。审计要逐个非系统共享库验证它的依赖真能解析，
而不是“有 RUNPATH 就报错”：

- 子库不带 rpath / runpath：依赖由父入口 `DT_RPATH` 覆盖，通过；
- 子库带 `DT_RPATH` / `DT_RUNPATH` 且能解析到自己的依赖：通过（实测用例 4）；
- 子库带 `DT_RPATH` / `DT_RUNPATH` 但解析不到：报错，提示重建该依赖或改用
  `product-local`。

判断“能不能解析”按动态加载器的实际搜索顺序（该对象自己的 rpath/runpath →
`LD_LIBRARY_PATH` → 系统缓存/默认路径）逐条 `DT_NEEDED` 验证，而不是只看有没有
rpath 标签。

### 6.3 路径形式

第一版使用**绝对 opt 路径**：

```text
/abs/path/.phprt/opt/openssl-abc123/lib
```

理由：

- 不需要处理 `$ORIGIN` 在不同产物深度下的相对层级；
- 不需要经过 make / shell / CMake 的 `$` 转义；
- 构建记录可以用 `{dep:名字@variant}` 归一化，dep 的 `build_id` 仍可跨 root 复用。

代价与身份：

- local 模式（opt = `<root>/.phprt/opt`）：rpath 烧进 `<root>`，**搬整个项目也要
  重建**，不只是产品树不能单独搬走。
- global 模式（opt = `~/phprtopt`，稳定绝对路径）：rpath 指向不随项目移动的路径，
  搬项目不用重建；`--global` 是 `shared-opt` 的推荐稳定宿主。

`shared-opt` 的语义就是“依赖活着的 opt 存储”，这一点必须在配置注释、`plan` 输出和
错误文案里说清楚。

相对 `$ORIGIN` 到 opt 的写法不在第一版范围。

### 6.4 链接参数注入位置

- autoconf / script：追加到 `LDFLAGS`。
- CMake：追加到 `CMAKE_EXE_LINKER_FLAGS`、`CMAKE_SHARED_LINKER_FLAGS`、
  `CMAKE_MODULE_LINKER_FLAGS`（已有值保留，追加在后面）。
- 不读环境 `LDFLAGS` 的构建系统（如 nginx 的 `--with-ld-opt`）：安装期
  `prebuilt-fallback` 补 rpath；审计会验证补完后的最终 ELF。
- 注入覆盖三条链路：产品主二进制、standalone 组件产物（PHP 扩展经 phpize +
  `build_env` 注入的 LDFLAGS 链接）、nginx 动态模块。三条链路的链接步骤不同，
  分别确认各自能拿到 rpath 参数。
- 只对入口产物所在节点注入；静态库、脚本、数据文件不走链接步骤。
- dep 节点共用 `build_env`，但作为库产物**不注入** rpath（第 5.2 节）。

### 6.5 链接期的 `-rpath-link`（实测已确认）

链接期注入 `-rpath` 只影响运行期加载；**链接时**解析传递 `DT_NEEDED`（例如
`curl.so` 链 `libcurl.so`，而 `libcurl.so` 依赖 `libssl.so`）需要另外的
`-Wl,-rpath-link,<dir>` 或 `-L<dir>` 才能让链接器找到传递依赖，否则链接报
`libzzz.so needed by libyyy.so not found (try -rpath or -rpath-link)`（实测）。

`build_env` 已经为闭包里的依赖都加了 `-L<dep>/lib`，多数情况覆盖；但要确认链接期
搜索路径和运行期 rpath 一致，尤其是入口产物只链接了闭包子集时。

## 7. 安装期与审计

### 7.1 product-local

- 清空并重建 `lib/phprt`；
- 按闭包复制；
- 对入口产物和复制库写 rpath；
- 运行审计。

### 7.2 shared-opt

- 删除 `lib/phprt`（如果存在）；
- 不复制；
- 对 `prebuilt-fallback` 产物补 rpath；
- 运行审计。

### 7.3 审计与双源对照（默认开启）

审计不是可选模式，是**默认开启的开发期诊断**：像早期埋的 `debug_assert` / 排错代码
一样，先开着抓漂移，抓完再决定是否收紧。分两部分：

**A. 双源对照：声明闭包 vs 实际 ELF**

对每个入口产物，读它真实的 `DT_NEEDED`（非系统库），和声明闭包（第 3.1 节）对照：

| 情况 | 含义 | 处理 |
| --- | --- | --- |
| 实际 `DT_NEEDED` 有、声明闭包没有，且该 SONAME 由某个 dep 提供 | recipe 漏写 `needs`（隐藏传递依赖） | 不复制（复制按声明图），**警告** recipe 漏声明 |
| `DT_NEEDED` 的 SONAME 不属于任何 dep | 系统库 | 不参与对照，不报错 |

不做“声明了 shared 但产物没链”的反向告警：PHP 扩展这类消费方会声明依赖、
运行时用宿主进程里已加载的库（如 swoole 声明 libcurl / openssl，但 `swoole.so`
自己的 `DT_NEEDED` 里没有它们），这是正常形态，不是 recipe 写多余。

**B. 解析验证（用第 6 节的实测规则）**

- `readelf -d` 检查 `RPATH` 存在且包含预期目录；
- 按第 6.2 节的规则逐个非系统共享库验证依赖能解析（不是“有 RUNPATH 就报错”）；
- 用清空 `LD_LIBRARY_PATH` 的环境执行 `ldd` 做最终加载验证，核对的是 `ldd`
  解析出的**整条传递链**，不只是入口的直接 `DT_NEEDED`——例如
  `libphp.so → libwebp.so.7 → libsharpyuv.so.0` 的第二层也必须落在预期目录；
- 确认所有非系统 `NEEDED` 都解析到预期目录：
  - `shared-opt`：预期 opt 前缀；
  - `product-local`：产品树 `lib/phprt`。
- `self_managed` 依赖只要求能被解析到（在产品私有目录），不要求它出现在 phprt 的
  复制 / rpath 里。
- 对 `dlopen` 产物（PHP 扩展、nginx `modules/*.so`）单独审计。

审计发现某入口产物 rpath 缺失或解析失败时，按产物类型处置：

- 预编译 / Go / 构建系统忽略链接参数的产物：降级为 `prebuilt-fallback`，安装期补
  rpath 后重审；
- 其余产物：直接让安装失败。

安装失败时列出：

- 产物路径；
- 期望的 rpath / 实际 rpath；
- 解析失败的库；
- 当前 `dependency_layout`；
- 可执行的改法（修 recipe 链接参数，或改回 `product-local`）。

## 8. 构建身份与 plan 输出

### 8.1 构建身份

- `dependency_layout` 进入产品 `inputs_digest`。
- `shared-opt` 下，解析后的 opt 根也进入**产品安装标记**；不同 opt 根不能共用同一份
  安装标记。注意和 dep 的 `build_id` 分开：dep 的 `build_id` 仍把 opt / root 归一化
  掉、跨项目共享（第 6.3 节），只有产品标记依赖解析后的 opt 根。
- 切换布局时 `decide` 返回 `Rebuild`，打印“依赖布局变化，重建”。
- `product-local` → `shared-opt`：重建并清掉 `lib/phprt`。
- `shared-opt` → `product-local`：重建并重新复制。
- `state.json` 可记录最近一次布局，仅用于显示；判定以配置和 `inputs` 为准。
- 纯静态构建（无 `shared` / `dynamic` 单元）没有共享闭包，布局不产生实际 rpath，
  但仍参与身份。

### 8.2 plan 输出

`phprt plan` 增加 `dependency_layout` 字段（文本输出在头部显示 `layout`）和
`runtime` 段：

```text
phprt plan
  root    .
  tree    .phprt/nginx-1.31.10
  layout  shared-opt

runtime
  product:nginx@1.31.10
    mode  link-time
    rpath /abs/.phprt/opt/luajit-<build_id>/lib:...:/abs/.phprt/opt/zlib-ng-compat-<build_id>/lib
```

`product-local` 显示：

```text
phprt plan
  root    .
  tree    .phprt/nginx-1.31.10
  layout  product-local

runtime
  product:nginx@1.31.10
    mode  install-time
    copy  4 shared libs -> {tree}/lib/phprt
    rpath $ORIGIN/../lib/phprt
```

`runtime.rpath` 里的 opt 前缀在预览时用 `<build_id>` 占位；真实构建用解析后的
`build_id`。

## 9. 实施清单

| 文件 | 改动 |
| --- | --- |
| `src/config.rs` | 新增 `dependency_layout` 字段、默认值、校验和配置注释 |
| `src/main.rs` | 读取布局，传给 build / plan / marker；切换时触发重建 |
| `src/recipe.rs` | `Runtime` 新增 `self_managed: Vec<String>`；`RuntimeClosure` 按管理归属分类 |
| `recipes/defs.star` | `runtime()` 新增 `self_managed = []` 参数 |
| `src/build.rs` | `RuntimeDep` / `RuntimeClosure`；`deploy_libs()` 按声明图复制、减去 `self_managed`；链接期 rpath；双源对照和 ldd 审计 |
| `src/elf.rs` | 用 goblin 读 `DT_NEEDED` / `DT_SONAME` / `DT_RPATH` / `DT_RUNPATH`，只服务诊断 |
| `src/flow/mod.rs` | 不新增字段；rpath 注入在 `build.rs` 按 Flow 类型处理（CMake 走 linker flags，其余走 LDFLAGS） |
| `src/render.rs` | `plan` 文本和 JSON 增加 `dependency_layout` 与 `runtime` 段 |
| `src/marker.rs` | `inputs_digest` 纳入布局和 shared-opt 的 opt 根 |
| `recipes/products/*/_profile.star` | 移除指向 `lib/phprt` 的布局生成 rpath，只保留产品额外路径；GreatSQL 声明 `self_managed = ["openssl"]`，保留 `lib/private/*.so*` 的通用 patch（会跳过 self_managed 提供的同名文件） |
| `tests/` | 配置校验测试、glob / `$ORIGIN` 相对路径测试、`self_managed` 与 shared-opt 的部署分支测试 |

不修改其他方案文档，不更新任何文档索引。

## 10. 验收

1. 配置：
   - 缺省是 `product-local`；
   - 未知值报错；
   - `phprt.local.toml` 能覆盖；
   - `shared-opt` + `--global` + 项目内相对 opt 报错。

2. `product-local`：
   - `lib/phprt` 只包含实际 variant 为 `shared` 的共享闭包；
   - 静态链进产品的库不出现；
   - `lib/phprt` 里每个 SONAME 软链的目标真实文件都在（整条链完整）；
   - `readelf -d` 和 `ldd` 在清空 `LD_LIBRARY_PATH` 后通过；
   - 整树改名后仍能运行。

3. `shared-opt`：
   - `lib/phprt` 为空或不存在；
   - 入口产物 `readelf -d` 显示 `RPATH`，包含预期 opt 目录；
   - `ldd` 在清空 `LD_LIBRARY_PATH` 后通过；
   - PHP 扩展 `curl.so → libcurl.so → libssl.so` 链式解析通过；
   - nginx `modules/*.so` 通过；
   - 删除 opt 后产品按预期失败（这是 `shared-opt` 的语义，不是 bug）。

4. 构建身份：
   - 修改 `dependency_layout` 后 `install` 不再报“无需改动”，而是重建；
   - `shared-opt` 修改 `opt_dir` 后重建；
   - `plan` 输出与实际 `readelf -d` 一致。

5. 审计：
   - 构建系统忽略 rpath 参数的入口产物走 `prebuilt-fallback` 补 rpath 并通过，或补完
     仍失败时给出可执行的错误信息；
   - 子库带 `RUNPATH` 时安装失败；
   - 重名 SONAME 时报错。

6. 产品自管依赖：
   - GreatSQL 声明 `self_managed = ["openssl"]` 后，`lib/phprt` 不再出现 libssl /
     libcrypto；
   - `lib/private/libssl.so` 的 rpath 未被 phprt 修改；
   - `ldd` 清空 `LD_LIBRARY_PATH` 后 mysqld 解析通过；
   - 误声明（产品实际没装到产品私有目录）时安装失败。

## 11. 不在本方案范围

- 为 `install` / `plan` 增加布局 CLI 开关；
- 相对 `$ORIGIN` 指向 opt 的写法；
- 用 ELF `DT_NEEDED` 精确裁剪**复制内容**（复制按声明图上界；读 ELF 只用于
  第 7.3 节的双源对照诊断，不驱动复制）；
- 未来的导出 / 分发命令把 opt 闭包一起打包；
- opt 存储 GC / 引用计数；
- 修改 `--static` 语义；
- 每个产品单独覆盖布局；
- 修改其他文档或其他方案。

## 12. 已定

- 默认 `product-local`；`shared-opt` 是显式项目级选择。
- 两种布局共享同一份 `RuntimeClosure`，复制和 rpath 都从它生成。
- 产物文件复制沿软链解析到真实文件，不因 recipe 的 SONAME 软链漏目标文件。
- 第一版复制是声明图（`needs`）上界，不做 ELF 精确裁剪；读 ELF 只用于双源对照诊断。
- `shared-opt` 第一版使用绝对 opt 路径。
- `shared-opt` 使用 `DT_RPATH`，不是 `DT_RUNPATH`（实测：`DT_RUNPATH` 不覆盖传递依赖）。
- 入口产物承担完整闭包的 rpath；库产物默认不写 rpath，但有前提（第 6.1 节）。
- 双源对照诊断默认开启（第 7.3 节）：声明闭包 vs 实际 `DT_NEEDED` 漂移告警/报错。
- 子库自带 rpath/runpath 不是错误，只有解析不到才报错（实测：用例 3 报错、用例 4
  通过）；重名 SONAME 仍报错；构建系统忽略链接参数的入口产物走 `prebuilt-fallback`
  （安装期补 rpath + 重审），补完仍不过才失败。
- 链接期要另外处理 `-rpath-link` 传递依赖解析（第 6.5 节）。
- 产品自管依赖用 `runtime.self_managed` 声明，与 `dependency_layout` 正交，两种布局下
  都从 phprt 的复制 / rpath 里排除，编译期照常链接。
- `self_managed` 必须声明、不靠检测；phprt 不 patch 产品私有目录里的库。
- 布局进入构建身份；切换必须重建。

## 13. 调研结论与实测

**已定（Spack 调研后）：**

- **复制按声明图，读 ELF 仅诊断**。Spack 用 `depends_on`（声明图，等价 phprt 的
  `needs`）决定 rpath 内容，编译期经编译器 wrapper 注入 `-Wl,-rpath`（只对
  `type` 含 `link` 的依赖），只在对 buildcache 做 relocation 时才用 patchelf 重写
  已烧进去的 rpath 字符串——它从不读 `DT_NEEDED` 来决定依赖集。phprt 照此：
  `shared-opt` 就是 Spack 模型，复制按 `needs` 上界，读 ELF 只用于第 7.3 节的
  双源对照诊断（这是 Spack 没有、能补它“声明写漏静默坏”这个洞的安全网）。

**落地时的选择：**

- **ELF 读取用 goblin**（`src/elf.rs`）。只取 `libraries` / `soname` / `rpaths` /
  `runpaths`，不自己处理 32/64 位、字节序和程序头映射。
- **webp 的 shared 产物漏声明**：`libwebp.so.7` 依赖 `libsharpyuv.so.0`，原 recipe
  的 `shared.artifacts` 只有 `lib/libwebp.so`，复制后 `libsharpyuv` 会静默落到系统
  `/lib64`。已把 `libwebpdemux` / `libwebpmux` / `libsharpyuv` 一并声明；审计同时
  改为核对 `ldd` 的传递链，这类漏复制会直接报错而不是静默用系统库。
- **GreatSQL 的 `self_managed` 已实测**：现有安装树里
  `lib/private/libssl.so.3` 与 `libcrypto.so.3` 是真实文件，`libssl.so.3` 自带
  `RUNPATH=$ORIGIN`，`bin/mysqld` 的 `RPATH` 是
  `$ORIGIN/../lib/private:$ORIGIN/../lib/phprt`。声明 `self_managed = ["openssl"]`
  后 `lib/phprt` 不再出现 libssl / libcrypto，`ldd` 从 `lib/private` 解析，mysqld
  正常启动。`lib/private` 里其它 bundled 库仍按 profile 的
  `lib/private/*.so*` 规则重写，但会跳过 `self_managed` 依赖提供的同名文件。
- **中间库带 `DT_RPATH`（非 `DT_RUNPATH`）**：未单独补测；按与 `DT_RUNPATH`
  相同的截断规则处理。

实测依据（本机 glibc，2026-12，脚本见 `tests/ci/history/20261209-rpath-transitivity/`）：

1. 入口 `DT_RPATH` + 中间库无 rpath → 传递依赖解析成功；
2. 入口 `DT_RUNPATH` → 直接依赖解析、传递依赖 not found；
3. 入口 `DT_RPATH` + 中间库 `DT_RUNPATH=/nonexistent` → 传递依赖 not found（父 RPATH
   被截断）；
4. 入口 `DT_RPATH` + 中间库 `DT_RUNPATH` 指向正确目录 → 全解析成功（子库 RUNPATH
   指对了就合法）。
