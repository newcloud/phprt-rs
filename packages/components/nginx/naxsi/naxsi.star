def target(ctx):
    # 上游 config 先用 pkg-config 找 libinjection，找不到才报
    # "Cannot find 'libinjection' submodule"（release tarball 不含子模块）。
    # phprt 的产品构建环境已经把所有 dep 前缀的 lib/pkgconfig 写进
    # PKG_CONFIG_PATH，声明 needs 后 naxsi 就能查到 libinjection.pc。
    # 上游 naxsi_src/config 没有 --with-* 开关，naxsi 只有 http 模块。
    return component(
        modes = ["static", "dynamic"],
        artifacts = ["modules/ngx_http_naxsi_module.so"],
        needs = ["libinjection"],
        # 上游的模块 config 在 naxsi_src/config，nginx 只认模块目录根的 config；
        # 把 config 和源码平铺到源码树根，$ngx_addon_dir 才指向正确位置。
        prepare = [
            "cp naxsi_src/config config",
            "cp naxsi_src/*.c naxsi_src/*.h .",
        ],
        desc = "naxsi：WAF（正向模型，核心规则打分 + 白名单），SQLi/XSS 检测走 libinjection",
    )


TARGET = target
