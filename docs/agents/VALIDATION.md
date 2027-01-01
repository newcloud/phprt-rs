# 改完 recipes 怎么验收

本页是 [PLAYBOOK.md](PLAYBOOK.md) 第 4～6 步的展开。没有跑完这里的检查，不要把改动说成
完成；`audit` 不通过、`plan` 有冲突或 `install` 失败都算没做完。

相关文档：[README.md](README.md)（生效 recipes 和硬规则）、[PLAYBOOK.md](PLAYBOOK.md)
（执行步骤）、[EXAMPLES.md](EXAMPLES.md)（可复制的完整示例）；设计依据见
[../design/RECIPES.md](../design/RECIPES.md)、[../design/CONTRACT.md](../design/CONTRACT.md)
和 [../design/FEATURES.md](../design/FEATURES.md)。

## 1. 必跑命令

按顺序跑，前一条失败就不要跳到下一条。

```bash
phprt audit <安装目标>@<系列>
phprt plan <安装目标>@<系列>
phprt install <安装目标>@<系列>
```

### 1.1 audit

```bash
phprt audit php@8.5
phprt audit php@8.5 --json
phprt audit nginx@1.29
```

- 上游选项必须全部处置成 `configure`、`feature 名字` 或 `ignored: 理由`；
- 有「未处理」，或 `ignored` 写了上游不存在的选项，退出码 1；
- 源码还没解压时，该组件算未审计，同样退出码 1；先跑一次 `install` 让源码落到
  `.phprt/build/`，再 audit；
- 产品 profile 的 `audit = "none"` 时（如 nginx）不要求盘点组件选项。

`audit` 只读源码和 recipe，不写 state，也不会因为方案没装过就跳过。

### 1.2 plan

```bash
phprt plan php@8.5
phprt plan php@8.5 --json
phprt plan php@8.5 --component swoole=version:6.2
phprt plan php@8.5 --component swoole=version:6.3
```

`plan` 不写 state，用来提前暴露：

- catalog 缺线：`「swoole」没有版本线 6.3（可用：...）`；
- 线不支持当前产品：`swoole 4.8 不支持产品 8.5（可用：6.2）`；
- feature 的产品 / 依赖条件不满足；
- 宿主缺构建命令（`plan` 不失败，在 `host commands` 段列出）；
- 依赖闭包、拓扑顺序和最终构建参数。

组件按版本线分 Star 时（如 `swoole`），确认 `line` 对应的 `configure` / `needs` 行为
与 `package.toml` 的 `[compat.<线>].recipe` 指向的 Star 一致；Bundle 顶层写法不变。

确认输出的版本线、补丁、依赖和 domain 默认值都符合预期，再进入构建。

### 1.3 install

只改了依赖库时，用单独安装验收这个库（不建安装树、不写 state）：

```bash
phprt install --type=runtime-lib openssl@3.5 --feature zlib --no-refresh
phprt install --type=runtime-lib openssl@3.5 --feature zlib --lib-variant static --deps-variant static --no-refresh
```

- 输出末尾的「安装后检查」必须 0 条违规：RPATH 含自己的 `lib`、没有 `DT_RUNPATH`、闭包依赖
  解析到 opt 前缀、static 依赖没有出现在 `DT_NEEDED` 里（[USER.md](../manual/USER.md) §4.9）；
- 只查这次真正编译的条目；要重查就删掉 `.phprt/opt/` 下对应目录；
- 多个产品实例或构建矩阵放在空间够的目录：`/tmp` 常是内存盘（这台机器 16G tmpfs，
  一个带 libvips 的 PHP 实例连构建目录约 3G），先 `df -h` 看剩余空间；
- 这一步不能代替产品验收：改了组件、产品 bundle 或消费方约束时继续装产品。

```bash
phprt install php@8.5
phprt install nginx@1.29
```

`install` 才做下载、解压、编译、安装和写 state。失败时：

1. 看命令最后一段错误和构建日志末尾（`.phprt/build/logs/`）；
2. 不要改 `state.json`、不要手工往安装树塞 `.so` 或 ini；
3. 修 recipe 或配置后，从 `audit` / `plan` 重新跑。

## 2. 组件验证

### 2.1 方案和状态

```bash
phprt show <安装目标>@<系列>
phprt show <安装目标>@<系列> --installed
phprt show <安装目标>@<系列> --pending
```

- `--installed` 只看已装；
- `--pending` 只看方案里有、磁盘上还没装好的；
- `show` 反映方案和安装状态，不替代运行目标二进制。

### 2.2 PHP

```bash
./myphp-8.5 -v
./myphp-8.5 -m | grep -w <扩展名>
./myphp-8.5 -i | grep -i '<配置项>'
./myphp-8.5 -r 'echo PHP_VERSION, PHP_EOL;'
```

- 静态扩展编进 `bin/php`，`-m` 直接能看到；
- shared 扩展要确认 `.so` 和 `etc/conf.d/*.ini` 都存在，且 `-m` 真的加载；
- 改依赖线后，用 `php -i` 或 `-r` 查实际链接的库版本，不要只看 `plan`。

### 2.3 nginx

```bash
phprt show nginx@1.29
NGINX=$(ls -d .phprt/nginx-1.29.* | head -1)
"$NGINX/sbin/nginx" -V
ls "$NGINX/modules/"
```

`-V` 看 configure 参数和版本；`modules/` 看 dynamic 模块是否生成。nginx 不生成
`myphp` 那样的入口，用安装树里的 `sbin/nginx`。

### 2.4 安装后动作

改过 `post_install` 时，额外检查文件是否真的写进安装树：

```bash
ls .phprt/php-8.5/etc/
ls .phprt/php-8.5/etc/conf.d/
test -f .phprt/php-8.5/etc/ssl/cert.pem
```

不要用“recipe 里写了”代替实际文件检查。

### 2.5 包内 `share/` 使用材料（可选）

包内 `share/` 是可选的知识留存方式，不是每个改动都必须创建。如果本次写了 `share/`，
可以按 [ADD-RECIPE.md](../design/ADD-RECIPE.md) §1.1 自查：

```bash
ls packages/product/<产品>/share/
ls packages/components/<产品>/<名字>/share/
ls packages/dep/<名字>/share/
ls packages/tools/<名字>/share/
```

- 文件在对应包自己的 `share/` 下，通常只写本包内容，避免把其它产品 / 组件 / 依赖库 /
  工具的配置混写进来；
- 有 `NOTES.md` 时，确认写清了安装、配置、边界、变体 / 补丁差异（工具适用）和实测结果；
- 如果有 `.example` 配置模板，占位符（如 `@TREE@`、`@WORK@`、`@PORT@`）可替换，渲染后
  能通过对应工具检查（systemd unit 可用 `systemd-analyze verify`）；
- 如果有测试脚本，确认可执行并实际运行通过；通常使用临时目录 / 端口和独立实例，
  退出时清理，不改动现有实例、宿主 `/etc` 或系统 unit 目录；
- 如果记录了 systemd / 运行时库接入，可确认模板包含 service / drop-in /
  `EnvironmentFile`、`LD_PRELOAD` / `MALLOC_CONF` 等实际配置，以及验证结果
  （如 `/proc/<pid>/maps`、`jemalloc_detected`）；
- 未实测或受限项写入 `NOTES.md` 并在汇报中说明。

## 3. 离线与只下载

### 3.1 只验证下载

```bash
phprt install php@8.5 --downloads
phprt install nginx@1.29 --downloads
```

`--downloads` 只取源码，不解压、不编译、不写 state。适合先确认地址和 sha256 可用。

### 3.2 离线验证

```bash
phprt install php@8.5 --offline
phprt install php@8.5 --component swoole --offline
```

缓存齐全时，`--offline` 应完成下载、解压、编译和写 state；缓存缺包时报
`离线模式，缓存里没有这个文件`。不要用离线失败去判断 recipe 有错，先确认缓存。

### 3.3 代理只影响下载

```bash
phprt install php@8.5 --downloads --proxy http://127.0.0.1:8080
```

代理不写进构建签名，也不改变选线。代理成功不等于构建成功，后面仍要跑完整的
`audit` / `plan` / `install`。

## 4. 失败判定

| 现象 | 判定 | 处理 |
| --- | --- | --- |
| `audit` 退出 1，提示 N 项未处理 | 没做完 | 按 [FEATURES.md](../design/FEATURES.md) 处置选项 |
| `plan` 报约束冲突 / 版本线不支持产品 | 改错层或线不兼容 | 改 recipe 约束或换线，不要删约束 |
| `plan` 报 source 没有线 | 漏加版本数据 | 补对应包 `source.toml`，旧补丁保留 |
| `install` 报宿主缺命令 | 环境问题 | 按提示安装；不要改 recipe 绕过 |
| 下载失败 / sha256 不匹配 | 地址或校验值错 | 改 `source.toml`；sha256 必须重算 |
| 构建日志末尾报编译器错误 | recipe 或上游不兼容 | 修 `configure` / feature / 版本线；不要伪造成功 |
| `install` 失败后 state 没变 | 预期行为 | 修好后重跑，不要手改 state |
| `add` 报 ini 已存在 | 现场冲突 | 先确认是不是用户文件；`--force` 只在明确要覆盖时用 |
| `remove` 报 ini 被改过 | 现场冲突 | 让用户确认；不要直接删文件 |

只要有一条失败，汇报时写清失败的命令和原始错误，不要用“基本完成”“应该没问题”带过。

## 5. 必须停下来问用户的情况

遇到下面任一情况，先停止改动并说明原因，得到确认再继续：

1. 需要新增一条**没有通过构建验证**的版本线；
2. 需要改 phprt 的 Rust 源码、CLI 参数或 state 格式；
3. 需要直接改 `.phprt/` 安装树、`state.json`、已编译产物或生成的 ini；
4. 需要删除用户已有的组件、扩展或源码目录；
5. 需要修改发行包里的全局 recipes（会影响这台机器上的其它项目）；
6. 需要覆盖用户改过的 ini，或执行 `--force` / `install --reinstall` / `install --reset`；
7. 需求本身有歧义，无法从现有 recipe / 设计文档推出唯一做法。

能按现有契约直接决定的事不要反问，例如组件对必需依赖的关系；只有会影响外部行为、
又没有现成依据的决策才需要用户确认。
