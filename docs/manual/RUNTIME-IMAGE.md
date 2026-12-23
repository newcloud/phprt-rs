# 最小 OCI 运行镜像

`phprt build <安装目标>@<系列>` 从已经安装好的产品树产出能直接运行的最小 OCI 镜像。
当前只实现了 PHP 8.5 CLI 的 `build` 路径；其他产品需要产品 recipe 自己声明 `image(...)`。
构建环境用的 OCI 镜像见 [OCI.md](OCI.md)。

## 1. 命令

```bash
phprt install php@8.5 --disable-default-component all --sapi cli
phprt build php@8.5
```

输出：

```text
镜像：php:8.5.13
产物：.phprt/images/php-8.5.13
  image.tar
  manifest.json
  清单：11 个文件，image.tar 5935104 字节

运行：
  podman load -i .phprt/images/php-8.5.13/image.tar
  podman run --rm php:8.5.13 <参数>
（文件清单：.phprt/images/php-8.5.13/manifest.json）
```

- 需要该系列已经 `install` 完成；不重新下载、不重新编译。
- 默认 tag 是 `<安装目标>:<安装版本>`（PHP 8.5.13 是 `php:8.5.13`），产物目录名把
  tag 里的 `/`、`:` 换成 `-`。
- `--tag <TAG>` 覆盖镜像 tag 和产物目录名；非法字符直接报错。
- `--runtime-base <镜像>` 指定运行 base；本地没有时先
  `phprt buildimages add <镜像>`，不在 `build` 里联网拉取。
- `--load` 调用 `podman load -i`（找不到 podman 时用 `docker load -i`）导入生成的
  `image.tar`。
- 产物目录在项目工具目录下：本地是 `.phprt/images/<目录名>/`，全局是
  `<prefix>/images/<目录名>/`。

## 2. 镜像内容

镜像不拷贝整棵安装树，按清单正向选文件：

1. `image.entrypoint` 里落在安装树内的文件（PHP CLI 是 `bin/php`）；
2. 安装树的 `etc/`（`php.ini`、`conf.d/*.ini`、CA 证书等）；
3. `etc/**/*.ini` 里 `extension=` / `zend_extension=` 指向的 `.so`；这些 `.so`
   递归读取 `DT_NEEDED` 和 `$ORIGIN` 相对 rpath，从安装树 `lib/phprt` 带上需要的共享库
   （包括符号链接目标）；
4. `image.config` 的覆盖文件（见第 3 节）；
5. 生成的 `/etc/passwd`、`/etc/group`，以及 mode `1777` 的 `/tmp`；
6. 入口和扩展 ELF 的 `DT_NEEDED` 递归解析到运行 base 时，只带实际需要的 glibc 家族
   文件与动态加载器。

不带 `include/`、`bin/phpize`、`bin/php-config`、`phpdbg`、man、静态库和未启用的扩展。
`manifest.json` 记录每个文件的路径、sha256、来源（`tree` / `base` / `config` /
`generated`）和 `needed_by`；缺少任何 `DT_NEEDED` 时会直接报错，不去容器里试。

树整体放在 `/opt/<安装目标>-<版本>/`，例如 `/opt/php-8.5.13/`。安装树的 rpath 都是
`$ORIGIN` 相对路径，所以不需要重编。

## 3. 配置覆盖与运行时环境

产品 profile 的 `image(...)` 声明镜像入口、环境、工作目录和配置覆盖：

```python
image = image(
    entrypoint = ["{tree}/bin/php"],
    env = {
        "PATH": "{tree}/bin",
        "PHPRC": "{tree}/etc/php.ini",
        "PHP_INI_SCAN_DIR": "{tree}/etc/conf.d",
        "SSL_CERT_FILE": "{tree}/etc/ssl/cert.pem",
    },
    workdir = "/",
    config = {
        "etc/conf.d/00-image.ini": "image.ini",
    },
)
```

- `entrypoint` 是 exec 数组，支持 `{tree}`。
- `env` 的 key 是环境变量名，value 支持 `{tree}`；镜像里写的是绝对路径，不依赖 shell。
- `workdir` 为空时用 `/`。
- `config` 是「镜像内路径 → 产品目录下的文件名」；模板支持 `{tree}` 和
  `{extension_dir}`。`extension_dir` 取安装树 `lib/php/extensions/` 下的第一个目录，
  没有时用 `{tree}/lib/php/extensions`。
- 覆盖只写进镜像里的树层，宿主安装树不变。

PHP 8.5 的 `image.ini` 在基础配置上关闭 `display_errors`，并设置 `extension_dir`；
`php.ini` 和 `etc/conf.d/` 由安装树原样进镜像。

## 4. 运行 base 与 glibc

运行 base 必须和产出二进制的 glibc 同代，否则会缺 `GLIBC_2.xx`：

- 宿主构建（state 没有 OCI 构建环境）：运行 base 直接用宿主的动态加载器和 glibc
  家族文件，和宿主编译器同源。
- OCI 构建（state 有 `build.image`）：从同一个
  `~/.local/share/phprt/buildimages/` 缓存镜像的 rootfs 里解析动态加载器和 glibc 文件，
  不手写文件列表。
- `--runtime-base <镜像>`：显式指定缓存的构建镜像（digest / digest 前缀 / 别名 / 引用）；
  phprt 比较 base 与构建环境里动态加载器的版本，比构建环境旧就报错。
- `--runtime-base scratch` 直接报错：没有 glibc，动态链接的 PHP 起不来。
- 不在缓存里的镜像会提示先 `phprt buildimages add <镜像>`，不在 `build` 里联网拉取。

## 5. OCI 输出与可复现

`image.tar` 是未压缩的 OCI image layout tar；内含 `oci-layout`、`index.json` 和
`blobs/sha256/*`：

- 两层：base 层（裁剪的 glibc 家族）和树层（安装树文件、覆盖配置和生成文件）；
- 层用 gzip 压缩，mediaType 为 `application/vnd.oci.image.layer.v1.tar+gzip`；
- tar 内按路径排序，uid/gid 为 0，mtime 为 0；目录和可执行文件 `0755`，普通文件
  `0644`，符号链接保留链接本身；
- 相同的安装树、base 和 `--tag` 重复构建得到字节一致的 `image.tar`；改变 `--tag`
  会改变 `index.json` 里的镜像引用名，所以 tar 字节不同；
- `index.json` 的 `org.opencontainers.image.ref.name` 写入 tag，`podman load` 后就是
  `localhost/<tag>`；镜像 config 带 `org.phprt.product` / `org.phprt.version` label。

## 6. 当前限制

- 只有 `packages/product/php-8.5` 声明了 `image(...)`；其他产品、PHP 其他系列和
  fpm / cgi / embed 入口还没有声明。
- 不支持 compose / 端口映射（`ports` 可以解析校验，但还不生成 `compose.yml`）。
- 不生成 Dockerfile；不推 registry；不做多架构、非 root 运行或 `--read-only` 支持。
- `--runtime-base` 只查本地 `buildimages` 缓存，不自动拉取。
- `plan --json` 还没有 `image` 段。
