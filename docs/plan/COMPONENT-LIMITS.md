# 组件的取舍说明：故意不支持的方式和原因

状态：方案，未实现。只记录问题和可选方向，没有确定的开发方式。

## 1. 问题

recipe 的 `modes` 只写「支持什么」，不写「为什么不支持别的」。原因只留在 `.star`
注释里，用户和用户的 agent 用 phprt 时看不到。

例子是 enchant（7.4～8.6）。它现在只支持 `shared`，原因是 phprt 的一个取舍，不是
上游的限制：

- libenchant 必须依赖 GLib（libenchant 2.8.21 `configure.ac:77`）。GLib 又要用外部的
  `libpcre2-8`。
- PHP 自带一份 pcre2（`ext/pcre/pcre2lib/`）。`--static` 时两份都要链进 `bin/php`，
  链接报 `multiple definition of pcre2_compile_8` 等符号重复。
- 能解决的路是 PHP 改用 `--with-external-pcre`（PHP 8.5.14 `ext/pcre/config0.m4`
  第 3～7 行）。但这会让**所有** PHP 的 pcre 换来源。另外 phprt 现在的 pcre2 没开 JIT
  （pcre2 10.49 `configure.ac` 第 232～235 行默认关；`packages/dep/pcre2/pcre2.star`
  没传 `--enable-jit`），PHP 用外部 pcre2 时 JIT 会跟着关掉（`config0.m4` 第 28～55 行）。
- 取舍：不为一个用的人很少的扩展改变所有 PHP 的 pcre，enchant 只做 `shared`。

用户这时看到的现象（2026-12-27 实测）：

| 用户做了什么 | phprt 的行为 | 用户看到的 |
| --- | --- | --- |
| `--component 'enchant=mode:static'` | 报错 | `component:enchant 契约不支持 mode:static（支持：shared）` |
| `--static --component enchant` | enchant 编成 `shared`，其他组件 static | 没有提示 |

两种情况里用户都看不到原因，也不知道这是可以改的取舍还是做不到。第二种情况下，
用户要的可能是「单个文件拷走就能跑」（见 [USER-INTENT.md](USER-INTENT.md) 第 4.2 节
`--static` 场景 A），装出来的却带着 `enchant.so` 和它依赖的 GLib 等 `.so`。

## 2. 和给 agent 的知识的关系

这属于 [USER-INTENT.md](USER-INTENT.md) 第 2 节的几类知识：

- 第 6 类「边界」：phprt 故意不做什么。
- 第 5 类「决定与否定路径」：为什么这样定、否掉了哪条路、什么情况下能推翻。

agent 看不到原因时，容易做两件事：

- 替 phprt「补上」：看到 static 不支持，就去改 `modes`，或者去改 PHP 的 pcre 来源。
- 推回给用户一个错的解释，例如「enchant 上游不支持静态编译」。

## 3. 一条取舍说明要写什么（草案）

| 项 | enchant 的例子 |
| --- | --- |
| 不支持的方式 | `mode:static` |
| 类型 | phprt 的取舍（不是上游限制，也不是没来得及做） |
| 原因 | GLib 的外部 pcre2 和 PHP 内置 pcre2 在 `--static` 时符号重复 |
| 依据 | 上面第 1 节的源码位置；冲突的实测报错 |
| 否掉的路 | PHP 全局 `--with-external-pcre`：影响所有 PHP 的 pcre，JIT 要另外处理 |
| 什么情况下重新考虑 | 有用户真的要静态的 enchant；或 phprt 因为别的原因已经改用外部 pcre2 |
| 用户能怎么做 | 用 `shared`；要单文件就不装 enchant |
| 状态 | 冲突已实测；外部 pcre2 那条路没试过 |

「类型」要分开写：上游限制（如 `mysqlnd_ed25519` 的 `config.m4` 用 `$ext_shared`）、
phprt 的取舍（如 enchant）、还没做。这三种对用户和 agent 的意思不一样：上游限制不能
改，取舍可以讨论，还没做的可以排进计划。

## 4. 放在哪、怎么让人看到（可选方向，未定）

- **A. 写在 recipe 里，phprt 报错和 plan 时读出来**：例如 `component(...)` 加一个字段
  记录不支持的方式和原因。`mode:static` 报错时把原因带上；`--static` 推导出某个组件
  只能 shared 时，plan 里列出来。说明和行为放在一起，不会对不上；要改 Rust。
- **B. 只写在 recipe 注释里，加上统一格式**：不改代码，agent 读 `.star` 能看到，用户
  看不到。现在 enchant 就是这样。
- **C. 单独一份文档列出所有取舍**：人和 agent 都能读，但和 recipe 是两处，容易对不上。

不管选哪种，第 1 节表格里第二行（`--static` 下静默编成 shared）都是另一个问题：
用户的意图和实际结果不一致却没有提示。要不要提示、怎么提示，和放在哪是分开的决定。

## 5. 待讨论

- 「什么情况下重新考虑」是否必须写。写了，agent 就能判断用户的新需求是不是正好满足
  重新考虑的条件；但写不准时，agent 会把它当成要去做的事。
- 现有只支持一种方式的组件，哪些是上游限制、哪些是取舍，还没有整理。
