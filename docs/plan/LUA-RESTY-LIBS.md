# lua-resty 运行时库的落盘与查找

状态：已实现并验证（方式 2）；按本方案落地，验收见 §5。

本方案处理两件事：`lua-resty-core` / `lua-resty-lrucache` 的 Lua 文件不再写进共享的
LuaJIT 条目；文件落进产品树的 `share/lua/5.1`，并让 nginx 的默认 `package.path`
直接指向这个目录。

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
- 产品安装阶段把 dep 里的 Lua 文件放进产品树 `share/lua/5.1`；
- nginx 的默认 `package.path` 直接包含 `<nginx 安装目录>/share/lua/5.1/?.lua`，
  不需要包装脚本、不需要用户改 conf；
- 不改依赖求解、不改 `build_id` 口径、不改 LuaJIT 共享条目。

非目标：

- 不改版本配对（已单独处理）；
- 不把 LuaJIT 的编译期 `LUA_ROOT` 指向某个产品树：LuaJIT 是跨产品共享 dep，
  一个常量不能对应多个产品安装目录；
- 不改 `lua_package_path` 已有语义：用户写死路径且不用 `;;` 时仍按用户配置覆盖；
- 不提供全局 `LUA_PATH` 注入或链接期改写；
- 不消除 nginx 二进制里 luajit 自己写入的默认路径字符串；本方案在 Lua VM
  初始化时把产品树路径加到 `package.path` 最前面。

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

`src/build.rs` 的 `deploy_libs()` 已经在安装阶段运行：dep 都建完、产品树已存在，
并且拿得到 `dep_builds`、`requests` 和运行时闭包。新增 `deploy_runtime_data()` 做：

- 来源：`deps[(name, actual)].prefix/<dir>`。`actual` 用
  `variant::resolve(requests, name, Some(Shared))`；不区分变体时得到 `None`，
  **不能**跳过；`actual` 是 `Static` 时跳过（和现有 `.so` 规则一致）。
- 目标：`<tree>/<dir>`，相对路径保持不变。
- 递归复制，保留权限和软链；目标目录先清掉再复制，重复安装结果一致。
- 多个 dep 写同一个目标目录时合并；同一相对路径内容不同则报错，错误里写出两个包名，
  内容相同则跳过。
- 处理顺序按 `runtime_deps()` 返回的 `BTreeSet` 名字排序，保证确定性。
- 产品树里已有的目标目录会被当成 phprt 管理的目录清理（文档写明不要手改）。
- 只处理 runtime 闭包里声明了 `runtime_dirs` 的 dep；产品 `self_managed` 的依赖不处理。

### 3.4 清理清单

组件被移除后，Lua 目录也要跟着消失，所以部署需要一个“上次放了什么”的记录：

- 在树里写 `.phprt-files.json`，内容是产品部署过的数据目录列表（JSON 字符串数组）；
- 每次部署先读旧清单，删掉“旧有新无”的目录，再复制当前目录并写新清单；
- 新清单为空时删掉清单文件自身；
- 清单文件本身不属于任何 dep，删产品树时一起消失。

### 3.5 nginx 怎么读到：用 nginx 安装目录常量

`lua-nginx-module` 的 `src/ngx_http_lua_util.c` 中，`ngx_http_lua_new_state()` 在创建主
VM（`parent_vm == NULL`）时初始化 `package.path`。nginx 自己的运行时安装目录是
`cycle->prefix`（编译期 `--prefix={tree}` 写入，运行期跟随 `-p`）；在这段分支开头把

```text
<cycle->prefix>/share/lua/5.1/?.lua;
```

插到 `package.path` 最前面。之后：

- 直接执行 `<tree>/sbin/nginx`，默认就能找到 `<tree>/share/lua/5.1` 里的模块；
- static / dynamic 两种 `lua-nginx-module` 走同一段初始化；
- 用户配置 `lua_package_path "...;;..."` 时，`;;` 回落到包含产品树路径的默认值；
  写死路径且不用 `;;` 时按用户配置覆盖；
- 用 `-p` 换 prefix 时 Lua 搜索路径跟着换。

改动放在 `lua-nginx-module` component 的 `prepare`：用 `perl -0pi` 在源码里插入这段
代码，带 `grep -q 'phprt: lua-resty-core 路径'` 幂等保护。不新增 `bin/nginx` 包装脚本。

LuaJIT 默认 `package.path` 末尾仍带 `/usr/local/share/lua/5.1`（`luaconf.h` 的
`LUA_LROOT`）；本方案只把产品树路径放最前面，保证树内模块优先。彻底去掉宿主回退
是另一个问题。

## 4. 实现时要动的文件

| 文件 | 改动 |
| --- | --- |
| `packages/defs.star` | `dep()` 增加 `runtime_dirs` |
| `src/recipe.rs` | 解析、校验 `runtime_dirs`（`check_relative`） |
| `src/build.rs` | `deploy_runtime_data()`：复制数据目录、冲突检查、写 `.phprt-files.json`、清理旧目录 |
| `packages/dep/lua-resty-core/lua-resty-core.star` / `lua-resty-lrucache.star` | 改 `PREFIX`、加 `artifacts` 和 `runtime_dirs` |
| `packages/components/nginx/lua-nginx-module/lua-nginx-module.star` | `prepare` 用 `cycle->prefix` 把 `share/lua/5.1/?.lua` 加进默认 `package.path` |
| `docs/design/CONTRACT.md` / `PRODUCT.md` / `DEP-STORE.md` | 字段、部署清单和运行时数据规则 |
| `docs/manual/NGINX.md` / `USER.md` / `RECIPES.md` / `ADD-RECIPE.md` | 目录位置、默认查找路径、dep 字段 |

## 5. 验收

1. `install nginx@1.31 --component lua-nginx-module`：树里
   `share/lua/5.1/{resty,ngx}` 共 37 个 `.lua`；`lua-resty-core` / `lua-resty-lrucache`
   自己的 opt 前缀里也有这些文件，`artifacts` 不再是空。
2. 把 `.phprt/opt/luajit-*` 临时挪走，直接启动 `<tree>/sbin/nginx`，`/lua` 返回
   `lua-ok`；改 `-p` 到新位置（内容复制过去）也返回 `lua-ok`。
3. 用户 conf 写 `lua_package_path "...;;"` 时能回落到产品树路径；写死路径不用 `;;` 时
   按用户配置。
4. 同一产品连装两次，文件一致；删树重装，文件恢复；`remove lua-nginx-module` 后
   `share/lua/5.1` 和 `.phprt-files.json` 消失。
5. 冲突 fixture：两个 dep 声明同一路径、文件内容不同 → 部署报错，指出两个包。
6. `cargo fmt` / `cargo test --workspace` / `cargo clippy -D warnings` / `cargo build --release`。
7. 验证脚本和结论落到 `tests/ci/history/<时间戳>-lua-resty-deploy/`。

## 6. 落地后同步文档

- `manual/NGINX.md`：默认 `package.path` 包含产品树 `share/lua/5.1`，直接调
  `sbin/nginx` 即可；自定义 `lua_package_path` 的 `;;` 写法；`share/lua/5.1` 由
  phprt 维护。
- `manual/USER.md`：安装树里的 `share/lua/5.1` 和 `.phprt-files.json`。
- `design/CONTRACT.md`：`dep()` 的 `runtime_dirs` 字段和部署语义。
- `design/DEP-STORE.md`：数据目录不进 `build_id`、部署清单和清理。
- `design/ADD-RECIPE.md`：新增 dep 时的数据目录示例。
