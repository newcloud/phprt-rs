2026-12-25 13:00 RPATH 方案阶段一/二 + 依赖和工具声明编译器要求

- a：PHP 8.5 最小安装（--disable-default-component all），默认 patchelf 后端，宿主无 patchelf → patchelf 0.19.3 从 packages/tools 自建，安装成功。
- d：PHP 8.5 默认 bundle，patchelf 后端：安装成功，php -m 含 curl / openssl，env -i php -v 正常，全树没有非 $ORIGIN 的 RPATH。
- b / c：同 a / d，rpath_backend = "oxipatch"：构建成功，安装后验证失败。
  bin/php 报 `error while loading shared libraries: dclose`（c 是 `getsid`）。
  oxipatch 0.1.0 把增长后的 .dynstr 和程序头表放进新 LOAD 段（文件偏移 0xe00000 → vaddr 0x1400000）：
  程序头表占文件 0xe00000..0xe00310，.dynstr 在文件 0xe00310，但 DT_STRTAB / 节头写的 vaddr 是 0x1400000
  （少了 0x310），PT_PHDR 的 vaddr 又写成 0x141d08b。加载器按 DT_STRTAB 读到的是程序头表字节，
  NEEDED / RPATH 字符串全部错位。readelf 按文件偏移读节，看起来正常。
  crates/rpath 的最小夹具（短 rpath、600 字节 rpath）都通过：小文件走不到这个分支。
  按 docs/plan/RPATH.md 第 6 节第 1 条停下，等用户决定。
- 依赖和工具声明编译器要求：PATH 里只留 gcc、没有 g++ 时，`install nginx@1.29`（patchelf 后端、无宿主 patchelf）
  报 `宿主缺少构建命令：g++`（来自 tool:patchelf 的 gxx 声明）；同环境 `rpath_backend = "oxipatch"` 时 plan 不要求 g++。
- 改用 arwen 0.0.5 重跑 b / c：不写坏文件，但 `bin/php`（b）和 `lib/phprt/libzstd.so.1.6.0`（c）第一次改写 rpath
  就报 `A validation error occurred while modifying the file`（Overlapping immovable sections）：
  原来没有 rpath、或新值更长时，arwen 不移动节。用户决定撤掉内嵌后端（第二阶段），只保留 patchelf。
