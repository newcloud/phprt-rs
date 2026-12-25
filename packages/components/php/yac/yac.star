def target(ctx):
    # 静态折叠进 PHP 时没有 phpize 生成的 config.h，且 PHP 核心编译不定义
    # HAVE_CONFIG_H；yac 的底层 storage 文件没有先包含 php.h，于是看不到
    # PHP configure 写进 main/php_config.h 的 HAVE_SHM_MMAP_ANON /
    # HAVE_SSE_CRC32。静态分支补上 php_config.h 包含。
    prepare = [
        "grep -q 'phprt: php_config.h' storage/yac_storage.c || perl -0pi -e 's/#ifdef HAVE_CONFIG_H\\n#include \"config.h\"\\n#endif/#ifdef HAVE_CONFIG_H\\n#include \"config.h\"\\n#else\\n#include \"php_config.h\"\\n#endif/g' yac.c serializer/yac_serializer.c storage/yac_storage.c storage/yac_storage.h storage/yac_atomic.h storage/allocator/yac_allocator.h storage/crc/yac_crc32.c",
    ]
    return component(
        modules = ["yac"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-yac"],
        # 3.0 默认编译随包 compressor/lz4/lz4.c；不引入系统 LZ4 覆盖。
        ignored = {
            "--enable-debug": "调试用途：Yac 调试插桩，发布构建不启用",
            "--with-system-lz4": "不接入系统 LZ4：默认使用随包 LZ4 源码",
        },
        ini = "20-yac.ini",
        desc = "Yac 共享内存用户缓存扩展，随包 LZ4 压缩实现",
    )


TARGET = target
