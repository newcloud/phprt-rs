# 依赖提供者（provider）

状态：已实现。recipe 字段与校验见 [CONTRACT.md](CONTRACT.md) §4.1，本文件说明整体
模型和数据形状。

## 1. 三个身份

| 身份 | 例子 | 用途 |
| --- | --- | --- |
| 源码段 | `zlib-ng` | catalog.toml 的段、补丁数组、下载缓存 |
| 具体包 | `zlib-ng-compat` | recipe 文件名、构建目录、安装前缀、构建签名 |
| 依赖槽（虚拟名） | `zlib` | `needs`、`dep:`、state `deps` 的 key、命令行 `--dep` 左边 |

- 包名 = recipe 文件名；源码段默认等于包名，写了 `CATALOG` 才指向别的段。
- 普通依赖的包名、源码段、槽名三者相同（`openssl`）。
- provider 是包名和槽名不同的 dep recipe，用 `PROVIDES` 声明自己能填哪个槽。
- 一个源码段可以被多个包共用（如 native 和 compat），补丁只写一处。
- 一个 provider 只填一个槽；不允许链式 provider。
- compat 是 compat 包唯一的构建方式（`--zlib-compat`），不暴露成 feature 或变体。

## 2. recipe

```python
# recipes/dep/zlib-ng-compat.star
CATALOG = "zlib-ng"                    # 版本和下载地址来自 [zlib-ng] 段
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
        configure=["./configure", "--zlib-compat", "--prefix={prefix}"],
        make=["make", "make install"],
        artifacts=["lib/libz.so"],
    )
```

- `CATALOG` 的值必须是 catalog 里存在的段（默认等于包名）。
- 版本、url、sha256 由 loader 按 `CATALOG` 段和绑定线注入 `self`；recipe 不写版本号。
- `PROVIDES` 的 key 必须是该段里的线（这里是 `2.3`）；内层恰好一个依赖槽。

## 3. 写法

```toml
[deps]
zlib = "zlib-ng-compat@2.3"   # 槽 zlib，包 zlib-ng-compat，源码线 2.3
```

```bash
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3.3   # 精确补丁
phprt install php@8.5 --dep zlib=1.3                    # 省略包名 = 默认提供者
```

省略包名时用同名包；没有同名包时要求只有一个候选包。候选多于一个时报错，要求写成
`包@线`。源码段名不是包，provider 包也不能直接当槽选择：

```text
--dep zlib=zlib-ng@2.3        → 「zlib-ng」是源码段名，不是包；填 zlib 请用 zlib-ng-compat
--dep zlib-ng-compat=2.3      → provider 包不能直接选择；请用 --dep zlib=zlib-ng-compat@<线>
--dep zlib=openssl@3.5        → openssl 的线 3.5 没有声明能填 zlib（PROVIDES）
```

PHP 7.4–8.6、nginx 1.29–1.31 的 bundle 默认写 `zlib = "zlib-ng-compat@2.3"`。

已安装项目切换提供者会改变方案绑定（命令行多了 `--dep`），`install` 会要求
`--reinstall` 或 `--reset`；旧树改名备份后按新方案重装。`update` 保持 state 里的线和包，
不会自己换提供者。

## 4. 解析

1. 收集闭包里的依赖槽约束（产品 `LINES`、组件 `PRODUCT_LINES` /
   `PRODUCT_DEP_LINES`、bundle、CLI）；
2. 选提供者，优先级：`CLI / state.bindings > bundle 默认 > 唯一候选`；
3. 兼容性 = 消费者允许的逻辑线 ∩ `PROVIDES[包线][槽]`，为空报错；
4. 每个槽解析出一个节点；同一个包只出现一次。

解析时同时持有两条线：

- 包线：源码段的线（`zlib-ng-compat` 的 `2.3`），版本、补丁、构建目录和前缀用它；
- 逻辑线：槽的线（`zlib` 的 `1.3`），组件的 `line` 和消费者约束用它。

补丁数组挂在源码段上：`@2.3` 取这条线的最大补丁，`@2.3.3` 精确取，缺失就报错。

## 5. state（v4）

```json
{
  "version": 4,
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
- `--lock` 用 `deps` 的 `package` / `line` / `version` 精确查找。

v3 state 读取时自动迁移：`line` 里的 `zlib-ng-compat@2.3` 拆成
`package: zlib-ng-compat, line: 2.3`，`bindings` 的字符串改成对象。写回就是 v4。
包名不变，已发布项目加载后方案、前缀和构建签名都保持一致。

## 6. plan 与路径

```json
{
  "id": "dep:zlib",
  "package": "zlib-ng-compat",
  "line": "2.3",
  "version": "2.3.3",
  "unpack": ".phprt/build/build-php@8.5/zlib-ng-compat/2.3.3",
  "prefix": ".phprt/php-8.5.13/deps/zlib-ng-compat-2.3.3"
}
```

- 构建目录、安装前缀、构建签名按包名：`build-<产品>@<系列>/<包>/<stem>`、
  `deps/<包>-<版本>`；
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
的上游补丁。上游 zlib 项目用段和包都是 `zlib`、线 `1.3`。同一个名字同时是 bundled
组件和依赖槽时只检查一次，dep 节点优先。

## 9. 验收

```bash
cargo run -- audit php@8.5
cargo run -- plan php@7.4 | grep dep:zlib                    # 2.3.3 package zlib-ng-compat
cargo run -- plan php@8.5 | grep dep:zlib                    # 2.3.3 package zlib-ng-compat
cargo run -- plan php@8.5 --dep zlib=1.3                     # 上游 zlib
cargo run -- plan php@8.5 --dep zlib=zlib-ng-compat@2.3      # provider
cargo run -- plan php@8.5 --dep zlib=zlib-ng@2.3             # 报错：源码段名

phprt scheme nginx@1.29 --lock                               # --dep zlib=zlib-ng-compat@2.3.3
# 另一目录重放：plan、state.deps、再次导出都一致
```
