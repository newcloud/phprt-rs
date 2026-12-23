# 2026-12-23 18:30 最小 OCI 运行镜像验证

验证通过 `phprt build php@8.5` 从安装树产出最小 OCI 镜像，并用 podman 运行。

## 改动

- `packages/defs.star`：新增 `image(entrypoint, env, workdir, ports, config)` 与
  `product_profile(image=...)` / `extend_profile(image=...)`。
- `src/recipe.rs`：`Profile.image: Option<ImageSpec>`，校验入口、端口、环境变量和配置覆盖。
- `packages/product/php-8.5/_profile.star` + `image.ini`：PHP 8.5 CLI 的镜像声明和覆盖层。
- `src/image.rs`：从已安装树按 ELF `DT_NEEDED` / `rpath`、`etc/**/*.ini` 扩展和配置
  覆盖生成最小清单；从宿主或 `buildimages` 缓存解析同源 glibc；写出可复现的 OCI
  layout `image.tar`、`manifest.json`；`--load` 调 podman / docker。
- `src/elf.rs`：读取 `PT_INTERP`。
- `src/main.rs`：新增 `build` 子命令。

## 验证

1. 仓库现有 `.phprt/php-8.5` 最小安装（`--disable-default-component all`，只有核心
   模块）：`phprt build php@8.5` 生成 11 个文件、约 5.9 MB `image.tar`；`podman load`
   后 `podman run --rm php:8.5.13 --version`、`-m`、`-r` 正常；`display_errors` 为 Off，
   配置文件指向 `/opt/php-8.5.13/etc/php.ini`。
2. 临时根 `/tmp/opencode/php-min-ffi` 用 `--disable-default-component all --component ffi
   --sapi cli --offline --no-refresh` 编译最小 PHP + 共享 `ffi.so` + `libffi`；生成
   14 个文件镜像，镜像里 `extension_loaded("ffi")` 为 true，`FFI::cdef` 调用 libc
   `strlen("hello")` 返回 5。
3. 同一 tag 连续生成两次 `sha256sum` 一致（`php:loadtest`）。
4. `--runtime-base scratch` 报错；`--runtime-base bfc36aecdece`（Debian 13 glibc 2.41）
   因比宿主 Fedora 43 glibc 2.42 旧而报错；`--runtime-base fedora43` 成功并能被 podman 运行。
5. `--load` 实际执行 `podman load -i`，随后 `podman run --rm php:loadtest` 正常。
6. 非法 `--tag 'bad tag'` 报错；未声明 `image(...)` 的 `php@8.6` 提示没有声明。

没测：nginx / fpm / cgi / embed 入口、其他产品和 PHP 系列、compose、`plan --json` 的
`image` 段、运行时非 root / read-only、自动拉取 runtime base 镜像。
