2026-12-09 LuaJIT 的 script 清理

扩展：nginx 的 lua-nginx-module（依赖 luajit）。
方式：`recipes/dep/luajit.star` 的 `script(clean = [])` 改成 `clean = ["make clean"]`；
删掉当前 luajit / lua-resty-core / lua-resty-lrucache 的 opt 前缀和 luajit 源码目录的
`.phprt-sig`，强制走一次参数变化的清理路径，然后重装 nginx@1.31。

原因：LuaJIT 把 `PREFIX` 编进 `LUA_ROOT`，但 Makefile 不把编译参数当依赖。共享源码
目录 `build/deps/src/luajit/<版本>` 里留着上次的 `.o` 时，`make install` 会直接复用
旧的 `libluajit.a`：新的 opt 目录 `luajit-bd123fa9` 里装的是带 `luajit-8fd3c96f` 路径
的库，nginx 的 `package.path` 仍指向旧目录。autoconf 依赖靠 flow 固定的
`make distclean` 清理，cmake 依赖靠删除独立 build 目录清理；`script` 的 clean 必须
recipe 显式写，luajit 之前写的是 `[]`。

结果：
- 重装日志里有 `$ make clean`，随后重新编译；
- 新 `libluajit-5.1.a` 和 `sbin/nginx` 里的路径是当前目录
  `.phprt/opt/luajit-bd123fa9/share/lua/5.1/?.lua`；
- 当前目录里有 `resty/core.lua`，启动后 `/lua` 返回 `lua-ok 10029`。

说明：
- 只删了当前 build_id 对应的三个前缀；旧的 `luajit-8fd3c96f` 保留，nginx@1.30 的树
  还在用它，没重装。
- 这次重编用本机默认的 mold（和上次一致）。
- 顺带确认了 plan 里说的 `opt_entry_ready()` 盲区：删掉 luajit 前缀但保留
  lua-resty-core 的条目时，resty 不会重装；脚本里把两者一起删掉才能恢复。

没测：
- shared 变体在换 prefix 后的清理（LuaJIT 两种形态共用一个源码目录，理论上同样走
  sig 变化 → `make clean`，没有实际跑）；
- 其他 `script` flow 的 dep（目前只有 luajit 需要编译，lua-resty-* 是纯数据）。
