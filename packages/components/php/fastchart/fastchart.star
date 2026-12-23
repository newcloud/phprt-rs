def target(ctx):
    return component(
        modules = ["fastchart"],
        modes = ["static", "shared"],
        needs = ["freetype"],
        tools = [tool("autoconf", min = "2.68")],
        # 上游按 pkg-config 自动探测 PNG / JPEG / WebP；这里把它们做成默认关闭
        # 的 feature，并用 --with/--without-fastchart-lib* 开关探测。FreeType 始终开启。
        prepare = [
            "grep -q 'phprt: fastchart codec toggles' config.m4 || perl -0pi -e 's~(if test .*PHP_FASTCHART.*then)~dnl phprt: fastchart codec toggles\\nPHP_ARG_WITH([fastchart-libpng], [whether to enable PNG output], [  --with-fastchart-libpng  Enable PNG output via libpng], no, no)\\nPHP_ARG_WITH([fastchart-libjpeg], [whether to enable JPEG output], [  --with-fastchart-libjpeg  Enable JPEG output via libjpeg-turbo], no, no)\\nPHP_ARG_WITH([fastchart-libwebp], [whether to enable WebP output], [  --with-fastchart-libwebp  Enable WebP output via libwebp], no, no)\\n\\n$1~; s~    if \\$FC_PKGCFG --exists \\$fc_lib; then~    fc_request=no\\n    case \\$fc_lib in\\n      libpng) fc_request=\"\\$PHP_FASTCHART_LIBPNG\" ;;\\n      libjpeg) fc_request=\"\\$PHP_FASTCHART_LIBJPEG\" ;;\\n      libwebp) fc_request=\"\\$PHP_FASTCHART_LIBWEBP\" ;;\\n    esac\\n    if test \"\\$fc_request\" != \"no\" \\&\\& \\$FC_PKGCFG --exists \\$fc_lib; then~' config.m4",
            "grep -q 'phprt: php version id' config.m4 || sed -i 's|^  PHP_VERSION_ID=.*|  if test -z \"$PHP_VERSION_ID\"; then PHP_VERSION_ID=$($PHP_CONFIG --vernum); fi # phprt: php version id|' config.m4",
        ],
        configure = ["--enable-fastchart"],
        features = {
            "png": feature(
                needs = ["libpng"],
                configure = ["--with-fastchart-libpng"],
                disable = ["--without-fastchart-libpng"],
                desc = "PNG 输出（树内 libpng）",
            ),
            "jpeg": feature(
                needs = ["jpeg"],
                configure = ["--with-fastchart-libjpeg"],
                disable = ["--without-fastchart-libjpeg"],
                desc = "JPEG 输出（树内 libjpeg-turbo）",
            ),
            "webp": feature(
                needs = ["webp"],
                configure = ["--with-fastchart-libwebp"],
                disable = ["--without-fastchart-libwebp"],
                desc = "WebP 输出（树内 libwebp）",
            ),
        },
        ignored = {
            "--enable-fastchart-dev": "调试用途：把警告升级为 -Werror 并启用严格检查",
            "--with-fastchart-static-codecs": "预编译发布用：静态编解码库打包模式；phprt 按依赖变体链接",
            "--with-pdfio": "缺依赖（未排期）：pdfio 矢量 PDF 输出",
        },
        ini = "20-fastchart.ini",
        desc = "FastChart 图表扩展，默认 SVG，可选 PNG/JPEG/WebP",
    )


TARGET = target
