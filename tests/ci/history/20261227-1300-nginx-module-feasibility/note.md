一次性记录，不作实施依据；现行行为见 `docs/manual/NGINX.md`，
方案见 `docs/plan/NGINX-MODULES.md`。

# nginx 1.31.11 第三方模块可行性预检

## 结论

`geoip2` 3.4 与 `naxsi` master（commit `a59462b`，2023-11-08）都能作为
`--add-dynamic-module` 在 nginx 1.31.11 上编出 `.so`：

```text
objs/ngx_http_geoip2_module.so    86336 bytes
objs/ngx_http_naxsi_module.so    885704 bytes
```

## 做法

`test.sh`：把 `downloads/nginx/nginx-1.31.11.tar.gz` 解压到两个临时目录，各跑一次
`./configure --add-dynamic-module=<模块源码>` + `make modules`。只编模块，不装 nginx。

- geoip2 需要 `CPATH` / `LIBRARY_PATH` 指向 `libmaxminddb` 的 **shared** 变体
  （`.phprt/opt/libmaxminddb-1.14.1-8f5409a9`；`3ede2649` 等 static 变体只有 `.a`）。
  上游 `config` 用 `auto/feature` 检查 `-lmaxminddb`，只能靠这两个环境变量喂路径，
  不能重复写产品的 `--with-cc-opt`（单值选项会被后写的覆盖）。
- naxsi 无外部依赖；nginx 1.31 不启用 stream，所以 geoip2 只产出 http 模块，
  `ngx_stream_geoip2_module` 没有生成（上游 `config` 里 `$STREAM != NO` 才编）。

## 未测项

- 没有用 phprt 走完整安装，只验证了模块能编译；`load_module` 运行期加载、
  真实 `.mmdb` 查询、naxsi 规则加载都未测。
- naxsi 1.3 tag 未测。它缺少 `Fixes NGINX >= v.1.23.0`（#598，2022-06-27）和
  `PCRE2 compatibility`（#587）两个修复，按源码判断不能用于 1.29+，所以只测了
  master 快照。
- 未测 1.29 / 1.30 系列。

## 可能的问题

- naxsi master 没有新版本 tag，`source.toml` 只能用提交快照（`1.3-20231108`），
  上游发布新 tag 后要换回正式版本线。
- geoip2 的 stream 模块依赖 nginx 的 `--with-stream`，产品目前没开；如果以后要
  stream 版本，需要先给 nginx 加 stream 编译模块。
