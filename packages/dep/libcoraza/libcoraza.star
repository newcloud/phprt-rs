# libcoraza：OWASP Coraza WAF 的 C 接口库（供 nginx 的 coraza-nginx 连接器 dlopen）。
#
# 上游用 autotools 包装 Go cgo 构建：tarball 只有 configure.ac / Makefile.am，
# 没有预生成的 configure；生成它需要 automake / libtool（phprt 的 tools 里没有）。
# 这里用 script 直接复刻 Makefile.am 的 Go 命令，不调用上游 make install
# （它的 install-data-local 依赖 `all check`，会跑 go test -race）。
#
# coraza-nginx 只在运行期 dlopen("libcoraza.so")，从不链接 libcoraza.a，因此
# 这个 dep 只声明 shared 变体：phprt 的「只声明一种变体」规则保证 --static 时也
# 仍然构建 shared 变体，运行期不会缺 libcoraza.so。
def target(ctx):
    # dep() 没有 env 字段；Go 的环境在命令前内联给出。缓存放 build 根的 goruntime，
    # 与产品 profile 的 go_env() 默认位置一致。GOROOT 由 prebuilt Go 自己按可执行
    # 文件位置推导；GOPROXY 由 phprt 的 goproxy 配置注入环境。
    goenv = ("CGO_ENABLED=1 GOTOOLCHAIN=local "
             + "CGO_LDFLAGS=\"$LDFLAGS\" "
             + "GOFLAGS=-tags=coraza.rule.no_regex_multiline "
             + "GOCACHE={build_root}/goruntime/gocache "
             + "GOMODCACHE={build_root}/goruntime/gomodcache "
             + "GOPATH={build_root}/goruntime/gopath")
    return dep(
        # Go 工具由 phprt 管理；libcoraza 的 go.mod 要求 Go 1.26.0，现有 1.27 线满足。
        tools = [tool("go", min = "1.27", probe = ["version"])],
        # cgo 的外部链接需要 C 编译器；与 nginx 产品的 gcc 最低版本对齐。
        toolchain = toolchain(
            gcc = [toolchain_range(min = "8")],
            clang = [toolchain_range(min = "8")],
        ),
        # Go 的构建不参与 phprt 的 C/C++ LTO；关闭避免向 cgo 注入 -flto。
        lto = "off",
        build = script(
            make = [
                "mkdir -p coraza {prefix}/lib {prefix}/include/coraza",
                goenv + " go tool cgo -exportheader coraza/coraza.h libcoraza/coraza.go libcoraza/log.go",
                goenv + " go build -buildmode=c-shared -o {prefix}/lib/libcoraza.so libcoraza/coraza.go libcoraza/log.go",
                "install -D -m0644 coraza/coraza.h {prefix}/include/coraza/coraza.h",
            ],
            # 只声明 shared：连接器不链接 libcoraza.a，运行期只要 libcoraza.so。
            shared = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libcoraza.so"],
            },
        ),
        artifacts = ["include/coraza/coraza.h"],
        desc = "libcoraza：OWASP Coraza WAF 的 C 接口库（Go cgo）",
    )


TARGET = target
