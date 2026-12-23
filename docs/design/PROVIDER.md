# 依赖提供者（provider）

状态：已实现。recipe 字段与校验见 [CONTRACT.md](CONTRACT.md) §4.1，本文件说明整体
模型和数据形状。

## 1. 三个身份

| 身份 | 例子 | 用途 |
| --- | --- | --- |
| 源码段 | `zlib-ng` | `source.toml` 的段、补丁数组、下载缓存 |
| 具体包 | `zlib-ng-compat` | recipe 文件名、构建目录、安装前缀、构建签名 |
| 依赖槽（虚拟名） | `zlib` | `needs`、`dep:`、state `deps` 的 key、命令行 `--dep` 左边 |

- 包名 = recipe 文件名；Dep / Tool 源码段默认等于包名，Component 默认
  `{product}-{name}`；显式 `catalog` 用于共享别的源码段。
- 普通依赖的包名、源码段、槽名三者相同（`openssl`）。
- provider 是包名和槽名不同的 dep recipe，用 `PROVIDES` 声明自己能填哪个槽。
- 槽可以没有同名包和同名 catalog 段，只由 provider 填充（`jpeg` -> `libjpeg-turbo`）；
  这类 provider-only 槽和普通依赖槽按同一套规则选线。
- 一个源码段可以被多个包共用（如 native 和 compat），补丁只写一处。
- 一个 provider 只填一个槽；不允许链式 provider。
- compat 是 compat 包唯一的构建方式（`--zlib-compat`），不暴露成 feature 或变体。

## 2. recipe

```python
# packages/dep/zlib-ng-compat/package.toml 声明 catalog = "zlib-ng" 与 [provides]
PROVIDES = {
    "2.3": {"zlib": ["1.3"]},          # 包线 2.3 填 zlib 槽时，声明逻辑线 1.3
}


def target(ctx):
    self = ctx["self"]
    return dep(
        name="zlib-ng-compat",         # 包名 = 文件名，不是槽名
        version=self["version"],
        url=self["url"],
        sha256=self["sha256"],
        build=autoconf(configure=["--zlib-compat", "--prefix={prefix}"]),
        artifacts=["lib/libz.so"],
    )
```

- `CATALOG` 的值必须是 catalog 里存在的段（默认等于包名）。
- 版本、url、sha256 由 loader 按 `CATALOG` 段和绑定线注入 `self`；recipe 不写版本号。
- `PROVIDES` 的 key 必须是该段里的线（这里是 `2.3`）；内层恰好一个依赖槽。

包名和源码段同名时不用写 `CATALOG`，只写 `PROVIDES`：

```python
# packages/dep/libjpeg-turbo/package.toml：源码段 libjpeg-turbo，槽 jpeg
PROVIDES = {
    "3.1": {"jpeg": ["3.1"]},          # 包线 3.1 填 jpeg 槽时，声明逻辑线 3.1
}
```

`jpeg` 没有同名包，也没有 `[jpeg]` 段；`catalog update jpeg` 会报 catalog 里没有
这个组件，`catalog update libjpeg-turbo` 才查询上游源码段。

## 3. 写法

```toml
# bundles/platform/fedora43.toml：跨产品共享的 Platform Bundle 默认（default = true）
[deps]
zlib = "zlib-ng-compat@2.3"   # 槽 zlib，包 zlib-ng-compat，源码线 2.3
jpeg = "libjpeg-turbo@3.1"    # 槽 jpeg，包 libjpeg-turbo，源码线 3.1
```

```bash
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3.3   # 精确补丁
phprt install php@8.5 --dep zlib=1.3                    # 省略包名 = 默认提供者

phprt install php@8.5 --dep jpeg=libjpeg-turbo@3.1      # provider-only 槽
phprt install php@8.5 --dep jpeg=3.1                    # 唯一候选可省略包名
```

省略包名时用同名包；没有同名包时要求只有一个候选包。候选多于一个时报错，要求写成
`包@线`。源码段名不是包，provider 包也不能直接当槽选择：

```text
--dep zlib=zlib-ng@2.3        → 「zlib-ng」是源码段名，不是包；填 zlib 请用 zlib-ng-compat
--dep zlib-ng-compat=2.3      → provider 包不能直接选择；请用 --dep zlib=zlib-ng-compat@<线>
--dep zlib=openssl@3.5        → openssl 的线 3.5 没有声明能填 zlib（PROVIDES）
--dep libjpeg-turbo=3.1       → provider 包不能直接选择；请用 --dep jpeg=libjpeg-turbo@<线>
```

PHP 7.4–8.6、nginx 1.29–1.31 的 `zlib = "zlib-ng-compat@2.3"` 和 PHP 7.4–8.6 的
`jpeg = "libjpeg-turbo@3.1"` 都在 Platform Bundle `bundles/platform/fedora43.toml`，产品 / 系列 bundle 不再重复。

已安装项目切换提供者会改变方案绑定（命令行多了 `--dep`），`install` 会要求
`--reinstall` 或 `--reset`；旧树改名备份后按新方案重装。`update` 保持 state 里的线和包，
不会自己换提供者。

## 4. 解析

1. 收集闭包里的依赖槽约束（产品 `LINES`、组件 `PRODUCT_LINES` /
   `PRODUCT_DEP_LINES`、bundle、CLI）；
2. 选提供者，优先级：`CLI / state.bindings > bundle 默认 > 唯一候选`；
3. 兼容性 = 消费者允许的逻辑线 ∩ `PROVIDES[包线][槽]`，为空报错；
4. 每个槽解析出一个节点；同一个包只出现一次。

槽集合由 catalog 段（排除产品段和只有源码的段）和所有 `PROVIDES` 声明的槽组成；
provider 包名本身不是槽。没有同名包的 provider-only 槽也进入这个集合，所以 bundle
默认、`--dep` 和 state 里的选择都会生效；只通过 `needs` 引入、没有
`PRODUCT_DEP_LINES` 约束的槽同样能按唯一候选绑定。

解析时同时持有两条线：

- 包线：源码段的线（`zlib-ng-compat` 的 `2.3`），版本、补丁、构建目录和前缀用它；
- 逻辑线：槽的线（`zlib` 的 `1.3`），组件的 `line` 和消费者约束用它。

补丁数组挂在源码段上：`@2.3` 取这条线的最大补丁，`@2.3.3` 精确取，缺失就报错。

## 5. state（v5）

```json
{
  "version": 5,
  "bindings": {
    "zlib": { "package": "zlib-ng-compat", "line": "2.3" }
  },
  "deps": {
    "zlib": { "package": "zlib-ng-compat", "line": "2.3", "version": "2.3.3", "features": [] }
  }
}
```

- `deps` 的 key 是依赖槽，`package` 才是具体包；
- state 不记源码段：它由 recipe 的 `CATALOG` 决定；
- `bindings` 只记用户显式选择；包名和槽名相同时省略 `package`；
- `components[].line` 是逻辑线（provider 填槽时是 `1.3`，不是 `2.3`）；
- `--lock` 用 `deps` 的 `package` / `line` / `version` 精确查找；
  `deps.<槽>.build_type` 记录实际库形态（shared / static）。
- `state.default_static` 记录静态意向，不进方案指纹。

v3 / v4 state 读取时自动迁移：v3 把 `line` 里的 `zlib-ng-compat@2.3` 拆成
`package: zlib-ng-compat, line: 2.3`，`bindings` 的字符串改成对象；v4 升到 v5，
新增字段按空 / false 兼容。写回就是当前 schema。
包名不变，已发布项目加载后方案、前缀和构建签名都保持一致。

仍然兼容旧 v4：`deps.jpeg.package` 为 `jpeg` 或空时改成 `libjpeg-turbo`；
`bindings.jpeg.package` 只有显式写了 `jpeg` 才改，空值表示默认提供者，迁移后仍为空。
`line` / `version` / `features` 不动。包名改变会让构建目录和 opt 条目从
`opt/jpeg-*` 变成 `opt/libjpeg-turbo-*`：有 `inputs` 的标记按新签名增量重编，
没有 `inputs` 的旧树无法判断，按提示 `--reinstall` 重装一次。

## 6. plan 与路径

```json
{
  "id": "dep:zlib",
  "package": "zlib-ng-compat",
  "line": "2.3",
  "version": "2.3.3",
  "unpack": ".phprt/build/build-php@8.5/zlib-ng-compat/2.3.3",
  "prefix": ".phprt/opt/zlib-ng-compat-2.3.3-<build_id>"
}
```

- 工作区、安装前缀、构建身份按包名：`deps/src/<包>/<stem>-<short8>-<opt8>/src`（按
  `build_id` 与 opt 根隔离）、`opt/<包>-<版本>-<8 位 build_id>`；预览里短 id 显示成
  `<build_id>` 占位，
  真实值在构建时算；
- 下载缓存按源码段：`downloads/zlib-ng/2.3.3.tar.gz`，同一份源码只存一份；
- 共用源码段的两个变体各解压一份，因为 `configure` / `make` 会改源码树；
- 签名里只有 `package != name` 才写 `package=`，上游依赖的签名保持不变；
- 构建参数变化（包括 `--zlib-compat`）进命令签名，切 provider 或改构建方式会重编。

## 7. scheme 与 lock

| 产物 | 内容 | 复现承诺 |
| --- | --- | --- |
| 普通 `scheme` | 根组件 + mode / feature + 用户显式 provider 偏好 | 不承诺 provider，重放按当时 bundle 重新解析 |
| `scheme --lock` | 每个槽 `--dep zlib=zlib-ng-compat@2.3.3` + 产品 / 组件补丁 | 承诺完整复现 |
| `state.json` | 具体节点快照 + 显式 bindings | 下一次解析的 pin 来源 |

`--lock` 重放后 `bindings` 会比原项目多：导出命令把默认线写成了显式参数，install 按
“CLI 显式”记进 bindings。`state.deps`、`plan`、再次导出的 `scheme --lock` 应完全一致。

## 8. 主线补丁检查

补丁检查是 catalog 级操作：`dep:zlib` 的提示、检查和写回都用源码段 `zlib-ng` 和线
`2.3`；包名 `zlib-ng-compat` 只出现在 plan / state / 安装前缀，槽 `zlib` 只出现在
bundle、`needs`、`--dep` 和 state `deps` 的 key。`update` / `install` 会检查 zlib-ng
的上游补丁。上游 zlib 项目用段和包都是 `zlib`、线 `1.3`。provider-only 槽同理：
`dep:jpeg` 的检查用源码段 `libjpeg-turbo` 和包线 `3.1`，不用槽名 `jpeg`。同一个名字
同时是 bundled 组件和依赖槽时只检查一次，dep 节点优先。

## 9. 验收

```bash
cargo run -- audit php@8.5
cargo run -- plan php@7.4 | grep dep:zlib                    # 2.3.3 package zlib-ng-compat
cargo run -- plan php@8.5 | grep dep:zlib                    # 2.3.3 package zlib-ng-compat
cargo run -- plan php@8.5 --dep zlib=1.3                     # 上游 zlib
cargo run -- plan php@8.5 --dep zlib=zlib-ng-compat@2.3      # provider
cargo run -- plan php@8.5 --dep zlib=zlib-ng@2.3             # 报错：源码段名

cargo run -- plan php@8.5 | grep dep:jpeg                    # 3.1.4.1 package libjpeg-turbo
cargo run -- plan php@7.4 --component gd | grep dep:jpeg
cargo run -- plan php@8.5 --dep jpeg=3.1
cargo run -- plan php@8.5 --dep jpeg=libjpeg-turbo@3.1
cargo run -- plan php@8.5 --dep libjpeg-turbo=3.1            # 报错：provider 包

phprt scheme nginx@1.29 --lock                               # --dep zlib=zlib-ng-compat@2.3.3
# 另一目录重放：plan、state.deps、再次导出都一致
```
