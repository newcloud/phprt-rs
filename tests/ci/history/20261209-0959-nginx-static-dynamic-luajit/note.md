# 2026-12-09 `--static` nginx + 动态模块的链接错误

## 现象

先 `install nginx@1.30 --static`，再 `add nginx@1.30 lua-nginx-module`，链接
`objs/ngx_http_lua_module.so` 失败：

```text
/usr/bin/ld: failed to set dynamic section sizes: bad value
collect2: 错误：ld 返回 1
```

## 原因

`--static` 下 nginx 和模块都用 luajit 的 static 变体，模块链接行是
`-L.../opt/luajit-<id>/lib -lluajit-5.1 ... -shared`，取到
`libluajit-5.1.a`。

phprt 的 static 变体会在 `CFLAGS` / `CXXFLAGS` 里追加 `-fPIC`，但 LuaJIT 的
Makefile 不读这两个变量，静态对象仍是默认的 non-PIC：

```text
lib_aux.o: relocation R_X86_64_32 against `.rodata.str1.1' can not be used
when making a shared object; recompile with -fPIC
```

## 修法

`recipes/dep/luajit.star` 把 `TARGET_CFLAGS=-fPIC` 显式传给 make：

```text
make -j1 PREFIX={prefix} TARGET_CFLAGS=-fPIC install
```

LuaJIT 的编译规则用 `TARGET_CFLAGS`，命令行变量会传给子 make；`TARGET_XCFLAGS`
不能覆盖（会丢掉 Makefile 自己追加的 `-DLUA_ROOT` 等）。

## 结果

`add nginx@1.30 lua-nginx-module --force` 通过：

- `luajit` static 变体重建，`build.json` 的命令里带 `TARGET_CFLAGS=-fPIC`。
- `.phprt/nginx-1.30.8/modules/ngx_http_lua_module.so` 生成（约 3.7 MB）。
- `ldd` 该模块没有 `libluajit` 依赖（luajit 静态编进模块）。
- `nginx -V` 有 `--add-dynamic-module=.../lua-nginx-module/v0.10.31`。

## 没修 / 下一个阻塞

`nginx -t` 加载模块时报：

```text
undefined symbol: pcre2_dfa_match_8
```

`--static` 下 pcre2 是 static 编进 nginx 的，nginx 只导出它自己用到的 pcre2
符号（`pcre2_dfa_match_8` 没被 nginx 调用）；lua-nginx-module 直接调用它，而
它的链接行里没有 `-lpcre2-8`。默认（pcre2 shared）安装没有这个问题。

可选修法（未定）：

1. 有 dynamic 模块时强制 pcre2 用 shared 变体，nginx 也链共享 pcre2
   （需要按 link unit 区分模块的依赖，或者给 nginx 加产品级约束）；
2. 把 pcre2 静态链进模块（模块里会多一份 pcre2，和 nginx 那份并存）；
3. 显式拒绝 `--static` + dynamic 模块，给出清晰错误。

`--static` + dynamic 模块这个组合当前能编译、能产出 `.so`，但加载会被上面这条
挡住。
