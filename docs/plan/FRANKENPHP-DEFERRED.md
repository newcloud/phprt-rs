# FrankenPHP 的后续开发

状态：方案，未实现。

[FRANKENPHP.md](../manual/PHP.md) 描述当前已经落地的行为。本文只记还没做的
一项，开始开发前先提醒用户确认。

## FrankenPHP 源码改从 catalog 取

当前由 xcaddy 直接从 Go module proxy 拉
`github.com/dunglas/frankenphp/caddy@v1.14.0`。后续如果要让 phprt 记录并校验
这份源码，改成：

```toml
# dunglas/frankenphp 已转到 php/frankenphp；v1.14.0 的归档地址直接写最终站点。
[frankenphp]
"1.14" = [ { version = "1.14.0",
             url = "https://github.com/php/frankenphp/archive/refs/tags/v1.14.0.tar.gz",
             sha256 = "..." } ]
```

- 解压后把 `{build}` 当成本地 replacement 传给 xcaddy：
  `--with github.com/dunglas/frankenphp={build}`、
  `--with github.com/dunglas/frankenphp/caddy={build}/caddy`。
- 这样编译的就是 catalog 记录的补丁，`--downloads` 也会预先下载它。
- 代价是 catalog 要维护 sha256，补丁升级时同步改版本和地址。
- 涉及 `recipes/catalog.toml`、`recipes/products/frankenphp/1.14.star`，并撤掉
  「无源码产品」的处理；`{build}` 就是解压后的源码目录。
