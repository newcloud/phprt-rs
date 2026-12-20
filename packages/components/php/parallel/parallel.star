def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["parallel"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        constraints = [
            conflicts(
                id = "parallel-zts",
                when = {"mode": "shared"},
                fact = {"unit": "parent", "thread_safety": "nts"},
                reason = "parallel 只支持 ZTS PHP；请用 --thread-safety zts 构建，或改用 php-zts-embed。",
            ),
            conflicts(
                id = "parallel-static-zts",
                when = {"mode": "static"},
                fact = {"unit": "parent", "thread_safety": "nts"},
                reason = "parallel 只支持 ZTS PHP；请用 --thread-safety zts 构建，或改用 php-zts-embed。",
            ),
        ],
        configure = ["--enable-parallel"],
        ignored = {
            "--enable-parallel-dev": "调试用途：开发者构建开关",
            "--enable-parallel-address-sanitizer": "调试用途：地址消毒器",
            "--enable-parallel-undefined-sanitizer": "调试用途：未定义行为消毒器",
            "--enable-parallel-thread-sanitizer": "调试用途：线程消毒器",
            "--enable-parallel-gcov": "调试用途：代码覆盖率",
        },
        ini = "20-parallel.ini",
        desc = "parallel 并发扩展，只支持 ZTS PHP",
    )


TARGET = target
