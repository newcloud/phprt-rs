# jemalloc 接入讨论稿（GreatSQL / PHP / nginx）

状态：方案，未实现。当前为讨论稿，不是确认方案：本文只记录已查明的上游事实、
可选的接入方向、风险和需要确认的问题，不锁定实现方式。最终做法待讨论确认后再定。

进度：基础依赖 `packages/dep/jemalloc/` 已加入（5.4 线）；`prof` 为 dep 的可选
feature，GreatSQL 当前已把 jemalloc 加入依赖并转发 `prof` feature，但尚未接入
GreatSQL 的 CMake 链接参数，也尚未接入 PHP / nginx。产品接入部分仍未实现。

## 1. 讨论范围

讨论 phprtv3 中让 GreatSQL、PHP、nginx 使用 jemalloc 的可能性，以及是否需要让三个
产品共享同一份 jemalloc 依赖。本文不包含代码改动，也不代表当前 phprt 支持 jemalloc。

本文日期：2027-01-01。

### 1.1 边界原则（讨论约束）

- 不为了“支持更多可能”添加 feature、参数、默认项或通用抽象；只有明确的用户需求、
  上游开关或验证过的收益，才值得进入 recipe / bundle。
- Bundle 保持声明式、最小化，不把大量调优参数、运行环境变量和产品专用分支塞进
  Bundle；能用文档说明、用户服务配置解决的事，不轻易新增 Bundle 字段。
- 不把 jemalloc、tcmalloc、mimalloc 等全部做成产品 feature 或通用分配器选择
  框架；候选只先记录，最终只落地经过确认的最小集合。
- 默认值必须有理由和验证依据，不能因为“别人推荐”或“看起来更强”就默认开启。
- 下面列出的候选方向、候选库和候选配置维度都只是讨论用的完整信息集，**
  不代表都会被实现**；确认时要主动裁剪掉不需要的部分。

## 2. 已查明的事实

### 2.1 GreatSQL

#### 上游 CMake 内置开关

来源：本地 GreatSQL 8.4.4-5 源码。

- `CMakeLists.txt:857-860`：`OPTION(WITH_JEMALLOC ... OFF)`；打开后调用
  `FIND_MALLOC_LIBRARY(jemalloc)`。
- `cmake/malloc_utils.cmake:42-76`：
  - `FIND_LIBRARY(MALLOC_LIBRARY jemalloc)`，没有 `WITH_JEMALLOC=路径` 这样的参数；
  - 找不到时报 `FATAL_ERROR "Library jemalloc not found"`；
  - 找到后把 `-ljemalloc` 追加到 `CMAKE_CXX_LINK_EXECUTABLE`，因此影响所有 C++
    可执行文件的链接；没有单独的 `-L`、头文件路径或版本检查。
- `CMakeLists.txt:862-864`：`WITH_JEMALLOC` 和 `WITH_TCMALLOC` / `WITH_TCMALLOC_DEBUG`
  互斥，同时打开会报致命错误。
- `CMakeLists.txt:1208-1210`：Sanitizer 与 jemalloc / tcmalloc 互斥。

#### 代码中的使用方式

- `mysys/my_malloc.cc`：
  - `my_std_malloc` / `my_std_free` 用系统 malloc / free（源码注释说明用于 OpenSSL
    等不适合 jemalloc 的场景）；
  - 非 Windows 路径没有 include jemalloc 头文件。
- `sql/sql_profile.cc:193-202`：通过 `dlsym(RTLD_DEFAULT, "mallctl")` 查找 mallctl，
  而不是直接链接 jemalloc API。
- `sql/sql_profile.cc:240-251`：`jemalloc_detected()` 读取 mallctl 的 `opt.prof`；
  只有 jemalloc 加载且 profiling 已初始化时才为真。
- `sql/sys_vars.cc:2549-2573`：暴露 `jemalloc_profiling` 和只读的
  `jemalloc_detected`；`jemalloc_profiling` 的检查依赖 `jemalloc_detected()`。
- `mysql-test/suite/percona/t/flush_memory_profile.test:1` 的注释写明：运行该测试时
  需要 `MALLOC_CONF="prof:true"` 和 `LD_PRELOAD=.../libjemalloc.so.2`。
- `scripts/mysqld_safe.sh:20,548-555`：默认 `load_jemalloc=1`，在
  `${MY_BASEDIR_VERSION}/lib/mysql`、`/usr/lib64`、`/usr/lib/x86_64-linux-gnu`、
  `/usr/lib` 中查找 `libjemalloc.so.1`，找到后设置 `LD_PRELOAD`。
- `scripts/ps_mysqld_helper.sh:32-45`：也会把 `LD_PRELOAD=.../libjemalloc.so.1`
  写入 systemd 环境文件。

#### RocksDB 与 jemalloc 的关联

- `storage/rocksdb/CMakeLists.txt:129-131`：只要 `WITH_JEMALLOC` 打开，就给
  RocksDB 编译增加 `-DROCKSDB_JEMALLOC`。
- `storage/rocksdb/rocksdb/port/jemalloc_helper.h:21-27`：定义
  `ROCKSDB_JEMALLOC` 时会 `#include <jemalloc/jemalloc.h>`。
- `storage/rocksdb/rocksdb/memory/jemalloc_nodump_allocator.h:17-22`：
  `JemallocNodumpAllocator` 要求 jemalloc 版本宏 >= 5 且系统有 `MADV_DONTDUMP`。
- `storage/rocksdb/rocksdb/port/jemalloc_helper.h:60-...`：RocksDB 把多个 jemalloc
  API 声明为 weak symbol，再在运行时检测是否可用。

#### GreatSQL 官方源码树里的构建脚本

- `build-gs/build-binary.sh:236-258` 的 CMake 调用中没有传
  `-DWITH_JEMALLOC=ON`。
- `build-gs/percona-server-8.0_builder.sh:753-758` 单独 clone jemalloc 并 checkout
  **3.6.0**，然后 `bash autogen.sh`。
- `build-gs/build-binary.sh:264-281` 单独执行 jemalloc 的 configure / make，
  安装 `libjemalloc.so.1` 到 `lib/mysql/`，只安装 shared library。
- 该路径配合 `mysqld_safe.sh` / `ps_mysqld_helper.sh` 的 `LD_PRELOAD`，而不是
  GreatSQL CMake 的链接选项。

#### phprt 当前 GreatSQL recipe 的相关位置

- `packages/product/greatsql/greatsql.star:228-235` 已经在基础 configure 中设置：
  `CMAKE_C_FLAGS`、`CMAKE_CXX_FLAGS`、三个
  `CMAKE_{EXE,SHARED,MODULE}_LINKER_FLAGS`，带 libaio / ncurses 的 `-I`、`-L`、
  rpath。
- `packages/product/greatsql/greatsql.star:140-142` 的 managed protobuf 分支还设置
  `CMAKE_*_LINKER_FLAGS_RELWITHDEBINFO`。
- `packages/product/greatsql/greatsql.star:70-76` 的 managed zstd 分支使用
  `CMAKE_PREFIX_PATH={dep:zstd}`。
- `packages/product/greatsql/greatsql.star:239-253` 当前只有 `rocksdb` / `router`
  两个产品 feature。
- `packages/product/greatsql/_profile.star:25-38`：`runtime.lib_dir = "lib/phprt"`，
  `bin/*` 的 rpath 为 `$ORIGIN/../lib/private:$ORIGIN/../lib/phprt`，插件和
  mysqlrouter 也有各自的 `$ORIGIN` 规则。

### 2.2 PHP

#### 上游 configure / 代码

来源：本地 PHP 8.5.14 源码（`packages/product/php-8.5` 对应 8.5 系列）。

- `configure.ac`、`Zend/` 中没有 jemalloc 的 configure 开关；`Zend/zend_alloc.c:23`
  只是注释说明 Zend 内存管理器参考过 jemalloc / tcmalloc 的实现。
- `Zend/zend_alloc.c:141-143`：`ZEND_MM_CUSTOM` 支持自定义分配器，并注明
  `USE_ZEND_ALLOC=0` 可以切换到系统 malloc。
- `Zend/zend_alloc.c:3631-3647`：设置 `USE_ZEND_ALLOC=0` 时使用
  `__zend_malloc` / `__zend_free` / `__zend_realloc`（系统 allocator）作为自定义堆。
- PHP 请求内存默认走 Zend MM；仅链接 jemalloc 不等于 Zend MM 的 `emalloc` 会改走
  jemalloc。

#### `LIBS` 与 `EXTRA_LIBS` 的流向

- `configure.ac:1142`：`EXTRA_LIBS="$EXTRA_LIBS $DLIBS $LIBS"`，随后
  `unset LIBS`。
- `configure.ac:1308`：`ZEND_EXTRA_LIBS=$LIBS`，再 `unset LIBS`。
- `scripts/php-config.in:12-13`：`ldflags="@PHP_LDFLAGS@"`、`libs="@EXTRA_LIBS@"`。
- 本地构建生成的 Makefile 中：
  - `BUILD_CLI` 使用 `$(EXTRA_LIBS) $(ZEND_EXTRA_LIBS)`；
  - `libphp.la` 也使用 `$(EXTRA_LIBS) $(ZEND_EXTRA_LIBS)`；
  - `BUILD_CLI` 的链接命令带 `-export-dynamic`；
  - `EXTRA_LDFLAGS` 中收集了构建环境传入的 `-L` 和 `-Wl,-rpath`。
- 上述 Makefile 是本地生成的构建产物，不是上游源码行；但对应变量来源可追溯到
  `configure.ac` 和 `scripts/php-config.in`。

#### PHP 扩展 / 静态与动态形态

- `packages/product/php-8.5/_profile.star:73-76`：`runtime.lib_dir = "lib/phprt"`。
- `packages/product/php-8.5/php.star` 的 `autoconf(configure = [...])` 当前只传
  PHP 自己的 configure 参数；`needs = ["pcre2"]`；`make` 阶段会把 `$LDFLAGS`
  补进安装后的 `bin/php-config` 的 `ldflags`。
- `packages/product/php-8.5/php.star` 的产品 `features` 目前没有 jemalloc。
- `packages/components/php/swoole/swoole-4.8.star:45` 和
  `swoole-5.1.star:41` 中，`--with-jemalloc-dir` 被记为
  `ignored: 少用：jemalloc 内存分配器，未排期`。
- phpize 生成的共享扩展链接规则使用 `$($2_SHARED_LIBADD)` 和
  `EXTRA_LDFLAGS`；共享扩展是否会被 `php-config --libs` 里的 `-ljemalloc` 影响，
  需要实际构建验证（`scripts/phpize.m4:186` 注册了 `EXTRA_LIBS`）。
- PHP 7.4～8.6 每个系列各有 `packages/product/php-<系列>/php.star` 和
  `package.toml`；full-ext 等 Bundle 共用同一产品包。

### 2.3 nginx

#### 上游源码与构建系统

来源：本地 nginx 1.29.8 源码。

- nginx 源码中没有 jemalloc 的 configure 选项或 jemalloc 相关调用，默认使用
  libc malloc。
- `auto/options:364-365`：`--with-cc-opt` / `--with-ld-opt` 是单值变量
  `NGX_CC_OPT` / `NGX_LD_OPT`，后写的值覆盖前写的值。
- `auto/cc/conf:145-160`：`NGX_LD_OPT` 也用于 configure 阶段的 feature 编译/运行
  检查。
- `auto/make:214-217`：最终 `nginx` 二进制的链接行把 `$NGX_LD_OPT $CORE_LIBS`
  放在对象文件之后。
- `auto/make:605-610`：动态模块的链接也使用 `$NGX_LD_OPT $ngx_module_libs`。
- `auto/cc/conf:167-177` 的 `-Wl,-E`（`MAIN_LINK`）在本机构建的 Makefile 中出现在
  主程序链接行（`objs/Makefile:393`）。

#### phprt 当前 nginx recipe 的相关位置

- `packages/product/nginx/nginx.star:25-72`：
  - 使用 `configure_options` 合并 `--with-cc-opt` / `--with-ld-opt`；
  - 基础 `--with-ld-opt` 已有 openssl / pcre2 / zlib 的 `-L` 和 rpath；
  - `make` 使用 `make LINK='$(CC) '"$LDFLAGS"`，因为 nginx configure 不读环境
    `LDFLAGS`；
  - 当前只有一个 `xcrypt` feature，通过 `configure_options` 给
    `--with-ld-opt` 追加 `-L` / rpath。
- `packages/product/nginx/_profile.star:25-28`：`runtime.lib_dir = "lib/phprt"`。
- `packages/product/nginx/` 只有一个 `nginx.star`，通过 `ctx["product_series"]`
  覆盖 1.29 / 1.30 / 1.31。

### 2.4 phprt 通用机制（与三个产品都相关的现有事实）

- 产品 feature 的 `needs` 只把依赖槽并入本次依赖闭包；`needs` 本身不会生成
  `-l<库>` 链接参数，只提供依赖前缀、`-L`、rpath 和相关环境
  （`src/build.rs:4072-4095` 的 `build_env`）。
- 产品 feature 支持 `configure`、`configure_options`、`needs`、`disable`、
  `artifacts`、`verify`、`desc` 等字段；`configure_options` 按选项名把产品基础值
  与启用的 feature 值按顺序合并为一条参数（`docs/design/FEATURES.md:228-248`）。
- 产品 recipe 的 `configure` 里同一个 `-D` 变量如果出现两次，后出现的值会覆盖前一个
  （CMake 行为）；产品 feature 追加的普通 `configure` 参数不会自动合并进已有的
  `-DCMAKE_*` 参数。
- 依赖存储按内容寻址、跨产品复用，dep 的 `build_id` 与产品无关
  （`docs/design/DESIGN.md` 中依赖共享存储；`docs/design/CONTRACT.md` 的依赖变体
  说明）。
- 三个产品的 profile 都已经设置 `runtime.lib_dir = "lib/phprt"`，且各自已有构建期
  `$ORIGIN` rpath 机制。
- `bundles/platform/fedora43.toml:4-5` 默认开启 Build Environment LTO；依赖 recipe
  默认继承该 LTO（除非写 `lto = "off"`，先例见
  `packages/dep/libaio/libaio.star:24`）。
- Platform Bundle（`bundles/platform/fedora43.toml`、`debian13.toml`）用于跨产品
  共享依赖默认线；产品自己的 `package.toml` 的 `[deps]` 可声明允许的版本线。
- jemalloc 上游发布信息（2027-01-01 通过 GitHub API 查询）：
  - 最新 release tag 为 `5.4.0`，发布时间 `2026-09-17T18:31:30Z`；
  - release 资产包含 `jemalloc-5.4.0.tar.bz2`；
  - 同时存在 `5.3.1`、`5.3.0` 等 tag；
  - 上述版本均未在 phprtv3 中实际构建验证。

### 2.5 已经做过的最小验证

- 在 Fedora 43 上用最小 C++ 程序测试 `g++ ... -ljemalloc`（用一个只导出占位符号的
  临时 shared library）：
  - 系统默认带 `--as-needed`；
  - 实际 `DT_NEEDED` 中该库排在 `libstdc++`、`libm`、`libgcc_s`、`libc` 前面；
  - 说明 `-ljemalloc` 放在用户库位置、位于 g++ 隐式 `-lc` 之前时，`--as-needed`
    不会把它丢掉。
- 没有对真实的 jemalloc 源码、GreatSQL、PHP、nginx 执行过构建或运行测试。

### 2.6 外部资料与同类内存库（调研；末尾有本机验证）

以下外部资料来自公开文档、发行版说明和第三方资料，只作为方案讨论的信息来源；
除标明“本机验证”的小节外，没有在 phprtv3 中复现这些来源的数据。

#### jemalloc 的优点与调优信息

- jemalloc 官方 `TUNING.md`（按 5.3.0 编写）：
  - 默认配置通常“work reasonably well”，并不要求所有应用调优；
  - 可调项包括 `background_thread`、`metadata_thp`、`dirty_decay_ms` /
    `muzzy_decay_ms`、`narenas`、`percpu_arena`；
  - 官方列出的方向是：CPU 优先与内存优先是不同取舍，例如
    `background_thread:true,metadata_thp:auto` + 较长 decay 偏 CPU；
    `background_thread:true,tcache_max:4096` + 较短 decay 偏内存；
  - 官方建议同时使用 `abort_conf:true`，让非法配置立即失败，而不是静默回退。
  - 来源：<https://raw.githubusercontent.com/jemalloc/jemalloc/dev/TUNING.md>
- jemalloc 5.4.0 release notes（2026-09-17）：
  - 包含 160+ commits，侧重技术债、重构、bug 修复、测试覆盖和可移植性；
  - 自述在 Meta 的生产负载上做过大规模测试；
  - 来源：<https://github.com/jemalloc/jemalloc/releases>
- 其常见优点（公开资料）：减少长期运行服务的 RSS 碎片、并发分配锁竞争和
  内存返回节奏可控，并提供 `mallctl` / heap profiling 等可观测接口。
- 需要注意的反面：jemalloc 的默认内存占用/decay 策略与 glibc 不同；调优是
  CPU 与内存、延迟与 RSS 的取舍；第三方博客中的百分比收益依赖负载、版本、
  线程数和内存限制（cgroup/THP/NUMA），不能直接作为默认配置。
- 官方资料还有 `--enable-prof` 相关说明：profiling 需要编译期开启，运行时
  通过 `MALLOC_CONF`（如 `prof:true`）激活；这与 GreatSQL 的
  `jemalloc_detected` 条件一致。

#### 其他产品 / 发行版的实践信息

- MariaDB 官方文档：把 jemalloc / tcmalloc 都列为多线程场景的 malloc 替换；
  称 jemalloc 是 Linux 高流量 MariaDB 的常见推荐，同时指出 ARM 页面大小
  （4KB / 16KB / 64KB）可能导致 `Unsupported system page size`。
  来源：<https://mariadb.com/docs/server/server-management/install-and-upgrade-mariadb/compiling-mariadb-from-source/compiling-mariadb-with-extra-modulesoptions/using-mariadb-with-tcmalloc-or-jemalloc>
- Ubuntu Server Gazette 关于 MySQL 8.4 的文章称：Ubuntu 的 MySQL 8.4 使用
  tcmalloc 作为默认分配器，并把它描述为推荐选项；文章同时提到旧版本可以用
  `LD_PRELOAD` 试用 tcmalloc / jemalloc。
  来源：<https://discourse.ubuntu.com/t/ubuntu-server-gazette-issue-7-mysql-memory-allocation/66197>
- Percona 的 MySQL 分配器基准（较早年份的 jemalloc / tcmalloc 版本）显示高并发
  OLTP 场景存在明显差异；后续更新也说明结论依赖版本、线程数和负载，不能把
  旧版本的 jemalloc/tcmalloc 结论直接套到当前版本。
  来源：<https://percona.com/blog/mysql-performance-impact-of-memory-allocators-part-2>
- OpenResty 官方博客对 nginx 内存分层的说明：nginx core 和模块有自己的
  memory pool，shared memory zones 用 `mmap()` 直接分配，LuaJIT 也有自己的
  allocator；外挂 jemalloc / tcmalloc 主要影响系统 `malloc` 调用（例如部分
  OpenSSL、第三方 C 库和模块），对已经使用自有 allocator 的部分帮助有限。
  来源：<https://blog.openresty.com/en/how-or-alloc-mem/>
- nginx 官方 2017 年的性能优化文章也只在观察到 `malloc` 碎片/耗时问题时建议
  评估 jemalloc 或 tcmalloc，并强调不要 cargo-cult 调优。
  来源：<https://blog.nginx.org/blog/optimizing-web-servers-for-high-throughput-and-low-latency>
- 2026 年第三方 nginx 测试文章报告：jemalloc 对不同负载的收益不同；decay
  过短会增加 CPU / 降低部分吞吐，`background_thread` 在 nginx fork worker 后
  可能不按预期工作；这些是第三方测试结论，尚需在 phprt 中自行验证。
  来源：<https://getpagespeed.com/server-setup/nginx/nginx-memory-usage-after-traffic-spikes>
- PHP 官方手册把 `USE_ZEND_ALLOC=0` 描述为停止 Zend 内存管理器、让分配回退
  到系统 allocator（主要用于调试泄漏）；它不是“开启 jemalloc 即自动生效”的
  生产默认选项。源码对应见 `Zend/zend_alloc.c:141-143,3631-3647`。

#### 同类内存相关库和组件

- **tcmalloc**：
  - 源码树已有可复用路径：GreatSQL `CMakeLists.txt:844-864` 提供
    `WITH_TCMALLOC` / `WITH_TCMALLOC_DEBUG`，`CMakeLists.txt:2193-2197` 支持
    `WITH_TCMALLOC=bundled`，在 Linux 上加入 `extra/gperftools`；
  - `extra/gperftools/CMakeLists.txt:26-80` 显示随源码自带 gperftools 2.15，
    产出 `libtcmalloc.so.9.16.5` / `libtcmalloc_debug.so`；
  - `CMakeLists.txt:862-864` 明确 jemalloc 与 tcmalloc 互斥；
  - `CMakeLists.txt:1208-1210` 也限制 Sanitizer 与两者的组合。
- **mimalloc**：Microsoft 维护的通用分配器，官方提供 Linux `LD_PRELOAD` 用法；
  其官方性能页给出的结论是不同负载/分配模式下与 jemalloc、tcmalloc 的排名会
  变化，不是单一赢家。来源：<https://microsoft.github.io/mimalloc/> 
- **snmalloc**、**rpmalloc**、**tbbmalloc**、**hoard**、**libumem**：公开资料
  中存在各自适用场景，但在本仓库/三个产品的上游构建系统中未见现成集成；
  是否进入讨论范围需要确认。
- **glibc malloc**：三者的默认分配器；不是“没有分配器”，而是当前基线；
  `MALLOC_ARENA_MAX`、`mallopt`、THP 等也会影响其表现。
- **libmemkind**：RocksDB 的 CMake 中存在 `HAVE_MEMKIND` /
  `ROCKSDB_USE_MEMKIND` 分支（`storage/rocksdb/CMakeLists.txt:149,155-156`），
  属于内存层级/放置策略库，不是通用 malloc 替换；phprt 的 GreatSQL 当前也没有
  memkind 依赖槽。
- **libhugetlbfs / THP / NUMA 策略**：属于大页和内存放置控制，不是 malloc
  替换；GreatSQL recipe 当前关闭 `WITH_NUMA`，nginx/PHP 的运行环境也会影响
  实际效果，不能和“换分配器”混为一件事。
- **Zend MM / nginx memory pool / LuaJIT allocator**：是产品内部内存管理，
  不是可替换的外部 dep；讨论 jemalloc 是否生效时必须分别说明影响范围。

#### Fedora jemalloc spec 调研

通过 `/home/z/testphp/source/get_and_extract.sh jemalloc` 下载并解压的
`jemalloc-5.3.0-13.fc43.src` 中的 `jemalloc.spec`：

- `%configure %{?disable_thp} %{?lg_page} --enable-prof`（spec 第 75 行）；
  5.3.0-12 的 changelog 明确写“Support allocation profiling, i.e. build with
  --enable-prof flag”。
- `--with-lg-page=12` 用于 `ix86 / arm / x86_64 / s390x / riscv64`，
  `--with-lg-page=16` 用于 `ppc64 / ppc64le / aarch64`；`--disable-thp` 用于
  `ix86 / arm / aarch64 / s390x`（spec 第 40-50 行）。
- Fedora > 41 在 `%build` 中追加 `CFLAGS="$CFLAGS -std=gnu17"`（第 59-61 行）。
- Fedora 的 rpm `%{build_cflags}` 实测带
  `-flto=auto -ffat-lto-objects`（`rpm --eval '%{build_cflags}'`），spec 没有
  关闭 LTO；构建执行 `make`，`%check` 执行 `make check`。
- BuildRequires 包含 `gcc`、`xsltproc`、`perl-generators`、`valgrind-devel`、
  `make`；默认构建文档和测试，安装后删除所有 `.a` 文件。
- spec 携带的 `jemalloc-5.3.0_fno-builtin.patch` 只修改测试对象的编译参数
  （`$(TESTS_OBJS): CFLAGS += -fno-builtin` 等），不修改库源码。
- 与本仓库当前 jemalloc recipe 的差异：
  - 本仓库用 `--disable-cxx --disable-doc`，不要求 C++ 编译器、xsltproc 和文档
    工具；Fedora spec 保留默认 cxx / doc。
  - 本仓库 `prof` 是 dep feature、默认关闭；Fedora spec 固定 `--enable-prof`。
  - 本仓库提供 shared / static 变体；Fedora 安装后删除 `.a`。
  - 本仓库没有显式 `--with-lg-page` / `--disable-thp` / `-std=gnu17`；当前
    x86_64 本地 GCC 15 / Clang 21 构建均成功，跨页面大小部署（尤其 arm64
    的 4K/16K/64K 页）仍需要另行确认。
  - 本仓库当前不运行 jemalloc 的 `make check`，也未加 spec 的测试补丁；如果
    后续要把上游测试纳入验收，需要补这一项。

#### GreatSQL 官方文档里的实际用法（2026-09 版手册）

- 发布说明（GreatSQL 8.4.4-5 / 8.4.4-4 / 8.0.32-27 的下载说明）：
  - “X86 架构下，建议安装 jemalloc 库（建议 5.2.1 及以上版本），在启动 MySQL 前
    设置 LD_PRELOAD 启用，具体参考：安装准备。”
  - 来源：<https://github.com/GreatSQL/GreatSQL/releases/tag/GreatSQL-8.4.4-5>
- 用户手册《安装准备》
  （<https://greatsql.cn/docs/8.4.4-5/4-install-guide/1-install-prepare.html>）：
  - 依赖包安装包含 `jemalloc`、`jemalloc-devel`；
  - 写入 `/etc/sysconfig/mysql`：

    ```ini
    LD_PRELOAD=/usr/lib64/libjemalloc.so
    THP_SETTING=never
    ```

  - systemd 服务必须包含 `EnvironmentFile=-/etc/sysconfig/mysql`，否则 LD_PRELOAD
    不会生效；
  - 其他启动方式在启动前 `export LD_PRELOAD=/usr/lib64/libjemalloc.so`；
  - 检查方式：`lsof -p <mysqld-pid> | grep -i jema` 显示
    `/usr/lib64/libjemalloc.so.2`；
  - “如果是 ARM 环境下，可以不必安装配置上述 jemalloc 依赖。”
  - 理由：减少内存碎片、提升高并发内存分配效率、降低 OOM 风险。
- FAQ《其他问题》第 12 条
  （<https://greatsql.cn/docs/8.4.4-5/11-faq/5-faq-others.html>）：
  - “运行 GreatSQL 时，必须先安装 jemalloc 包吗？不是必须的。我们推荐安装
    jemalloc 包……如果是 ARM 环境下，可以不必安装配置 jemalloc 依赖。”
- 用户手册《编译源码安装》
  （<https://greatsql.cn/docs/8.4.4-5/4-install-guide/6-install-with-source-code.html>）：
  - 安装依赖包含 `jemalloc`、`jemalloc-devel`；
  - CMake 配置里使用
    `-DCMAKE_EXE_LINKER_FLAGS=" -ljemalloc"`（没有使用
    `-DWITH_JEMALLOC=ON`），并提示 ARM 架构可以不加 `-ljemalloc`；
  - 即官方源码文档是让 x86 可执行文件直接链接系统 jemalloc 库；安装完成的
    运维文档仍另外要求配置 LD_PRELOAD/THP。
- 与源码树自带的 `build-gs` 脚本存在版本/方式差异：
  - `build-gs` 脚本从源码克隆 jemalloc **3.6.0**，只装
    `lib/mysql/libjemalloc.so.1`，由 `mysqld_safe` 预加载；
  - 2026 年更新的 8.4 用户手册/发布说明改为推荐系统 `jemalloc >= 5.2.1`，
    使用 `LD_PRELOAD`（源码编译文档另有 `-ljemalloc`）；
  - 两处的共同点是：**x86 推荐 jemalloc，ARM 可不启用；都依赖
    LD_PRELOAD/链接配置，而不是只把 jemalloc 放进依赖目录**。
- 官方社区文章《GreatSQL 启动崩溃：jemalloc 依赖缺失问题排查》
  （<https://cnblogs.com/greatsql/p/18832254>）记录：
  - `mysqld_safe` 默认 `load_jemalloc=1`；缺少或损坏的 jemalloc 会导致启动崩溃
    （`<jemalloc>: Error in munmap(): Invalid argument` / signal 11）；
  - `load_jemalloc=0` 后回退 glibc，直接执行 `mysqld` 时默认不加载 jemalloc；
  - 这对应源码树 `scripts/mysqld_safe.sh` 的行为。

#### 本机验证：Clang 与 LTO（2027-01-01）

测试环境：Fedora 43，GCC 15.3.1，Clang 21.1.8，`ld.lld`，
phprt `--type=runtime-lib jemalloc@5.4 --feature prof`，离线复用同一份
jemalloc-5.4.0 源码包，分别测试：

| 情况 | 编译器/链接器 | LTO 参数 | 构建结果 | `libjemalloc.so.2` 大小 | LTO 证据 |
| --- | --- | --- | --- | --- | --- |
| GCC 默认（无 LTO） | gcc 15.3.1 / bfd | 无 | 成功 | 868056 | 目标文件无 `.gnu.lto` |
| GCC + LTO | gcc 15.3.1 / bfd | `-flto=auto -ffat-lto-objects` | 成功 | 867976 | `.pic.o` 有 `.gnu.lto` 段；最终 `.so` 无 LTO 段 |
| Clang 默认（无 LTO） | clang 21.1.8 / lld | 无 | 成功 | 661024 | 目标文件无 `.llvm.lto` |
| Clang + LTO | clang 21.1.8 / lld | `-flto=thin -ffat-lto-objects` | 成功 | 751752 | `.pic.o` 有 `.llvm.lto` 段；最终 `.so` 无 LTO 段 |
| Clang + LTO + static | clang 21.1.8 / lld | `-flto=thin -ffat-lto-objects` | 成功 | 只有 `.a` | 静态变体未做额外运行测试 |

四种 shared 构建的共同结果：

- SONAME 都是 `libjemalloc.so.2`，都导出 `malloc` / `free` / `calloc` /
  `realloc` / `mallctl` 等符号；
- `config.log` 都显示 `prof=1`、`prof-libgcc=1`、`prof-gcc=0`、
  `prof-libunwind=0`，动态依赖都有 `libgcc_s.so.1`、`libm.so.6`、`libc.so.6`；
- 用各自前缀编译的小 C 程序实测：默认 `mallctl("opt.prof")` 为 0；
  `MALLOC_CONF=prof:true` 时为 1；调用 `mallctl("prof.dump")` 都成功生成
  3325 字节的 heap profile。
- 结论仅覆盖“能构建、导出符号和 profiling 基本可用”；**没有做性能对比、
  压力测试、jemalloc `make check`、产品实际链接或运行测试**。
- LTO 额外观察：Fedora 打包默认就在 GCC LTO 下构建 jemalloc；本机 GCC LTO
  构建可行；Clang ThinLTO + lld 也可行。LTO 对最终 `.so` 大小的影响在不同
  编译器上不同（上表），原因未进一步分析；不能据此判断性能收益或退化。
- LTO 的潜在风险：jemalloc 上游文档提到 LTO 与用户态 fiber 的 TLS 访问优化
  交互（跨线程迁移的 fiber 场景），普通进程和本次测试未涉及 PHP/Swoole
  这类 fiber 场景；若产品使用跨线程迁移的 fiber，需要单独验证。
- phprt 的 LTO 作用域：`--type=runtime-lib` 根库走产品作用域的 `--lto`；
  产品依赖走 Build Environment LTO。GreatSQL 的产品 LTO 和 Platform
  Build Environment LTO 默认都开启，因此其依赖闭包里的 jemalloc 默认会带
  GCC LTO 构建。

### 2.7 product bundle 目前能表达和不能表达的配置

根据现有 Bundle / Product profile / Runtime 字段（见
[CONTRACT.md](../design/CONTRACT.md) 和 [PRODUCT.md](../design/PRODUCT.md)）：

- 能通过 Bundle 选择的：
  - `[deps]`：依赖槽对应的版本线；可写在 Platform Bundle 或 Product Bundle；
  - `[dep_sources]`：默认来源（managed / bundled / system）；
  - `[dep_options.<槽>."<包@包线>"]`：dep 的 variant（shared / static）和
    dep features；
  - `[product] features`：产品 feature 的默认启用集合（如是否默认启用
    `jemalloc`）；
  - 条件 Bundle / `[target...]`：按平台选择不同的默认配置。
- 不能直接通过 product bundle 表达或需要额外机制的：
  - **运行时环境变量**：产品 profile 的 `env` 是构建节点环境
    （`CONTRACT.md:1543`），不是运行进程环境；
    `image.env` 目前只在 PHP 8.5 的运行镜像声明里使用，且只影响镜像，不是
    GreatSQL / nginx 的通用服务运行配置；
  - GreatSQL / nginx 目前 `entry = ""`，没有可用于导出 `MALLOC_CONF` 的入口
    模板；PHP 有 `entry.sh`，但该文件是产品模板不是 Bundle 字段；
  - 因此像 `MALLOC_CONF=dirty_decay_ms:...`、`background_thread:...`、
    `LD_PRELOAD:...` 这类运行期设置，当前候选路径包括：用户/服务单元自行
    配置、产品文档说明、PHP entry 模板调整、在产品 profile 增加入口/运行环境
    机制、或者把默认调优编入 jemalloc 构建（`--with-malloc-conf`，会影响所有
    复用同一 dep build 的产品）；这些路径都未确认。
- 依赖是否共享同一个 opt 条目还取决于 dep 的 `build.configure` / variant /
  LTO 等身份字段：如果不同产品选择不同 dep feature（例如 profiling）或不同
  variant，就会得到不同的 jemalloc 构建条目，不能只按“一个产品一个开关”理解。

## 3. 候选方向（均未确认，不代表选定）

### 3.1 依赖范围与来源

- 范围候选：
  - 只做 GreatSQL；
  - GreatSQL + nginx；
  - 三个产品都做，PHP/nginx 作为后续；
  - 三个产品共用同一个 dep 记录。
- 来源候选：
  - 只使用 managed（phprt 构建 jemalloc）；
  - managed + system（system 需要宿主提供库和头文件，不同产品对头文件要求不同）。
- 版本线候选：
  - 5.4.0（当前上游最新 release）；
  - 5.3.x（先验证和现有环境的兼容）；
  - 不采用 GreatSQL 官方脚本的 3.6.0（只作为事实记录；它的 soname 和
    `mysqld_safe` 的 `.so.1` 查找路径绑定，RocksDB 的 nodump 判断要求 >= 5）。
- 变体候选：
  - 只做 shared；
  - shared + static；
  - 需要明确 `--static` 与 jemalloc 组合的处理方式（见第 4 节）。

### 3.2 共享 dep 与构建配置候选

- dep 构建参数候选中出现过：
  - `--enable-prof`（GreatSQL 的 `jemalloc_detected` / `jemalloc_profiling` 需要）；
  - `--disable-cxx`（不需要 jemalloc C++ 集成，避免引入 C++ 要求）；
  - `--disable-doc`（避免文档/xsltproc 工具链依赖）；
  - shared：`--enable-shared --disable-static`；
  - static：`--disable-shared --enable-static`。
- 是否所有产品共用一个带 `--enable-prof` 的 dep 构建、还是让 dep 的 profiling 成为
  可选 feature（例如 GreatSQL 启用、PHP/nginx 不启用），未确认。
- LTO 是否继承 Build Environment LTO、还是对 jemalloc dep 设为 `lto = "off"`，
  未确认，需要实测。
- 源码地址候选：官方 release 归档（带生成好的 configure）还是 git/tag 归档，
  未确认；已知发布资产 `jemalloc-5.4.0.tar.bz2` 存在。

### 3.3 GreatSQL 接入候选

- 候选 A：在 GreatSQL recipe 里使用上游 CMake 的 `-DWITH_JEMALLOC=ON`。
  - 需要处理：`FIND_LIBRARY` 的路径传递方式、`-ljemalloc` 的 `-L` 路径、RocksDB
    的 jemalloc 头文件 include 路径、与现有 `CMAKE_*FLAGS` 的合并。
- 候选 B：沿用官方 `build-gs` 的思路，构建共享 `libjemalloc` 后通过运行时环境
  `LD_PRELOAD` 加载。
  - 需要处理：phprt 的 GreatSQL 手册直接启动 `bin/mysqld`，没有 `mysqld_safe`
    wrapper；环境变量从哪一层进入运行/文档、如何避免与宿主机 `libjemalloc.so.1`
    叠加，均未确认。
- 两种候选下都未确认的事项：
  - 是否需要和 `rocksdb` / `router` feature 组合验证；
  - `jemalloc_profiling` / `jemalloc_detected` 是否要求在文档里默认说明
    `MALLOC_CONF=prof:true`；
  - `mysqld_safe` 自动查找 `libjemalloc.so.1` 的行为在 phprt 安装树里的影响。

### 3.4 PHP 接入候选

- 候选 A：通过 configure 的 `LIBS`（或等价的库变量）把 `-ljemalloc` 带进
  `EXTRA_LIBS`，依据是 `configure.ac:1142` 的流向；需要验证：
  - configure 各检查阶段是否会保留/覆盖 `LIBS`；
  - `php-config --libs` 被污染后，shared 扩展和 embed 消费者的行为；
  - cli / fpm / cgi / embed 各 SAPI 的链接和运行；
  - `--static` 形态、shared 扩展、FrankenPHP/embed 组合。
- 候选 B：通过构建后修改生成的 Makefile 或 `make` 阶段参数，只给最终可执行文件 /
  `libphp` 加 `-ljemalloc`，不污染 `php-config --libs`；实现位置和影响需进一步评估。
- 候选 C：不改 PHP 构建，只在运行时通过 `LD_PRELOAD` 让 PHP 进程加载 jemalloc；
  和 phprt 的入口、运行镜像、FPM 启动方式的关系未确认。
- PHP 使用 `USE_ZEND_ALLOC=0` 的选项：
  - 可以影响 Zend MM 请求分配；
  - 会改变内存限制/统计/部分测试的行为；
  - 是否作为 jemalloc feature 的一部分自动设置、只写文档、还是提供单独开关，未确认。
- Swoole 的 ignored 选项 `--with-jemalloc-dir` 是否保持 ignored、是否需要在
  jemalloc feature 下单独说明，未确认。

### 3.5 nginx 接入候选

- 候选 A：通过 `configure_options["--with-ld-opt"]` 追加
  `-L{dep}/lib`、`-Wl,-rpath,{dep}/lib`、`-ljemalloc`。
  - 需要验证 configure 测试程序能否运行、主 binary 链接顺序、动态模块也被追加
    `-ljemalloc` 后的 rpath/加载行为。
- 候选 B：通过 `make LINK` 的覆盖或额外链接参数只给主 binary 加 `-ljemalloc`；
  - 当前 recipe 已用 `make LINK='$(CC) '"$LDFLAGS"` 解决 nginx 不读环境 LDFLAGS
    的问题，如何在其上叠加需要另行确认。
- 候选 C：运行期 `LD_PRELOAD`；和 phprt 启动方式、nginx master/worker 关系未确认。
- nginx 是否需要在文档里说明 `MALLOC_CONF` 调优、worker fork 的行为，未确认。

### 3.6 产品 Bundle 默认配置的候选维度（未确认）

以下维度只用于帮助确认“哪些值得进入 Bundle、哪些只是文档或不应支持”，不是
要求全部实现。不是只有一个“是否启用 jemalloc”的布尔选择；至少涉及以下维度：

1. **是否默认启用**：各产品 feature 默认值，还是只作为显式 `--feature`；
2. **启用哪个库/哪条路线**：jemalloc、GreatSQL 的 bundled tcmalloc、
   mimalloc 或其他候选，是否要求多个分配器共存/互斥；
3. **依赖来源**：managed / system；system 与平台 Bundle、宿主开发包提示的
   关系；
4. **版本线与变体**：jemalloc 5.4 / 5.3 等；shared / static；与 `--static`
   和 PHP 静态扩展的关系；
5. **dep 构建 feature**：profiling、可能的后台线程/默认 malloc_conf 编译选项，
   以及这些选项是否会为不同产品生成不同 opt 条目；
6. **运行时调优**：`MALLOC_CONF`（decay、arenas、background_thread、
   metadata_thp、profiling 等）放在哪里，由谁设置；当前 Bundle 没有通用运行时
   env 字段，见 2.7；
7. **产品内部内存管理交互**：PHP 的 `USE_ZEND_ALLOC`、nginx 的 pool /
   LuaJIT / shared memory、GreatSQL 的 RocksDB / InnoDB / `mysqld_safe`
   以及 `rocksdb` / `router` feature 组合；
8. **平台与部署差异**：x86_64 / arm64 页面大小、cgroup 内存限制、THP、NUMA、
   容器镜像和 systemd 场景；是否需要在 Bundle 中按 `[target]` 区分；
9. **默认验证和回退**：默认开启时是否需要可观测验证（进程 maps、`mallctl`/
   stats、RSS/延迟对比），以及关闭/回退是否只是关 feature 或还需要运行时清理。

按产品的候选默认方向（仅列可能性，均待确认）：

- **GreatSQL**：
  - 默认不启用，保留 glibc malloc + 可选 `--feature jemalloc`；
  - 默认启用 managed shared jemalloc（对齐“Linux 高流量 MySQL 常见做法”），
    但需要先验证与官方源码树默认 `LD_PRELOAD` 行为的差异；
  - 默认使用 bundled tcmalloc（源码树已有 `WITH_TCMALLOC=bundled`），把
    jemalloc 作为可选替代；
  - 是否默认编译 profiling、是否默认设置 `MALLOC_CONF`，以及 `mysqld_safe`
    与传统 `mysqld` 启动方式如何区分。
- **PHP**：
  - 默认不启用，仅保留 feature；
  - 默认启用共享 jemalloc（需要决定是否/如何处理 `USE_ZEND_ALLOC=0`）；
  - 只对某些 SAPI（如 fpm）或某些 Bundle（full-ext）启用，其他保持 glibc；
  - 是否需要把默认运行时调优写入 `entry.sh` 或运行镜像 `image.env`。
- **nginx**：
  - 默认不启用；因为核心有自有 pool，只影响部分 libc malloc 调用；
  - 默认启用共享 jemalloc，需同时验证动态模块和 worker fork；
  - 只对特定模块组合或特定产品 Bundle 启用；
  - 运行时 `MALLOC_CONF` 由文档/部署方设置，还是不做默认调优。

### 3.7 同类内存库的候选范围（未确认）

- 只讨论 jemalloc；
- 讨论 jemalloc 与 GreatSQL 自带的 bundled tcmalloc，二选一或都作为可选；
- 通用“分配器可选”机制（jemalloc / tcmalloc / mimalloc 等作为不同 dep 或
  被选产品 feature）不是默认方向：除非出现真实的跨产品需求，否则不引入这层
  抽象，避免把 Bundle 和 recipe 写成多分配器框架；
- 把其他库（mimalloc / snmalloc / rpmalloc / tbbmalloc / memkind / hugepage
  libs）只记录为后续评估，不在本次方案中实现。

## 4. 风险与待验证项

### 4.1 已由源码或最小测试确认的风险

1. **`needs` 不带 `-l`**：只声明依赖不会产生 `-ljemalloc`，三个产品都要各自的链接
   参数。
2. **CMake `-D` 覆盖**：GreatSQL 基础参数已有 `CMAKE_CXX_FLAGS`、
   `CMAKE_*_LINKER_FLAGS`，feature 再传同名 `-D` 会覆盖前者；`CMAKE_PREFIX_PATH`
   已被 managed zstd 使用，不能再直接追加同名参数。
3. **RocksDB 头文件依赖**：GreatSQL 打开 `WITH_JEMALLOC` 且启用 `rocksdb` 时，
   RocksDB 会编译 `jemalloc/jemalloc.h` 引用；managed 前缀必须包含头文件，system
   来源必须有对应开发包。
4. **profiling 需要两个条件**：jemalloc 编译带 profiling 支持，且 mysqld 运行环境
   设置 `MALLOC_CONF=prof:true`；只有其中一个时 `jemalloc_detected` 不会为 ON。
5. **官方 GreatSQL 不是链接期方案**：官方源码树构建脚本通过 3.6.0 + `.so.1` +
   `mysqld_safe`/systemd 环境 `LD_PRELOAD`；phprt 直接 `bin/mysqld` 启动，路径不同。
6. **`mysqld_safe` 可能的二次加载**：若安装树或宿主存在 `libjemalloc.so.1`，
   `scripts/mysqld_safe.sh` 可能预加载它；这需要和链接期方案一起考虑，避免两个
   分配器同时进入同一进程。
7. **nginx 动态模块共享了 `NGX_LD_OPT`**：通过 `--with-ld-opt` 加的 `-ljemalloc`
   也会进入动态模块链接；不是只影响主 binary。
8. **PHP Zend MM 不等于 libc malloc**：默认 PHP 请求分配走 Zend MM；`USE_ZEND_ALLOC=0`
   才切换到系统 allocator（`Zend/zend_alloc.c:141-143,3631-3647`）。
9. **`php-config --libs` 会带出 `EXTRA_LIBS`**（`scripts/php-config.in:13`）；
   通过 `LIBS` 注入 `-ljemalloc` 会改变该输出，并可能影响扩展/embed 构建。
10. **静态 jemalloc 的混用风险**：静态 `.a` 链入主程序但符号没有导出给共享库 /
    插件时，共享扩展或动态模块可能仍用 glibc malloc；需要确认导出符号和跨库
    分配/释放的一致性。PHP CLI 的构建命令带 `-export-dynamic`，但其他 SAPI 和
    其他产品不能默认认为同样具备。

### 4.2 尚未验证的事项

- jemalloc 与 GreatSQL 8.4.4-5 的实际链接、`mysqld` 启动、`SHOW VARIABLES LIKE
  'jemalloc%'`、RocksDB / router 组合。
- jemalloc 的 `make check` 上游测试（Fedora spec 的 `%check`）、性能和内存基准、
  以及 Clang / GCC LTO 的实际性能差异。
- arm64 在不同内核页大小（4K / 16K / 64K）上的运行验证，以及 Fedora spec 的
  `--with-lg-page` / `--disable-thp` 是否需要学入 recipe。
- PHP `LIBS=-ljemalloc` 或 Makefile 候选方案的实际 configure / make；phpize
  shared 扩展、embed/libphp、各 SAPI、ZTS、`--static` 组合。
- nginx 正常构建、worker 启动、reload、动态模块加载和 rpath。
- jemalloc 5.4 与三个产品的实际兼容性（目前只查询了上游发布信息）。
- `--enable-prof` 在未启用 profiling 时的构建体积/运行开销影响。
- Fedora / Debian 等发行版打包实际如何配置 jemalloc（本次只核对了本地源码和
  GreatSQL 源码树自带的 `build-gs` 脚本，未核对各发行版的全部打包脚本）。
- 外部资料的结论在本机、OCI 镜像、不同负载/并发/内存限制下是否成立：
  包括 jemalloc decay / background_thread / metadata_thp / narenas 等调优项，
  tcmalloc / mimalloc 等替代库，以及 PHP/nginx 的实际收益。
- `MALLOC_CONF`、`USE_ZEND_ALLOC=0`、`LD_PRELOAD` 在 phprt 的安装树、入口模板、
  runtime image 和用户服务 unit 中分别如何持久化；目前 Bundle 没有通用的运行时
  环境配置字段。

## 5. 需要确认的问题

1. **支持范围**：先只做 GreatSQL，还是同时包含 nginx / PHP？三个产品是一次性
   设计还是分阶段接入？
2. **默认策略**：`jemalloc` 作为产品 feature 默认关闭，还是某个产品默认开启？
   是否修改平台/产品 Bundle 的默认值？
3. **依赖来源**：只支持 managed，还是也要支持 `system`？如果支持 system，是否需要
   分别处理 C/C++ 头文件和开发包提示？
4. **依赖变体**：只提供 shared，还是同时提供 shared + static？`--static` 与
   jemalloc 的组合是支持、报错，还是单独列为待验证？
5. **版本与构建配置**：选 5.4.0 还是 5.3.x？是否所有产品共用一个
   `--enable-prof` 的 dep，还是 profiling 作为可选 feature？LTO 是否继承默认？
6. **GreatSQL 路径**：选 CMake `WITH_JEMALLOC` 链接期，还是官方式 `LD_PRELOAD`？
   如果选 CMake，如何处理现有 `CMAKE_*FLAGS` 和 `CMAKE_PREFIX_PATH` 的合并？
7. **PHP 路径**：通过 configure `LIBS`、Makefile 补链接参数，还是运行时
   `LD_PRELOAD`？`USE_ZEND_ALLOC=0` 是否提供自动配置、只写文档，还是不做？
8. **nginx 路径**：通过 `--with-ld-opt` 追加，还是只影响主程序链接？是否接受动态
   模块也带 `-ljemalloc`？
9. **运行期验证范围**：是否要求覆盖 GreatSQL 的 RocksDB / router、PHP 的
   fpm / shared 扩展 / embed、nginx 的 worker / reload / 动态模块，以及
   `MALLOC_CONF=prof:true` 的 profiling 路径？
10. **文档与默认行为**：是否把 `MALLOC_CONF`、`USE_ZEND_ALLOC=0`、`--feature
    jemalloc` 等的使用说明写入手册，以及是否在 `show` / `plan` 输出中体现？
11. **Bundle 默认配置**：三个产品各自是否默认启用？是否把 jemalloc 版本线放在
    Platform Bundle 还是各 Product Bundle？是否默认选 managed shared？是否默认
    启用 profiling / 其他 dep feature？是否需要按 `[target]` 或产品 Bundle 区分
    平台、架构、SAPI、full-ext？
12. **运行时调优归属**：`MALLOC_CONF`（以及 `LD_PRELOAD`）由用户/服务单元、
    phprt 入口模板、运行镜像、产品 profile 新增字段、还是 dep 编译期默认值
    控制？是否需要现在设计 phprt 的通用产品运行环境机制？
13. **其他内存库的纳入**：是否把 GreatSQL 的 bundled tcmalloc 作为正式候选/默认
    选项？是否需要通用的内存分配器选择机制？mimalloc / snmalloc / rpmalloc /
    memkind / hugepage 等只记录为后续评估，还是纳入本次范围？
14. **默认的调优验收标准**：如果默认开启或默认设置某个 `MALLOC_CONF`，用什么
    负载、RSS/延迟/吞吐指标和回归基线判断它比 glibc 更好？是否允许仅改变默认
    配置而没有完整基准数据？
15. **裁剪范围**：上面列出的候选库、调优维度、运行时配置机制中，哪些明确不做、
    不写进 recipe / Bundle，只保留在讨论文档中？确认后要把不做的部分从方案
    候选里删掉，避免方案本身变成“功能怪物”。

## 6. 若最终落地需要同步的文件

以下是候选改动位置，具体内容待确认：

- 依赖：`packages/dep/jemalloc/`（`package.toml`、`source.toml`、`jemalloc.star`）。
- 平台/产品 Bundle：`bundles/platform/fedora43.toml`、`debian13.toml` 及对应产品
  Bundle 的 `[deps]` / `[dep_sources]` / `[dep_options]`。
- 产品 Package：`packages/product/greatsql/package.toml`、
  `packages/product/nginx/package.toml`、PHP 各系列的 `package.toml`。
- 产品 Recipe：`packages/product/greatsql/greatsql.star`、
  `packages/product/nginx/nginx.star`、`packages/product/php-7.4`～`php-8.6`
  的 `php.star`（可能包含共享 `_profile.star` 辅助定义）。
- 若最终有行为变更，按 `AGENTS.md` 同步手册：
  `docs/manual/GREATSQL.md`、`docs/manual/PHP.md`、`docs/manual/NGINX.md`，
  必要时 `docs/manual/USER.md` 及 `docs/design/` 对应章节。
- 方案完成后按文档规则从 `docs/plan/` 移入 `docs/history/completed/`，或只把已
  落地部分并入现行文档。
