# 运行镜像（OCI 产出）剩余方案

状态：方案，未实现。已于 2026-12-23 落地的最小命令、文件清单、runtime base 裁剪、
OCI tar 和 `--load` 见 [manual/RUNTIME-IMAGE.md](../manual/RUNTIME-IMAGE.md)；
本文只保留尚未实现的部分。

## 未实现部分

1. **按选中 target 生成入口**：`entrypoint` 和端口跟 PHP 的 `sapi` 选择联动；当前
   profile 只声明了 CLI 的 `{tree}/bin/php`，fpm / cgi / embed 还没有入口。
2. **其余产品和系列**：nginx、GreatSQL、FrankenPHP、PHP 7.4～8.6 其余系列还没有
   `image(...)` 声明；每个产品要有自己的入口、env、config 覆盖和生成文件。
3. **compose 与端口提示**：按 `image.ports` 生成 `compose.yml`，`UP` / `run` 提示
   随产品入口变化；当前 PHP CLI 没有端口，只打印通用 `podman run` 提示。
4. **`plan --json` 的 `image` 段**：预览入口、端口、文件清单和大小估算；当前只读
   安装后的树生成镜像，没有在 `plan` 里暴露。
5. **runtime base 自动拉取**：显式 `--runtime-base` 目前要求镜像已在
   `buildimages` 缓存，缺失时提示先 `phprt buildimages add`；方案允许按 digest 从
   registry 取。
6. **附加字段和运行形态**：`cmd` / `stopsignal` / `healthcheck`、非 root 运行、
   `--read-only`、`--force` 重新生成等。
7. **`oci-spec` 类型**：当前 OCI JSON 由 `serde_json` 直接写出；若要引入
   `oci-spec` 只改序列化层，不改变文件清单和层语义。

原方案中「用包管理器要文件列表裁剪 base」已由实际实现取代：按 ELF `NEEDED` 和
动态加载器解析同源 base 文件，结果一致且不依赖 base 里有包管理器。
