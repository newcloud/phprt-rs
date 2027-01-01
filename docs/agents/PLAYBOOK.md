# 改 recipes 的执行步骤

本页是 [README.md](README.md) 的操作版：先按标准流程走，再按任务查对应的分步 playbook。
完整命令和预期输出见 [EXAMPLES.md](EXAMPLES.md)，验收标准见 [VALIDATION.md](VALIDATION.md)。

## 1. 标准流程

### 第 1 步：确认目标和生效 recipes

先问清楚要改哪个产品、哪个系列、期望结果是什么。然后确认目录：

```bash
phprt list
phprt show <安装目标>@<系列>
phprt plan <安装目标>@<系列>
```

`plan` 会显示当前选中的版本线、具体补丁、依赖和构建参数。先看清现状，再决定改哪一层。
同时按 [README.md](README.md) 第 1 节确认本次生效的资源根（`packages/` 与 `bundles/`），
不要改错副本。

### 第 2 步：判断属于哪类改动

| 现象 | 改动类型 | 主要文件 |
| --- | --- | --- |
| 要装一个还没选的组件 | 加组件 | `components/` + bundle preset |
| 已选组件要开 / 关编译开关 | 改 feature | bundle preset 或组件 recipe |
| 要换依赖库版本 | 换默认线 | bundle `[deps]` |
| 要新增可选版本 | 加线 | 包的 `source.toml` + 消费方 `package.toml` |
| 只是上游出了新补丁 | 升补丁 | `source.toml` |
| 下载地址变了 | 换源码 | `source.toml` |
| 首次安装就要带上某组件 | 改默认集 | `[component_options]` + `[default_components]` |
| 构建后要写文件、建目录 | 安装后动作 | 产品 `_profile.star` 的 `post_install` |

一次只做一类改动。混着改会让失败时无法判断是哪一层的问题。

### 第 3 步：只改对应文件

按上表改，遵守 [README.md](README.md) 第 3 节的硬规则。改之前先看目标文件的现有写法，
沿用同样的字段和注释风格，不要顺手重构无关部分。

### 第 4 步：先跑 audit 和 plan

```bash
phprt audit <安装目标>@<系列>
phprt plan <安装目标>@<系列>
```

- `audit` 必须清零；有未处理的上游选项就先处置，不要进入构建。
- `plan` 必须能解析出预期版本线、补丁和依赖闭包；约束冲突、catalog 缺线在这里就会报。

### 第 5 步：跑 install 验证

只改了依赖库（`packages/dep/<名>/` 的 recipe 或 `source.toml`）时，先单独装这个库，不用为它
编整个产品：

```bash
phprt plan    --type=runtime-lib <包>@<线>
phprt install --type=runtime-lib <包>@<线> --no-refresh
phprt install --type=runtime-lib <包>@<线> --lib-variant static --deps-variant static  # 改了 static 变体时
```

它只把这个库和它的依赖闭包编进 opt，装完自动做依赖隔离检查（[USER.md](../manual/USER.md)
§4.9）。feature 默认值只取 Platform Bundle `[dep_options]`，不含产品 bundle 的默认值；
要测某个 feature 用 `--feature`。改动涉及产品或组件（组件 recipe、产品 bundle、消费方
`package.toml`）时，仍要装产品：

- 逐个测 feature：每次只开这一个，写 `--feature=-*,<名>`（`-*` 先清空默认，得到精确集合）。
  只写 `--feature=<名>` 是在默认上再加，默认已开时结果不变。
- 批量跑时把每次的 build_id（输出里 `[deps] <包> ... build_id=`）列出来，确认每次都不同；
  相同说明参数没生效，复用了同一个 opt 条目，安装后检查也不会再跑。

```bash
phprt install <安装目标>@<系列>
```

真正下载、解压、编译并写 state。失败时先看日志末尾和错误信息，不要改 `state.json` 绕过。
只想验证下载时加 `--downloads`；缓存齐全时加 `--offline`。

### 第 6 步：运行目标并汇报

```bash
phprt show <安装目标>@<系列> --installed
./myphp-8.5 -m          # PHP
./myphp-8.5 -v
NGINX=$(ls -d .phprt/nginx-1.29.* | head -1)
"$NGINX/sbin/nginx" -V  # nginx
```

汇报内容按 [README.md](README.md) 第 7 节：改了哪些文件、跑了哪些命令、实际输出是什么。
没有实际输出就不要写“应该成功”。

## 2. 分步 playbook

### 2.1 加一个已有 recipe 的扩展

对应 [EXAMPLES.md](EXAMPLES.md) 例 1。

1. `phprt plan php@8.5`，确认当前组件集合和依赖。
2. 确认组件 recipe 存在，且 `LINES` 覆盖当前系列。
3. `phprt add php@8.5 <组件>`；安装时一并选择用 `phprt install php@8.5 --component <组件>`，
   成功后写入最终 state；只先验证求解一次用 `phprt plan php@8.5 --component <组件>`。
4. `phprt show php@8.5 --installed`。
5. `./myphp-8.5 -m | grep -w <组件>`。

`install` / `update` 的 `--component` 会写进最终 `state.components`；只预览、不改方案用
`plan --component`。

### 2.2 把 bundled 扩展改成 shared

对应 [EXAMPLES.md](EXAMPLES.md) 例 2。

1. `phprt plan php@8.5`，确认组件当前的 mode。
2. 当前项目改：`phprt add php@8.5 '<组件>=mode:shared'`；要改默认集：在 bundle 的
   `[component_options.<组件>."<作用域>"]` 写 `mode = "shared"`。
3. `phprt install php@8.5`（如果只改了 bundle，且项目已有 state，需要 `add` 或重新建项目）。
4. `phprt show php@8.5`，确认 mode。
5. `./myphp-8.5 -m` 和安装树里的 `.so` 都要检查。

bundled 组件没有独立版本线；不要在 bundle 顶层写它的版本。

### 2.3 换依赖默认线

对应 [EXAMPLES.md](EXAMPLES.md) 例 3。

1. 确认新线在 `source.toml` 存在。
2. 确认消费方 recipe 的 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 允许这条线。
3. 改 bundle 的 `[deps]` 一行。
4. `phprt plan php@8.5`，看选中的线和补丁。
5. 先 `phprt install --type=runtime-lib <包>@<新线>` 确认新线能编、能过隔离检查；再
   `phprt install php@8.5`，运行二进制确认库版本。

不要为了让冲突消失而删约束；冲突说明某条线本来就不该用。

### 2.4 新增组件版本线

对应 [EXAMPLES.md](EXAMPLES.md) 例 4。

1. 在对应包的 `source.toml` 加这条线的补丁数组，填真实 `version` / `url` / `sha256` 和 `[upstream]`。
2. 在组件 recipe 的 `LINES` 加线，写清支持的产品系列和需要的依赖线。
3. 如果是 bundled 组件，改 `PRODUCT_LINES` 或 `PRODUCT_DEP_LINES`。
4. 不设默认时不要动 bundle；要设默认才改 bundle。
5. `phprt audit`、`phprt plan`，用 `--component <组件>=version:<线>` 验证。
6. `phprt install` 通过后才算这条线可用；失败就回滚，不要留下未验证的线。

新线必须有 catalog 地址并通过构建。不能只写 `LINES` 让 `plan` 通过。

### 2.5 给 nginx 加模块

对应 [EXAMPLES.md](EXAMPLES.md) 例 5。

1. `phprt plan nginx@1.29`，确认现有模块和依赖。
2. 已有 recipe：`phprt add nginx@1.29 <模块>`。
3. 新模块：先写 `components/nginx/<名字>.star` 和 catalog 线，再 `add`。
4. `phprt install nginx@1.29`。
5. `ls .phprt/nginx-1.29.*/modules/`，再用安装树的 `sbin/nginx -V` 确认。

动态模块不需要重编 nginx 本体；static 模块要，命令会提示重编代价。

### 2.6 改下载源或代理

对应 [EXAMPLES.md](EXAMPLES.md) 例 6。

1. 先判断是单次网络问题还是源码地址变了。
2. 单次：`phprt install ... --downloads --proxy <URL>`。
3. 项目级镜像：改 `phprt.local.toml` 的 `enable_github_proxy_download` / `proxy_urls`。
4. 源码地址：只改对应包 `source.toml` 的 `url`，按跳转规则写最终地址；`sha256` 不变就不要动。
5. `phprt install ... --downloads` 验证缓存和校验。
6. `phprt plan` 确认选线没有变化。

代理配置不改变版本和构建签名；不要为了换下载源去改 recipe 的构建参数。

### 2.7 加默认组件并配置默认 Options

对应 [EXAMPLES.md](EXAMPLES.md) 例 7。

1. 在 `[component_options.<组件>."<作用域>"]` 写组件被选中时的默认 `mode` / `features` / `deps`。
2. 在 `[default_components]` 写 `组件 = {}`，不要写内联 Options 或旧 `ref`。
3. 确认 `[default_components]` 是文件最后一个表。
4. 新项目：`phprt plan php@8.5`、`phprt install php@8.5`。
5. 已有项目：`phprt add php@8.5 <组件>`，因为默认集只在首次安装时 seed。
6. `phprt show php@8.5` 和 `./myphp-8.5 -m` 验证。

`[component_options]` 本身不会让组件默认安装；只写 Options 不写 `[default_components]`，组件仍然不会出现。

### 2.8 固定同线兼容补丁（pin）

`pin` 只用于确有特殊兼容原因的依赖库，不能当成让测试通过的手段。按以下顺序确认：

1. **先查是不是真的只能固定旧补丁**：看上游版本要求、configure 检查或实际编译错误，
   确认当前线内最新补丁确实不兼容目标系列；再查 `source.toml` 里有没有其他可用的兼容
   版本线。有可用线就换线，不 pin。
2. **不要用删版本 / 改约束绕过**：不得删除 catalog 里的新补丁、修改版本数据或放宽约束
   来让 `plan` / `install` 通过。
3. **只 pin 同线内兼容补丁**：确认 `source.toml` 已有该旧补丁后，在受影响系列的 Bundle
   写 `{ version = "<线>", pin = "<补丁>" }`，并紧邻写注释，说明：
   - 最新补丁为什么不兼容（具体版本要求或错误）；
   - 目标系列为什么不能换到其他线；
   - 为什么 pin 的旧补丁兼容；
   - catalog 仍保留新补丁给哪些系列。
4. **限定范围**：只改确实受影响的系列，不做全系列 / 全局 pin；同一产品系列默认 Bundle
   与变体 Bundle 需要固定到同一兼容补丁时保持一致。
5. **验证并汇报**：用 `phprt plan` 确认解析到预期补丁，对受影响系列实际构建验证；汇报
   时单列 pin 理由、位置和 `plan` 结果，方便 review 判断不是为测试通过临时添加。

### 2.9 可选：把本次积累的知识留在各自包内 `share/`

如果这次新增了产品、组件、依赖库、工具，或增加了运行配置 / 启动方式 / 运行时库 /
systemd 集成，并且有值得以后回顾的内容，可以参考
[ADD-RECIPE.md](../design/ADD-RECIPE.md) §1.1 把这些知识留在对应包的 `share/`。
**这是可选做法，不是强制要求**；目的是让配置、补丁 / 变体差异、踩坑和验证结果跟着
包走，以后人或 agent 直接能查到，减少重复摸索：

1. 可按包类型选择目录（建议各包写自己的内容，避免混写）：
   - 产品：`packages/product/<产品>/share/`（产品级启动 / 服务配置）
   - 组件：`packages/components/<产品>/<名字>/share/`（组件级配置 / 集成）
   - 依赖库：`packages/dep/<名字>/share/`（库链接 / 加载 / 选项示例）
   - 工具：`packages/tools/<名字>/share/`（补丁 / 变体 / 版本差异与验证记录，
     如 meson 打补丁与不打补丁两类的适用条件）
   例如 PHP 的 `share/` 或手册通常只写 PHP，不写 GreatSQL 的 my.cnf / systemd。
2. 可写 `NOTES.md`：安装历史 / 命令、配置方法、边界和常见坑、变体或补丁选择依据、
   实测结果、未验证项。
3. 可把配置写成 `.example` 模板（工具没有额外配置时可只写 `NOTES.md`），占位符用
   `@TREE@`、`@WORK@`、`@PORT@` 等，写清复制到哪个路径、要替换什么。涉及 systemd 时
   可包含 service、多实例 service、drop-in 或 `EnvironmentFile` 模板；涉及 jemalloc /
   其他运行时库时可写出 `LD_PRELOAD`、`MALLOC_CONF` 和对应配置项示例。
4. 可写可运行测试脚本（`test.sh` / `*-test.sh` / `demo.sh`）：临时目录和端口，
   启动独立实例，验证真实配置 / 功能（systemd unit 可先 `systemd-analyze verify`，运行时
   库可检查 `/proc/<pid>/maps` 等），退出清理；尽量不改动现有服务或宿主 `/etc`。
5. 如果写了脚本，建议用安装树实际运行并通过，把命令、输出、限制写入
   `share/NOTES.md` 和汇报；对外手册只保留用户需要的索引或摘要，配置细节与脚本以
   包内 `share/` 为准。

## 3. 结论汇报清单

（按 [README.md](README.md) 第 7 节和 [VALIDATION.md](VALIDATION.md) 检查；如果本次
写了 `share/` 材料，可附上文件清单和测试脚本实际输出。）
