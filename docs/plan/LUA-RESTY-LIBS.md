# lua-resty 运行时库的落盘与查找

状态：方案，未实现；当前不处理，仅记录问题与后续方案。

本方案只处理一件事：`lua-resty-core` / `lua-resty-lrucache` 的 Lua 文件现在写进了
共享的 LuaJIT 条目，产品树里没有；要把它们放进产品树，并让 nginx 能读到。

版本配对（`lua-resty-core 0.1.32` 只接受 `lua-nginx-module 0.10.29`）是另一个问题，
已经在 catalog 和 recipe 里钉住，不在本方案范围。

## 1. 现状

两个 dep recipe 的安装命令把文件写进另一个依赖的前缀：

```python
# packages/dep/lua-resty-core/lua-resty-core.star
# packages/dep/lua-resty-lrucache/lua-resty-lrucache.star
make install PREFIX={dep:luajit} LUA_LIB_DIR={dep:luajit}/share/lua/5.1
```

实测结果：

| 检查 | 结果 |
| --- | --- |
| 文件实际位置 | `.phprt/opt/luajit-<build_id>/share/lua/5.1/{resty,ngx}/`，共 37 个 `.lua` |
| dep 自己的前缀 | `.phprt/opt/lua-resty-core-<build_id>/` 里只有 `build.json` |
| `build.json` 的 `artifacts` | `[]`，就绪检查看不到任何产物 |
| 产品树里的 Lua | `.phprt/nginx-1.31.10` 下 0 个 `.lua` |
| nginx 的默认 `package.path` | 编译期写死 `.phprt/opt/luajit-<build_id>/share/lua/5.1/?.lua` |

三个后果：

1. **产品树不自包含**：`opt` 目录删掉或换台机器，`require "resty.core"` 直接失败。
   `lua-nginx-module` 在 master 进程初始化 Lua VM 时就会 `require "resty.core"`，
   失败时 nginx 起不来。
2. **破坏共享条目的不可变约定**：`lua-resty-core` 和 `lua-resty-lrucache` 都往
   `luajit` 的前缀里写文件，`luajit` 的 `build.json` 不再描述该目录的全部内容。
   而且 `lua-resty-core` 的 `artifacts` 是空的，`opt_entry_ready()` 只看自己的
   `build.json` 和产物：手工删掉 `opt/luajit-*` 再装，`luajit` 用同名重建、
   `lua-resty-core` 仍判“已就绪”，`make install` 不会再跑，Lua 文件不会补回来。
3. **同一份 resty 被所有产品共用**：多个 nginx 系列共用一个 `luajit` 条目，
   目录里只能有一份 `resty.core`；版本稍有差异就互相覆盖。

## 2. 目标与非目标

目标：

- dep 只写自己的前缀，条目自包含；
- 产品安装阶段把 dep 里的 Lua 文件放进产品树；
- nginx 不依赖构建机的 `opt` 路径也能加载 `resty.core`；
- 不改依赖求解、不改 `build_id` 口径、不引入上游补丁机制。

非目标：

- 不改版本配对（已单独处理）；
- 不把 LuaJIT 改成产品自管依赖（属于 [DEPENDENCY-LAYOUT.md](../history/completed/DEPENDENCY-LAYOUT.md) 的范围）；
- 不消除 nginx 二进制里 luajit 编译期写入的 `opt` 路径字符串（见第 5 节）；
- 不提供全局 `LUA_PATH` 注入或链接期改写。

## 3. 设计

### 3.1 dep 只写自己的前缀

两个 dep Package 的 recipe 改成：

```python
make install PREFIX={prefix} LUA_LIB_DIR={prefix}/share/lua/5.1
```

并声明产物：

```python
artifacts = ["share/lua/5.1"]
```

`path_exists()` 对目录用 `Path::exists()`，目录存在即通过。这样
`lua-resty-core` / `lua-resty-lrucache` 的条目里就有实际内容，删条目重装能补回来。

### 3.2 dep 声明运行时数据目录

`dep()` 新增字段：

```python
dep(
    ...,
    runtime_dirs = ["share/lua/5.1"],
    ...
)
```

规则：

- 相对路径，不能以 `/` 开头、不能含 `..`；复用 `check_relative()` 的口径。
- 只影响部署，不影响编译命令，**不进 `build_id`**；改这个字段不触发重编。
- 和 `artifacts` 分工：`artifacts` 管“构建是否完整”，`runtime_dirs` 管“安装时搬哪些目录”。
- 不区分变体的 dep 也要参与部署（`lua-resty-*` 就是这种，没有 `.so`）。

### 3.3 安装阶段复制

`src/build.rs` 的 `deploy_libs()` 已经在这个阶段运行：dep 都建完、产品树已存在，
并且拿得到 `dep_builds`、`requests` 和运行时闭包。扩展它（或拆出
`deploy_runtime_data()`），不要用 `post_install`：`post_install` 拿不到 dep 前缀映射，
动作类型也只有四种。

复制规则：

- 来源：`deps[(name, actual)].prefix/<dir>`。`actual` 用
  `variant::resolve(requests, name, Some(Shared))`；无变体 dep 得到 `None`，
  这时**不能**跳过（现有 `.so` 逻辑会跳过，那是只对 `shared` 的规则）。
- 目标：`<tree>/<dir>`，相对路径保持不变。
- 递归复制，保留权限和软链；先删目标目录再复制，重复安装结果一致。
- 多个 dep 写同一个目标目录时合并；同一相对路径内容不同则报错，错误里写出两个包名，
  内容相同则跳过。
- 处理顺序按 `runtime_deps()` 返回的 `BTreeSet` 名字排序，保证确定性。
- 只处理声明了 `runtime_dirs` 的 dep；static 变体不参与（和现有 `.so` 规则一致）。

`lua-resty-core` 和 `lua-resty-lrucache` 都会写 `resty/`：前者是
`resty/core.lua`、`resty/core/*`，后者是 `resty/lrucache.lua`、`resty/lrucache/*`，
没有同名文件，合并即可。

### 3.4 清理清单

组件被移除后，Lua 目录也要跟着消失，所以部署需要一个“上次放了什么”的记录：

- 在树里写 `.phprt-files.json`，内容是本产品部署过的数据目录列表；
- 每次部署先读旧清单，删掉“旧有新无”的目录，再写新清单；
- 清单文件本身不属于任何 dep，删产品树时一起消失。

### 3.5 nginx 怎么读到

`package.path` 来自 libluajit 的编译期 `LUA_ROOT`，不改 luajit 就消不掉；必须给 nginx
一个运行期路径。三种做法：

| 做法 | 实现 | 代价 |
| --- | --- | --- |
| 配置指令 | conf 里写 `lua_package_path "$prefix/share/lua/5.1/?.lua;;";` | ngx_lua 会展开 `$prefix`（`ngx_http_lua_set_path`），`;;` 回落到 LuaJIT 默认路径；但用户重写 conf 时要自己保留 |
| 包装脚本 | `<tree>/bin/nginx` 设置 `LUA_PATH` 后 exec `sbin/nginx` | 不改用户 conf；需要给 `write_file` 加 `mode` |
| 上游补丁 | 在 ngx_lua 初始化时拼 `package.path` | 零配置，但仓库没有 patch 机制 |

推荐包装脚本：

- `post_install` 的 `write_file` 增加可选参数 `mode`（`write_file(path, content, mode = "0755")`），
  写在 `<tree>/bin/nginx`；
- 内容按脚本自身位置定位，不用绝对路径：

```sh
#!/bin/sh
self=$0
while [ -L "$self" ]; do
    link=$(readlink "$self")
    case $link in
        /*) self=$link ;;
        *) self=$(dirname "$self")/$link ;;
    esac
done
here=$(CDPATH= cd -- "$(dirname -- "$self")" && pwd)
LUA_PATH="$here/../share/lua/5.1/?.lua;;" exec "$here/../sbin/nginx" "$@"
```

已验证：`resty.core` 只在 master 进程初始化 Lua VM 时 require，worker 继承该 VM，
所以只要启动 nginx 的进程带 `LUA_PATH` 就够，不需要 nginx 的 `env` 指令。

直接调用 `.phprt/nginx-*/sbin/nginx` 的用户，按手册在 conf 里加
`lua_package_path`。两种入口都能用，写进 [NGINX.md](../manual/NGINX.md)。

### 3.6 和现有部署的关系

- `lib/phprt` 的 `.so` 复制、rpath、静态库清理都不动；数据复制是新增的一段。
- 不生成 rpath，不改 ELF，不改变静态 / 共享判定。
- 树里已有的 `share/` 目录如果被用户放过自己的文件，会被当成 phprt 管理的目录清理；
  文档要写明 `share/lua/5.1` 由 phprt 维护，不要手改。

## 4. 实现时要动的文件

| 文件 | 改动 |
| --- | --- |
| `packages/defs.star` | `dep()` 增加 `runtime_dirs` |
| `src/recipe.rs` | 解析、校验 `runtime_dirs`（`check_relative`） |
| `src/build.rs` | 部署阶段复制数据目录、写 `.phprt-files.json`、清理旧目录 |
| `packages/dep/lua-resty-core/lua-resty-core.star` / `packages/dep/lua-resty-lrucache/lua-resty-lrucache.star` | 改 `PREFIX`、加 `artifacts` 和 `runtime_dirs` |
| `packages/product/nginx/_profile.star` | `post_install` 写 `bin/nginx` 包装脚本 |
| `src/actions.rs` | `write_file` 增加 `mode` |
| `docs/design/CONTRACT.md` / `PRODUCT.md` / `DEP-STORE.md` | 字段和部署规则 |
| `docs/manual/NGINX.md` / `USER.md` / `RECIPES.md` / `ADD-RECIPE.md` | 入口、树结构、dep 字段 |

## 5. 验收

1. `install nginx@1.31 --component lua-nginx-module`：树里
   `share/lua/5.1/{resty,ngx}` 共 37 个 `.lua`；`lua-resty-core` 自己的 opt 前缀里
   也有这些文件，`artifacts` 不再是空。
2. 把 `.phprt/opt/luajit-*` 临时挪走，`<tree>/bin/nginx` 启动，`/lua` 返回
   `lua-ok`；只走 `sbin/nginx` + conf 的 `lua_package_path` 也能通过。
3. 同一产品连装两次，文件一致；删树重装，文件恢复；`remove lua-nginx-module` 后
   目录消失。
4. 冲突 fixture：两个 dep 声明同一路径、文件内容不同 → 部署报错，指出两个包。
5. `cargo fmt` / `cargo test --workspace` / `cargo clippy -D warnings` /
   `cargo build --release`。
6. 验证脚本和结论落到 `tests/ci/history/<时间戳>-lua-resty-deploy/`。

注意：`strings sbin/nginx` 里仍会有 `opt/luajit-<build_id>/share/lua/5.1` 字符串，
那是 luajit 编译期写进去的。本方案判断成功不靠这个字符串，而靠“隐藏 `opt` 目录后
仍能启动并执行 Lua”。

## 6. 落地后同步文档

- `manual/NGINX.md`：推荐入口 `bin/nginx`，直接调 `sbin/nginx` 时的
  `lua_package_path` 写法，`share/lua/5.1` 由 phprt 维护。
- `manual/USER.md`：安装树里新增的 `bin/nginx` 和 `share/lua/5.1`。
- `design/CONTRACT.md`：`dep()` 的 `runtime_dirs` 字段和部署语义。
- `design/PRODUCT.md`：`post_install` 的 `write_file` 的 `mode`。
- `design/DEP-STORE.md`：数据目录不进 `build_id`、部署清单和清理。
- `design/ADD-RECIPE.md`：新增 dep 时的数据目录示例。
