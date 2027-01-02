def target(ctx):
    # pkg-config 只由系统提供；这里声明 pkg-config 模块所需的具名检查。
    # 使用方用 tool("pkg-config", feature_checks = ["systemd"]) 按需要求。
    return tool_target(
        feature_checks = {
            "systemd": feature_check(
                run = ["--exists", "systemd"],
                on_fail = need_packages(
                    ["pkg-config:systemd"],
                    reason = "需要宿主提供 systemd.pc（Fedora/RHEL 安装 systemd-devel，Debian/Ubuntu 安装 systemd）",
                ),
            ),
            "libsystemd": feature_check(
                run = ["--exists", "libsystemd"],
                on_fail = need_packages(
                    ["pkg-config:libsystemd"],
                    reason = "需要宿主提供 libsystemd.pc 和 systemd/sd-daemon.h（Fedora/RHEL 安装 systemd-devel，Debian/Ubuntu 安装 libsystemd-dev）",
                ),
            ),
            "libselinux": feature_check(
                run = ["--exists", "libselinux"],
                on_fail = need_packages(
                    ["pkg-config:libselinux"],
                    reason = "需要宿主提供 libselinux.pc 和 selinux/selinux.h（Fedora/RHEL 安装 libselinux-devel，Debian/Ubuntu 安装 libselinux1-dev）",
                ),
            ),
        },
    )

TARGET = target
