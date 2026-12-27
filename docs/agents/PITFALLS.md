# recipes 常见错误

本页列用户项目里的 agent 改 `packages/`、`bundles/` 时最常见的错误。每条按
「症状 / 正确做法」写；先读 [README.md](README.md) 的硬规则和资源根定位，再按
[PLAYBOOK.md](PLAYBOOK.md) 执行、按 [VALIDATION.md](VALIDATION.md) 验收。

模型依据见 [../design/RECIPES.md](../design/RECIPES.md)，字段细节见
[../design/CONTRACT.md](../design/CONTRACT.md)，版本线和补丁规则见
[../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)。

## 1. 把补丁号写进 recipe 或 bundle

**症状**

在 `products/`、`components/`、`dep/` 或 `bundles/` 里写 `version = "8.5.13"`、
`openssl = "3.5.9"` 这类补丁号。`plan` 找不到对应记录，或者 catalog 升补丁后方案不跟着走；
显式安装旧补丁、`--lock`、`scheme --lock` 也无法按数组取源码。

**正确做法**

补丁号只写在 `packages/**/source.toml` 的补丁数组里。recipe 和 bundle 只写版本线
（如 `8.5`、`3.5`），具体补丁由 catalog 决定；默认取数组里版本最大的补丁。
确实要装旧补丁时，用 `产品@补丁`、`version:` 或锁文件按版本取，不要改 recipe 的线。
详见 [../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)。

## 2. 把默认线写进每个系列，而不是 bundle

**症状**

同一个默认依赖线在多个 `bundles/product/<产品>/<产品>@<系列>.toml` 或组件 recipe 的约束里重复写。
新系列容易漏写，旧系列升级时要改很多处；组件 recipe 里的默认值还会和 bundle 的默认值
不一致，`plan` 选出的线和预期不同。

**正确做法**

默认版本线只写在 bundle：组件默认线写 bundle 顶层，依赖默认线写 `[deps]`。
组件 recipe 只声明「允许 / 不允许哪些线」的事实，不写默认值；某系列与某条线不兼容时，
把例外写进约束并注明原因。PHP 的默认 ICU、OpenSSL 等线都遵循这一处默认。详见
[../design/RECIPES.md](../design/RECIPES.md) 和 [../design/CONTRACT.md](../design/CONTRACT.md)
的 bundle 字段表。

## 3. 为「恰好剩一条」而隐式选线

**症状**

constraints 收得很窄，`plan` 显示「自动使用唯一可用线」。当时能构建，但以后新增一条
同系列可用的线，默认值就可能悄悄变化；或者为了让冲突消失而删约束，把本来不兼容的线
放进方案。

**正确做法**

在 bundle 写明确默认；约束只写例外和事实上不允许的组合。看到「自动使用唯一可用线」时，
要么补 bundle 默认，要么把约束收敛成只写例外，不要依赖「只剩一条」来选线。
默认值和约束的判据见 [../design/FEATURES.md](../design/FEATURES.md) 与
[../design/SOLVER.md](../design/SOLVER.md)。

## 4. 用 --component 验证却不了解它会落盘

**症状**

用 `phprt install php@8.5 --component swoole` 做一次验证，以为只是临时选择；
但 `install` / `update` 成功后组件已经写进 `state.components`，下一次不带 `--component`
执行仍会保留它。

**正确做法**

`install` / `update` 的 `--component` 会写进最终方案；只预览、不改 `state.components`
用 `phprt plan <安装目标>@<系列> --component <组件>`。要增量持久加入当前项目并用
`phprt add <安装目标>@<系列> <组件>`；移除用 `phprt remove`。完整对照见
[EXAMPLES.md](EXAMPLES.md) 和 [PLAYBOOK.md](PLAYBOOK.md)。

## 5. 直接改 .phprt、state.json 或安装树

**症状**

构建失败后手工改 `.phprt/<安装目标>-<系列>/state.json`、往安装树塞 `.so` / ini、删
`.phprt/build/` 里的文件来「绕过」错误。下一次 `install` / `update` 覆盖改动，
state 和磁盘不一致；`remove` 还会因为 ini 被改过而拒绝。

**正确做法**

`.phprt/` 是构建结果，不是输入。改 recipe、bundle、catalog 或项目配置，然后重新跑
`audit` / `plan` / `install`；要增删组件用 `add` / `remove`。确实需要手工改安装树、
state 或覆盖用户 ini 时，先停下来问用户。规则见 [README.md](README.md) 第 2 节。

## 6. feature 和 target 混淆

**症状**

把 sapi、线程模型或兼容性判断写进 `target(ctx)`；或者把上游 `configure` 开关只写成
`target` 参数，导致 `audit` 里没有处置、bundle 也无法按 feature 选择。改一个 feature
时以为会重编所有节点，或者反过来以为 `target` 能决定兼不兼容。

**正确做法**

`target(ctx)` 只写构建参数，不判断兼容性；能不能配用 `requires` / `LINES` 表达。
上游开关按 [../design/FEATURES.md](../design/FEATURES.md) 盘点后放进 `configure`、
`features` 或带理由的 `ignored`。sapi、线程模型这类产品级选择属于 domain，不是组件
feature；段声明和默认值见 [../design/DOMAIN.md](../design/DOMAIN.md)。

## 7. 组件和依赖混淆

**症状**

把 OpenSSL、zlib 这类库写成组件，或把 PHP 扩展写进 bundle 的 `[deps]`；组件的版本线
和依赖库的线混在一起，`plan` 报槽位冲突，或者组件被当成依赖装了两遍。

**正确做法**

组件挂在产品上（PHP 扩展、nginx 模块），依赖库放 `dep/` 并通过 `[deps]`、`--dep`
或组件的 `needs` / feature 的 `needs` 引入。组件只声明自己需要的依赖，不复制依赖的
构建参数；依赖槽和具体库的对应关系见 [../design/PROVIDER.md](../design/PROVIDER.md)，
四层模型见 [../design/RECIPES.md](../design/RECIPES.md)。

## 8. bundled 和 standalone 混淆

**症状**

给 bundled 组件写 catalog 条目或 bundle 顶层版本线；standalone 组件忘了 `LINES`；
把 `PRODUCT_LINES` 和普通 `LINES` 混用，导致选线阶段报错，或者 bundled 组件被当成
独立源码包下载。

**正确做法**

bundled 组件的源码在产品源码树里，没有自己的版本线，不能写 bundle 顶层；用
`PRODUCT_LINES` 约束同名依赖库，用 `PRODUCT_DEP_LINES` 约束不同名依赖。standalone /
external 组件有独立版本线，在 catalog 加线并写 `LINES`，需要时才在 bundle 顶层设默认。
字段和示例见 [../design/CONTRACT.md](../design/CONTRACT.md) 与
[../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)。

## 9. prepare 不幂等

**症状**

第一次构建成功，重编或换系列时 `prepare` 再次执行，报「文件已存在」「补丁已应用」
或把源码改坏。构建签名变化后重跑也会遇到同样问题。

**正确做法**

`prepare` 在构建前于源码目录执行，必须幂等：先判断目标状态，再决定是否修改；
能靠 configure 参数解决的事不要写 `prepare`。`prepare` 命令原文会进构建签名，
改动会触发重编；不要在里面写依赖当前目录残留状态的命令。规则见
[../design/CONTRACT.md](../design/CONTRACT.md) 和 [../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)。

## 10. 改发行包 packages 影响所有项目却不告诉用户

**症状**

直接改可执行文件同级的发行包 `packages/`，本机能编过，但同一个 phprt 下没有自带资源的
项目全部跟着变；用户不知道影响范围，换机器或升级发行包后行为又变回去。

**正确做法**

只给当前项目定制时，先把发行包 `packages/` 和 `bundles/` 整体复制到项目根，在项目内
改动，不要回头改发行包。确实要改全局 `packages/` 时，先说明会影响这台机器上的其它
项目并取得用户确认。定位规则见 [README.md](README.md) 第 1 节。

## 11. 跳过验收就交付

**症状**

只跑了 `audit` 或只看 `plan` 就汇报完成；没有 `install`，`show` 显示 pending；
扩展没出现在 `-m`，或 nginx 模块目录里没有产物。用「应该可以」「基本完成」代替
实际输出。

**正确做法**

按 [VALIDATION.md](VALIDATION.md) 依次跑 `phprt audit`、`phprt plan`、`phprt install`，
再用 `phprt list`、产品二进制、`-m` / `php -i` 或 `nginx -V` 验证实际结果。
涉及下载或离线时补 `--downloads` / `--offline`。任何一步失败都写清命令和原始错误，
不要跳过 `audit` 或把未验证的线说成可用。

## 12. dep / tool / product 写旧的 configure / make

**症状**

在 `dep(...)`、`tool_target(...)` 或 `product(...)` 里写 `configure=[...]` / `make=[...]`，
加载时报「不再用 configure 字段」或「缺少 build」。

**正确做法**

用 `build` 声明构建方式：`autoconf(script=..., configure=[...], make=[...])`、
`cmake(configure=[...])`、`meson(configure=[...])` 或 `script(configure=[...], make=[...])`。
cmake / meson 的 `build_dir` 必须位于 `{build}` 下；所有 Flow 都不接受 `clean` 字段。
字段契约见 [../design/CONTRACT.md](../design/CONTRACT.md) §3.5。

## 13. 为让测试通过滥用 pin

**症状**

`plan` 或 `install` 失败后，不查清不兼容原因就把依赖 `pin` 到同线旧补丁；或者为了
“先编过”把多个系列都 pin 上、删掉 catalog 里的新版本、放宽约束。`pin` 旁边没有说明，
review 时无法判断是真实的兼容例外还是为测试通过临时绕过。

**正确做法**

先确认当前线内最新补丁与目标系列确实不兼容（有上游版本要求、configure 检查或实际
编译错误为证），并确认 catalog 没有其他可用兼容版本线；只有满足这些条件，才允许在
受影响系列的 Bundle pin 到同线内已存在的兼容补丁。每个 `pin` 旁必须写清：最新补丁
为什么不兼容、目标系列为什么不能换线、pin 的旧补丁为什么兼容、catalog 仍保留新补丁
给哪些系列。不得删除 catalog 版本、修改版本数据或放宽约束来规避问题；只做受影响系列
的局部 pin，并在汇报中单列理由和 `plan` 结果。规则见 [README.md](README.md) 第 3 节
第 8 条和 [PLAYBOOK.md](PLAYBOOK.md) 2.8。
