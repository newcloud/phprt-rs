# enchant 扩展接入：探索记录与待定方案

状态：**草稿，不是确定方案，暂停等待评审**。

2026-12-27 已定：GLib 由 phprt 编译，改用新的 `meson(...)` 构建方式，只编 glib / gobject /
gmodule / gthread / gio（`prepare` 删掉 girepository、fuzzing）；enchant 只支持 `shared`，
不为它把 PHP 改成外部 pcre2，取舍见 [COMPONENT-LIMITS.md](COMPONENT-LIMITS.md)。下文第 4.3、
5、9 节是当时的探索记录，以这一段为准。

关联计划：[static-php-cli-剩余扩展接入方案](static-php-cli-剩余扩展接入方案.md) §3.2 的
`enchant` 候选。

本文只记录目前查到的上游事实、Fedora 43 的打包做法、已经尝试过的一版实现和卡住的
问题，方便其他人判断下一步该怎么做。里面**没有已经拍板的方案**；当前仓库里的实现
（提交 `3f0ea40`）也还没有完成验证，不能当作可用功能发布。

---

## 1. 要做什么

PHP 的 `ext/enchant` 是拼写检查扩展。它不是自己实现拼写检查，而是调用外部库
**libenchant**（broker）；libenchant 再在运行时加载具体后端的模块，比如
`enchant_hunspell.so`，Hunspell 再读取词典（`.aff` / `.dic`）：

```text
PHP ext/enchant
  → libenchant（broker，按 provider 名字找并加载模块）
    → enchant_hunspell.so（provider 模块）
      → libhunspell
        → 词典，例如 /usr/share/hunspell/en_US.aff + en_US.dic
```

打算支持的范围是 PHP 7.4～8.6，并像 `dba`、`odbc` 那样作为一个可选内置组件接入，
不默认启用，不自动加入 `[default_components]` 或 `php-full-ext`。

## 2. PHP 扩展侧的事实

检查了 `/home/z/testphp/build/build-php@<系列>/php/php-<版本>/ext/enchant/` 的源码：

- 所有系列只有 `--with-enchant` 一个 configure 选项，没有 feature 层开关。
- `config.m4` 按系列有差异：

| PHP 系列 | 查找 libenchant 的方式 | 位置（对应源码） |
| --- | --- | --- |
| 7.4 | 只查 pkg-config 模块 `enchant` | `ext/enchant/config.m4:7` |
| 8.0～8.6 | 先查 `enchant-2`，失败再退回 `enchant >= 1.4.2` | `ext/enchant/config.m4:7-19` |

- 都使用 `PHP_NEW_EXTENSION(..., $ext_shared)`，所以上游代码本身支持 static fold 和
  shared 两种模式。
- 7.4 的 `config.m4` 还会用 `PHP_CHECK_LIBRARY(enchant, ...)` 检查
  `enchant_get_version` / `enchant_broker_set_param`（第 14、21 行）；libenchant 2.x
  没有名为 `-lenchant` 的库，能否编译和运行需要单独验证（目前未验证）。
- 7.4 的 API 使用 resource，8.x 改成了 `EnchantBroker` / `EnchantDictionary` 对象；
  函数原名基本保留，8.0 起 `enchant_broker_free()` 等标记 deprecated。

## 3. 当前仓库里已经写了一版什么（未验证完）

提交 `3f0ea40` 当前包含一版实现，文件如下：

| 文件 / 目录 | 作用 |
| --- | --- |
| `packages/tools/meson/` | 新工具 meson 1.13.1（GLib 2.86 用 Meson 构建，宿主没有 meson） |
| `packages/dep/glib/` | 新依赖 GLib 2.86.5（glib / gobject / gmodule / gio + pkg-config） |
| `packages/dep/libhunspell/` | 新依赖 Hunspell 1.7.6；`bin` feature 默认关 |
| `packages/dep/libenchant/` | 新依赖 Enchant 2.8.21；只开 hunspell provider；安装 `enchant-2.pc` 和 7.4 用的 `enchant.pc` 别名 |
| 各系列 `packages/product/php-<系列>/ext/enchant.star` | 8 份组件 recipe，全部 `needs = ["libenchant"]`、`configure = ["--with-enchant"]` |
| 各系列 `package.toml` / `bundles/product/php/php@<系列>.toml` | 登记 `enchant` 组件及 `pcre2` / `glib` / `libhunspell` / `libenchant` 默认线 |

这一版是在评审前直接动手写的，**没有完成验证**：

- 没有 `tests/php-ext/enchant.php`，没有 `tests/ci/history/...` 验证记录，没有文档更新。
- PHP 8.5 shared 的最小安装曾经编过（`--disable-default-component all --component enchant`），
  `php -m` 有 `enchant`，`--ri enchant` 显示 Libenchant 2.8.21，手动调用
  `enchant_broker_init` / `enchant_broker_request_dict('en_US')` / `enchant_dict_check` /
  `enchant_dict_suggest` 可以工作（`hello` 通过、`helo` 不通过、建议里含 `hello`）。
- PHP 8.5 `--static` 在 PHP 链接阶段失败，原因是 pcre2 符号重复定义，详见第 5 节。
- 8 个系列 × shared / static、shared module、audit、上游 PHPT 等全部未测。

## 4. 依赖链和已经查明的上游事实

### 4.1 libenchant 2.8.21

- `configure.ac:77`：

  ```text
  PKG_CHECK_MODULES(GLIB, [glib-2.0 >= 2.76 gmodule-2.0 gobject-2.0 gio-2.0])
  ```

  即 **libenchant 强依赖 GLib**，不是可选项。
- `configure.ac:70`：

  ```text
  AC_PATH_PROG([DOXYGEN],[doxygen],[AC_MSG_ERROR([Doxygen not found])])
  ```

  配置阶段强查 doxygen；不生成文档时可以传 `DOXYGEN=true` 绕过（已在本机试过
  configure 可以过）。
- `configure.ac:74` 检查 Vala >= 0.56，但发布包带有 Vala 生成的 `.c` 文件，本机
  没有 valac 时 configure 只警告，按时间戳可以直接编译生成的 C。
- configure 的 provider 选项包括 hunspell / nuspell / aspell / hspell / voikko /
  winspell / applespell / zemberek。当前实现只固定开 `--with-hunspell`，其余显式
  `--without-*`。
- 安装产物分层：
  - `lib/libenchant-2.so.2` / `lib/libenchant-2.a`
  - `lib/enchant-2/enchant_hunspell.so`（provider 模块，由 broker 在运行时用
    g_module 加载）
  - `include/enchant-2/enchant.h`、`enchant++.h`
  - `lib/pkgconfig/enchant-2.pc`
  - `share/enchant-2/enchant.ordering`
- `enchant-2.pc` 生成出来的 `Requires.private` 只写
  `glib-2.0 gmodule-no-export-2.0`，没有 `gobject-2.0` / `gio-2.0`；静态链接时是否
  需要手工补，尚未验证。
- Hunspell provider 的词典目录不是只由编译期 `ENCHANT_HUNSPELL_DICT_DIR` 决定；
  `providers/enchant_hunspell.cpp` 用 `g_get_system_data_dirs()` 拼
  `.../hunspell`，所以系统有 `/usr/share/hunspell` 时能找到 `en_US` 等词典。
- provider 模块目录来自编译期 `PKGLIBDIR-2`（本机实测是
  `<opt>/libenchant-2.8.21-<id>/lib/enchant-2/`，不是 PHP 安装树内）；安装树搬家后
  这条路径是否还能用，尚未设计。

### 4.2 libhunspell 1.7.6（含 `bin` feature 的约定）

用户明确要求：

- `bin` 做成 dep feature，默认关闭；PHP 默认不需要 bin。
- bin 需要的 curses/readline/tinfo 只挂在 `bin` 上；默认的 `libhunspell` 库不链接
  `libtinfo`。

上游源码事实（同时核对了宿主 1.7.2 和 Fedora 1.7.6）：

- 默认 `--with-ui=no`、`--with-readline=no`；`--with-ui` 检查 curses（ncurses），
  `--with-readline` 检查 readline + tinfo。
- `src/tools/Makefile.am:17-18` 的 `hunspell_LDADD` 才把 `@CURSESLIB@ @READLINELIB@`
  链给命令行程序；`src/hunspell/Makefile.am` 的库目标本身不链接这些库。
- 命令行 `src/tools/hunspell.cxx` 确实调用 `readline()` 和 curses 的 `initscr()`
  （约 1325、1409、2186 行等）。
- 上游 `configure.ac` 的 `--with-readline` 分支有一个 `LDFLAGS` 泄漏：

  ```text
  LDSAVE=$LDFLAGS
  LDFLAGS="$LDFLAGS $TERMLIB"
  AC_CHECK_LIB([readline],[readline],[...])
  ```

  后面没有 `LDFLAGS=$LDSAVE`。因此用 `--with-readline` 构建时，全局 `LDFLAGS` 会
  一直带着 `-ltinfo`，连 `libhunspell.so` 也被记上未使用的
  `NEEDED libtinfo.so.6`（已用 1.7.2 / 1.7.6 分别复现；不带 `--with-readline` 则
  没有这个 NEEDED）。
- 当前 `libhunspell.star` 的做法：
  - 基础 configure 固定 `--disable-rpath --disable-nls --with-pic
    --without-readline`，不启用 UI；只 `make -C src/hunspell` 并安装库、头文件和
    `hunspell.pc`，不装命令行。
  - `bin` feature：`needs = ["ncurses"]`，追加 `--with-ui` 和
    `CPPFLAGS=-I{dep:ncurses}/include/ncurses -I{dep:ncurses}/include`，再编
    `src/parsers`、`src/tools/hunspell` 并安装 `bin/hunspell`。
- **尚未确定 / 未验证**：
  - 没有启用 GNU readline（项目里只有 libedit，没有 GNU readline dep），所以 bin
    feature 目前只走 curses UI，不是 `--with-ui --with-readline` 的完整 Fedora 组合。
  - 项目自带的 ncurses recipe 没有单独产出 `libtinfo`（terminfo 功能在
    `libncurses` 里）；而宿主 Fedora 的 libncurses 依赖独立 `libtinfo.so.6`。如果
    评审要求 bin feature 必须显式依赖单独的 `libtinfo`，还需要调整 ncurses 或新增
    tinfo 依赖。
  - `bin` feature 是否需要同时编 upstream 的其它工具（`analyze`、`munch` 等），
    还是只装 `hunspell`，目前按只装 `hunspell` 写，未征求意见。

### 4.3 GLib 2.86.5 与 Meson

本机要构建 libenchant 2.8.21，GLib >= 2.76 是硬性的。当前尝试加了：

- `packages/tools/meson/`：Meson 1.13.1（发布包直接是 Python 源码，拷到前缀 +
  `bin/meson` 包装脚本，用宿主 `python3` 运行）。
- `packages/dep/glib/`：GLib 2.86.5，使用 Meson 构建，`--default-library=both`，
  显式关闭 tests / docs / man / nls / selinux / libmount / xattr / introspection /
  dtrace / systemtap / sysprof / libelf / glib_debug；`needs = ["pcre2", "libffi",
  "zlib"]`。安装后删掉 `bin`、`share`、girepository 和 gio 模块，只留库、头文件、
  `glibconfig.h` 和 pkg-config。
- PHP 各系列 bundle 增加 `pcre2 = "10.49"` 默认线（原来只有 nginx bundle 有）。
- 实测 GLib 2.86.5 用宿主分享库可以编过（0 warning），静态 + 动态两份库也能产出；
  `glib-2.0.pc` 的 `Requires.private` 会带出 `libpcre2-8 >= 10.32`，`gobject-2.0.pc`
  带出 `libffi`，`gio-2.0.pc` 带出 `zlib`。

**但这一步的争议**：

- phprt 之前完全没有 GLib / gobject / gio 依赖，也没有 meson 工具；
- Fedora 的 `enchant2` 并不自带 GLib，它只是声明 `BuildRequires: glib2-devel`，
  GLib 是独立系统包；
- 所以“为了 enchant 在 phprt 里新建 GLib + Meson 两个受管依赖”是一次明显的
  依赖面扩张，需要评审决定认不认。有评审意见认为这是把外部依赖硬塞进 phprt，已按
  要求暂停继续开发。

## 5. 静态构建卡住的点：pcre2 符号重复

PHP 自己有 bundled pcre2（`ext/pcre/pcre2lib/`），各系列版本：

| PHP 系列 | bundled PCRE2 | GLib 要求 |
| --- | --- | --- |
| 7.4 / 8.0 | 10.35 | >= 10.32（glib-2.0.pc，GLib configure 要求 >= 10.32） |
| 8.1 | 10.39 | 同上 |
| 8.2 | 10.40 | 同上 |
| 8.3 | 10.42 | 同上 |
| 8.4 / 8.5 / 8.6 | 10.44 | 同上 |

当产品做 `--static` 时，当前实现会把静态 GLib 和静态 pcre2 链进 `bin/php`。结果
PHP 的 bundled pcre2 和外部 `libpcre2-8.a` 定义了同名函数，链接报大量：

```text
multiple definition of `pcre2_compile_8'
multiple definition of `pcre2_match_8'
...
```

试过把 `glib-2.0.pc` 的 `Requires.private: libpcre2-8` 临时删掉再链接，结果变成
`undefined reference to pcre2_compile_8` 等（PHP bundled pcre2 的符号没有以可被
GLib 静态对象引用的方式提供）。所以这个问题还没有解决，不是换个编译参数就能绕过。

## 6. Enchant provider 模块与 static fold

- libenchant 的 provider 是运行时动态加载的 `.so`，即使 PHP 把 `libenchant.a`
  静态编进 `bin/php`，也仍然需要加载 `enchant_hunspell.so`。
- 上游在 `--disable-shared` 时只生成 `providers/enchant_hunspell.a`，没有 `.so`；
  当前 recipe 为了两种变体都在 configure 里同时开 shared + static，并在 static
  变体安装后用 `g++ -shared` 把 provider 对象 + `libenchant.a` + 静态
  GLib/Hunspell 重新链接成一个自包含的 `enchant_hunspell.so`。
- 这条自包含 provider 只在手动 C 测试里试过“共享 GLib/Hunspell + 静态 libenchant”
  的情况，能加载并完成 `en_US` check；**没有在 PHP static 构建里验证过**（PHP
  static 在 pcre2 冲突就失败了，还没走到 provider 加载）。
- provider 的路径是编译期 `<opt>/libenchant-.../lib/enchant-2`，不是 PHP 安装树；
  如果产品树被移动/复制到别的机器，这个路径是否还存在需要另外设计（比如复制到
  产品树、或 `--enable-relocatable`，尚未验证）。

## 7. Fedora 43 的处理方式（供对照）

用 `/home/z/testphp/source/get_and_extract.sh enchant2 glib2 php hunspell` 下载了
Fedora 43 的源码包（解压在临时目录 `/tmp/opencode/fedora-check/`）：

- `enchant2-2.8.21-1.fc43.src/enchant2.spec`
  - `BuildRequires: glib2-devel`（第 24 行）、`hunspell-devel`（第 25 行）等；
  - configure 参数（第 131-140 行）：`--with-hunspell-dir=%{_datadir}/hunspell`、
    `--without-hspell`、**`--disable-static`**；只构建共享 libenchant；
  - 包含 `enchant_hunspell.so` 和 Enchant 自己的 `enchant-2` / `enchant-lsmod-2`
    命令；不提供 `libenchant.a`，没有验证 static fold。
- `glib2-2.86.5-1.fc43.src/glib2.spec`
  - `BuildRequires: meson`、`pkgconfig(libpcre2-8)`、`pkgconfig(libffi)`、
    `pkgconfig(mount)`、`pkgconfig(zlib)` 等；
  - `%meson ... --default-library=both`；
  - 单独有 `glib2-static` 子包，`Requires: pcre2-static`、
    `Requires: sysprof-capture-static`、`Requires: libatomic-static`（第 101-106 行）；
    即 GLib 静态库不是自包含的。
- `php-8.4.28-2.fc43.src/php.spec`
  - 第 148 行：`BuildRequires: pkgconfig(libpcre2-8) >= 10.30`；
  - 第 874 行：PHP configure 明确传 **`--with-external-pcre`**（整个 PHP 构建都用
    外部 pcre2，不是只对 enchant）；
  - 第 972 / 1093 行：`--with-enchant=shared`，`enchant` 只是共享扩展，
    `php-enchant` 子包依赖 `pkgconfig(enchant-2)`（第 646 行）。
- `hunspell-1.7.6-1.fc43.src/hunspell.spec`
  - 第 51 行 `configureflags="--disable-rpath --disable-static --with-ui
    --with-readline"`；命令行版确实启用 UI/readline，因此依赖 curses/readline/tinfo；
    `--disable-static`，库只提供共享版。

Fedora 的核心组合是“**共享 libenchant + 系统共享 GLib + 全局 external pcre2**”，
它没有验证 PHP 把 enchant 静态编入 `bin/php` 的路径；而且它的 `PHP` 包本身所有依赖
都按发行版包提供，不是 phprt 这种树内受管依赖模型。

## 8. 目前验证到哪一步

已有但未入库的验证（只在临时 root / `/tmp/opencode` 日志里）：

- PHP 8.5 产品 shared：最小安装成功，无安装警告；`php -m` 有 `enchant`；
  `--ri enchant` 显示 `Libenchant Version => 2.8.21`；手动 smoke 能列出 24 个词典，
  `en_US` 的 `hello` 通过、`helo` 不通过、建议数组含 `hello`；`ldd` 显示
  `libenchant-2.so.2` / `libglib-2.0.so.0` / `libgio-2.0.so.0` / `libgobject-2.0.so.0` /
  `libgmodule-2.0.so.0` / `libhunspell-1.7.so.0` / `libpcre2-8.so.0` 等解析到
  `<tree>/lib/phprt`。
- PHP 8.5 `--static`：在 PHP 链接阶段失败（pcre2 multiple definition，见第 5 节）；
  未完成。
- 8 个系列 × shared / static、`enchant=mode:shared`、`audit`、`tests/php-ext/enchant.php`
  和验证记录：都未做。
- `libhunspell` 的 `bin` feature、`libenchant` 的 static provider 重链、7.4 的
  `enchant.pc` 兼容、GNU readline / tinfo：都还没有实际验收。

## 9. 需要评审决定的问题

1. **要不要为了 enchant 在 phprt 里增加 GLib（以及 Meson 工具）作为受管依赖？**
   - 方案 A：保留当前树内 GLib + Meson + pcre2/libffi/zlib 依赖，继续解决 pcre2 冲突；
   - 方案 B：像 Fedora 一样把 GLib 当外部/系统依赖（需要确定 phprt 的 system source
     规则和构建镜像/宿主前提）；
   - 方案 C：放弃 enchant 接入，或只做不需要引入 GLib 的评估记录。
2. **PHP 的 pcre2 要不要改用外部库？**
   - Fedora 的做法是 PHP 全局 `--with-external-pcre`；但这是产品级变化，会影响所有
     PHP 构建，不只是 enchant，需要单独评估和全系列验证；
   - 如果不动 PHP 的 bundled pcre2，静态 fold enchant 目前走不通；另一条路是
     enchant 只做 `shared` 模块（不做 static fold）。
3. **static fold 是否是硬需求？**
   - 如果是，必须定下 static 下 GLib/pcre2 和 provider 模块的方案并全部实测；
   - 如果否，可以只做 `enchant=mode:shared`，但仍需决定 PHP 产品 shared 构建里
     libenchant 依赖怎么放。
4. **Hunspell 后端和词典的归属**：
   - 当前实现把 `enchant_hunspell.so` 作为 `libenchant` 的产品产物（`--with-hunspell`），
     词典仍依赖运行时 `/usr/share/hunspell`；
   - 还是只装 broker、后端留给运行时（类似 ODBC 驱动），测试时另用夹具？
5. **Hunspell `bin` feature 的边界**：
   - 默认 PHP 不启用 bin、库不链 tinfo（已按这个方向写）；
   - bin 需要 curses/readline/tinfo，当前只加了 `ncurses`、没加 GNU readline；是否
     必须加 readline？tinfo 是继续用项目 ncurses 内的 terminfo，还是单独提供
     `libtinfo`？bin 只装 `hunspell` 命令，还是也要 `analyze` / `munch` 等工具？
6. **PHP 7.4 兼容**：
   - 用 `enchant.pc` 别名 + libenchant 2.8.21 实测 7.4 编译/运行，还是 7.4 单独用
     libenchant 1.6 线？目前未测。
7. **provider 路径与安装树可搬移性**：provider 目前在 opt 前缀下，是否需要复制进
   PHP 安装树 / 用 `--enable-relocatable` / 产品 post_install 处理？

## 10. 参考源码 / 证据位置

- PHP 各系列 `ext/enchant/config.m4`、`ext/enchant/enchant.c`：
  `/home/z/testphp/build/build-php@<系列>/php/php-<版本>/ext/enchant/`
- libenchant 2.8.21 源码与 configure：临时解压目录 `/tmp/opencode/enchant-2.8.21/`
  （`configure.ac` 第 70、74、77 行）
- libhunspell 1.7.2 / 1.7.6 `configure.ac`：`--with-readline` 的 `LDFLAGS` 泄漏分支，
  以及 `src/tools/Makefile.am`、`src/tools/hunspell.cxx`、`src/hunspell/Makefile.am`
- Fedora 源码包（通过 `source/get_and_extract.sh` 下载）：
  - `enchant2-2.8.21-1.fc43.src/enchant2.spec`
  - `glib2-2.86.5-1.fc43.src/glib2.spec`
  - `php-8.4.28-2.fc43.src/php.spec`
  - `hunspell-1.7.6-1.fc43.src/hunspell.spec`
  - 临时解压位置 `/tmp/opencode/fedora-check/`（目录可能被清理，以源码包为准）
