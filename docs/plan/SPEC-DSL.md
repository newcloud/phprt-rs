# PHPRT Spec DSL 与 Bundle 配置设计

状态：方案，未实现。这里保留的是早期的 `--spec` / `--dep-spec` DSL 草案；现行实现用
`--component` / `--dep`，见 [CLI.md](../manual/USER.md)。落地前以代码实际行为为准。

## 1. 设计目标

PHPRT 使用统一的 Spec DSL 描述产品构建配置，使 Bundle、CLI 和 Scheme Export 使用相同的语法与语义。

配置分为三个层次：

1. **Bundle Baseline**：定义扩展和依赖的默认版本线、Provider 选择及 Provider Feature。
2. **Default Spec**：定义默认安装的扩展，以及扩展自身的 Feature、依赖要求和构建属性。
3. **CLI Override**：用户通过 CLI 修改默认配置。

核心规则：

- `--spec`：完整替换 Bundle 的默认 Spec。
- `--dep-spec`：以 Bundle 的 `[deps]` 为基准，按 Slot 合并修改。
- `--sapi`：覆盖 Bundle 的默认 SAPI。
- `--thread-safety`：覆盖 Bundle 的默认线程安全模式。
- `scheme export`：导出主版本线配置。
- `scheme export --lock`：导出实际解析得到的精确补丁版本。

扩展版本基准、依赖版本基准与默认安装 Spec 是三个独立概念，不能因为用户指定 `--spec` 而丢失版本基准。

---

## 2. Spec DSL

### 2.1 扩展版本

使用 `@` 指定扩展版本：

```bash
openssl@6.2
swoole@6.2
```

未指定版本时，使用 Bundle 中的扩展版本基准；Bundle 未定义时，由 Catalog 的版本选择规则处理。

### 2.2 扩展 Feature

使用 `+` 和 `~`：

```bash
openssl+argon2
gd+jpeg+webp+freetype
openssl~legacy
```

- `+feature`：启用扩展自身的 Feature。
- `~feature`：禁用扩展自身的 Feature。
- 扩展 Feature 不等同于依赖库 Feature。

### 2.3 扩展依赖约束

使用 `^` 表达扩展对依赖 Slot 的要求，使用 `[]` 表达依赖 Feature：

```bash
openssl^openssl[ssl]
curl^libcurl[ssl]
zip^libzip[encryption]
```

例如：

```bash
openssl^openssl[ssl]
```

其中：

- 第一个 `openssl` 是 PHP 扩展。
- `^openssl` 是依赖 Slot。
- `[ssl]` 是该依赖需要的功能。

扩展名和依赖 Slot 即使同名，也通过语法上下文区分。

多个依赖约束：

```bash
gd^libpng^jpeg[simd]
```

### 2.4 扩展构建属性

使用 `:key=value`：

```bash
ffi:mode=shared
ffi:mode=static
```

- `shared`：构建为独立动态扩展。
- `static`：静态编译进 PHP。
- 不指定：使用 Recipe 定义的默认模式。

组合示例：

```bash
--spec 'openssl@6.2+argon2 curl^libcurl[ssl] gd+jpeg+webp+freetype zip^libzip[encryption] ffi:mode=shared'
```

`mode` 是扩展构建属性，不是 Feature。

---

## 3. Dependency Spec DSL

通过 `--dep-spec` 描述依赖 Slot 的版本、Provider 和 Provider Feature。

### 3.1 指定依赖版本线

```bash
--dep-spec 'openssl@3.5'
```

表示选择 `openssl` Slot 的 3.5 版本线。

### 3.2 指定 Provider

```bash
--dep-spec 'zlib=package:zlib-ng-compat@2.3'
```

表示：

- `zlib`：依赖 Slot。
- `package:zlib-ng-compat`：指定 Provider。
- `@2.3`：Provider 版本线。

### 3.3 指定 Provider Feature

Provider Feature 使用 `+feature`，与普通依赖 Spec 保持一致：

```bash
--dep-spec 'zlib=package:zlib-ng-compat@2.3+native-instructions'
```

多个 Feature：

```bash
--dep-spec 'zlib=package:zlib-ng-compat@2.3+native-instructions+zstd'
```

这里的 Feature 属于 Provider，而不是 Slot 本身。

解析时必须将 Feature 传递到 Provider 的构建配置，不能只保留 Provider 名称和版本而丢失 Feature。

### 3.4 组合依赖配置

```bash
--dep-spec 'openssl@3.5 zlib=package:zlib-ng-compat@2.3+native-instructions'
```

语法结构：

```text
<slot>@<version-line>

<slot>=package:<provider>@<version-line>+<provider-feature>
```

---

## 4. Bundle TOML 配置

Bundle 分为三个主要职责：

- 顶层扩展键：扩展版本基准。
- `[deps]`：依赖 Slot 的版本基准、Provider 和 Provider Feature。
- `[default-spec]`：默认安装 Spec。

示例：

```toml
product = "php"

# --------------------------------------------------
# Extension version baseline
# 只定义扩展版本线，不决定是否安装。
# --------------------------------------------------

swoole = "6.2"
xdebug = "3.5"
redis = "6.3"
apcu = "5.1"
igbinary = "3.2"
msgpack = "3.0"
protobuf = "5.36"
yaml = "2.3"
memcached = "3.4"
imagick = "3.8"
ssh2 = "1.5"
amqp = "2.2"
rdkafka = "6.0"

# --------------------------------------------------
# Dependency baseline
# 定义依赖 Slot 的版本线和 Provider 配置。
# --------------------------------------------------

[deps]
openssl = "3.5"
libcurl = "8.23"
libxml2 = "2.15"
zlib = "package:zlib-ng-compat@2.3+native-instructions"
libpng = "1.6"
jpeg = "3.1"
webp = "1.6"
aom = "3.12"
avif = "1.3"
freetype = "2.13"
libyaml = "0.2"
libmemcached = "1.1"
imagemagick = "7.1"
libssh2 = "1.11"
rabbitmq-c = "0.18"
librdkafka = "2.16"
libffi = "3.8"
icu = "77.1"

# --------------------------------------------------
# Default install spec
# 定义默认安装的扩展及其配置。
# --------------------------------------------------

[default-spec]
spec = """
openssl+argon2
curl^libcurl[ssl]
libxml
opcache
zlib
sqlite3^sqlite[column_metadata]
pdo_sqlite^sqlite[column_metadata]
mysqli
pdo_mysql
mbstring
zip^libzip[encryption]
sodium
gettext
pcntl
sockets
shmop
sysvmsg
sysvsem
sysvshm
ffi:mode=shared
"""

# --------------------------------------------------
# Product defaults
# --------------------------------------------------

[sapi]
default = ["cli"]

[thread_safety]
default = "nts"

# --------------------------------------------------
# Component presets
# 供 ext add 使用，不决定默认安装集合。
# --------------------------------------------------

[component_presets]
openssl = "openssl+argon2"
curl = "curl^libcurl[ssl]"
gd = "gd+jpeg+webp+freetype"
zip = "zip^libzip[encryption]"
sqlite3 = "sqlite3^sqlite[column_metadata]"
pdo_sqlite = "pdo_sqlite^sqlite[column_metadata]"
```

### 4.1 扩展版本基准

顶层扩展键只定义版本线。

例如：

```toml
swoole = "6.2"
xdebug = "3.5"
redis = "6.3"
```

这些定义不代表默认安装这些扩展。

当扩展被选中时，才使用对应的版本基准。

### 4.2 依赖版本基准

`[deps]` 定义依赖 Slot 的默认配置。

例如：

```toml
[deps]
openssl = "3.5"
zlib = "package:zlib-ng-compat@2.3+native-instructions"
```

Provider 替换和 Provider Feature 都属于依赖基准的一部分。

### 4.3 Default Spec

`[default-spec]` 只定义默认安装的组件及其配置。

```toml
[default-spec]
spec = """
openssl+argon2
curl^libcurl[ssl]
zip^libzip[encryption]
ffi:mode=shared
"""
```

没有指定 `--spec` 时使用它。

指定 `--spec` 时完整替换它。

### 4.4 Component Presets

`[component_presets]` 用于保留 `ext add` 的默认配置能力。

例如：

```toml
[component_presets]
gd = "gd+jpeg+webp+freetype"
```

执行 `ext add gd` 时，可以读取该配置。

Preset 不决定默认安装集合，也不应与 `[default-spec]` 混淆。

Bundle、CLI 和 Component Preset 应使用同一个 Spec Parser。

---

## 5. Install CLI 合并规则

### 5.1 默认安装

```bash
phprt install --product php@8.5
```

没有指定 `--spec` 时：

| 配置 | 来源 |
|---|---|
| 扩展选择和配置 | Bundle `[default-spec]` |
| 扩展版本基准 | Bundle 顶层扩展键 |
| 依赖版本基准 | Bundle `[deps]` |
| SAPI | Bundle `[sapi].default` |
| Thread Safety | Bundle `[thread_safety].default` |

### 5.2 指定 `--spec`

```bash
phprt install --product php@8.5 \
  --spec 'openssl+argon2 gd+jpeg+webp+freetype ffi:mode=shared'
```

规则：

- 用户 Spec 完整替换 Bundle 默认 Spec。
- 不再加载默认安装扩展集合。
- 扩展版本基准仍然来自 Bundle。
- 依赖版本基准仍然来自 Bundle `[deps]`。
- SAPI 和 Thread Safety 仍然使用 Bundle 默认值，除非用户显式覆盖。

`--spec` 只改变扩展选择及其配置，不清空 Bundle 的版本基准。

### 5.3 指定 `--dep-spec`

```bash
phprt install --product php@8.5 \
  --dep-spec 'openssl@3.5 zlib=package:zlib-ng-compat@2.3+native-instructions'
```

`--dep-spec` 是对 Bundle `[deps]` 的增量修改，而不是整体替换。

例如，Bundle：

```toml
[deps]
openssl = "3.5"
libcurl = "8.23"
zlib = "package:zlib-ng-compat@2.3+native-instructions"
libpng = "1.6"
```

用户指定：

```bash
--dep-spec 'zlib=package:zlib@1.3'
```

合并结果：

```toml
[deps]
openssl = "3.5"
libcurl = "8.23"
zlib = "package:zlib@1.3"
libpng = "1.6"
```

规则：

- 按 Slot 合并。
- 用户显式指定的 Slot 覆盖 Bundle 对应配置。
- 未指定的 Slot 保留 Bundle 配置。
- Provider、版本线和 Provider Feature 作为一个完整配置单元处理，不能丢失 Feature。

### 5.4 指定 SAPI 和线程模型

```bash
phprt install --product php@8.5 \
  --sapi cli,fpm \
  --thread-safety zts
```

用户指定值覆盖 Bundle 默认值。

完整示例：

```bash
phprt install --product php@8.5 \
  --spec 'openssl+argon2 curl^libcurl[ssl] ffi:mode=shared' \
  --dep-spec 'zlib=package:zlib-ng-compat@2.3+native-instructions' \
  --sapi cli,fpm \
  --thread-safety nts
```

---

## 6. Scheme Export

`scheme export` 导出当前产品的完整构建配置：

1. Product
2. `--spec`
3. `--dep-spec`
4. `--sapi`
5. `--thread-safety`

两种模式只在版本精度上不同。

### 6.1 不加 `--lock`

```bash
phprt scheme export
```

导出主版本线：

```bash
phprt install --product php@8.5 \
  --spec 'openssl@6.2+argon2 curl^libcurl[ssl] zip^libzip[encryption] ffi:mode=shared' \
  --dep-spec 'openssl@3.5 zlib=package:zlib-ng-compat@2.3+native-instructions libcurl@8.23 libzip@1.22' \
  --sapi cli,fpm \
  --thread-safety nts
```

保留：

- 产品版本线。
- 扩展版本线。
- 依赖版本线和 Provider。
- Provider Feature。
- 扩展 Feature。
- 依赖 Feature。
- 扩展构建属性。
- SAPI。
- Thread Safety。

### 6.2 加 `--lock`

```bash
phprt scheme export --lock
```

导出实际解析结果中的精确补丁版本：

```bash
phprt install --product php@8.5 \
  --spec 'openssl@6.2.1+argon2 curl@8.5.0^libcurl[ssl] zip@1.22.0^libzip[encryption] ffi:mode=shared' \
  --dep-spec 'openssl@3.5.2 zlib=package:zlib-ng-compat@2.3.3+native-instructions libcurl@8.23.0 libzip@1.22.0' \
  --sapi cli,fpm \
  --thread-safety nts
```

以上补丁版本仅用于说明格式，实际导出必须使用当前解析和 Lock 中的真实版本。

`--lock` 只改变版本精度，不改变其他配置语义。

如果没有实际 Lock 结果，不得自行推算补丁版本并声称导出结果可复现。

---

## 7. 配置优先级总结

| 配置项 | Bundle 默认来源 | CLI 参数 | 行为 |
|---|---|---|---|
| Product | 无 | `--product` | 指定产品 |
| 扩展选择 | `[default-spec]` | `--spec` | 完整替换 |
| 扩展版本基准 | Bundle 顶层键 | `--spec` 中的 `@` | 指定扩展版本约束 |
| 依赖版本基准 | `[deps]` | `--dep-spec` | 按 Slot 合并覆盖 |
| SAPI | `[sapi].default` | `--sapi` | 完整覆盖 |
| Thread Safety | `[thread_safety].default` | `--thread-safety` | 覆盖 |

---

## 8. 实现要求

### 8.1 统一 Spec Parser

Bundle、CLI 和 Component Preset 都使用同一套 Spec Parser。

避免出现：

- Bundle 使用一套语法。
- CLI 使用另一套语法。
- Scheme Export 又生成第三套语法。

### 8.2 统一内部配置模型

所有输入都应该解析到统一的内部配置模型：

```text
Bundle
  ├── Extension Baseline
  ├── Dependency Baseline
  ├── Default Spec
  ├── SAPI Default
  └── Thread Safety Default

CLI
  ├── --spec
  ├── --dep-spec
  ├── --sapi
  └── --thread-safety

              |
              v

      Final Product Configuration
              |
              v

        Resolver / Lock
              |
              v

         Scheme Export
```

### 8.3 保留配置归属

解析结果必须区分：

- 扩展自身 Feature。
- 扩展构建属性。
- 扩展对依赖 Slot 的要求。
- 依赖 Slot 的版本约束。
- Provider 选择。
- Provider 自身 Feature。

特别是：

```bash
zlib=package:zlib-ng-compat@2.3+native-instructions
```

不能在解析时把 `native-instructions` 错误归到 Slot，也不能在 Provider 解析过程中丢失。

### 8.4 Scheme Export 必须语义等价

将当前最终配置导出为命令后，再次执行该命令，应得到相同的构建意图。

普通导出保留主版本线；`--lock` 导出实际锁定的补丁版本。

---

## 9. 最终设计原则

1. 扩展版本基准与默认安装 Spec 分离。
2. 依赖版本基准与默认安装 Spec 分离。
3. `[default-spec]` 只有一个默认 Spec 配置，不引入额外的 `default-spec-dep`。
4. `--spec` 替换默认 Spec。
5. `--dep-spec` 修改 Bundle 依赖基准，而不是替换。
6. Provider Feature 必须能够通过 `--dep-spec` 和 Bundle 配置传递。
7. `--sapi` 和 `--thread-safety` 属于完整 Scheme 配置。
8. Scheme Export 普通模式导出主版本线，`--lock` 导出实际补丁版本。
9. 所有入口共用统一 Spec Parser、配置模型和序列化逻辑。



## state.json中不保存 spec dep-spec,由scheme中写一个转换。

{
  "schema": 3,
  "product": {
    "name": "php",
    "version": "8.5"
  },
  "scheme": {
    "components": {
      "openssl": {
        "version": "6.2",
        "features": ["argon2"]
      },
      "curl": {
        "dependencies": {
          "libcurl": {
            "features": ["ssl"]
          }
        }
      },
      "ffi": {
        "properties": {
          "mode": "shared"
        }
      }
    },
    "dependencies": {
      "openssl": {
        "version": "3.5"
      },
      "zlib": {
        "provider": "zlib-ng-compat",
        "version": "2.3",
        "features": ["native-instructions"]
      }
    },
    "sapi": ["cli", "fpm"],
    "thread_safety": "nts"
  }
}
