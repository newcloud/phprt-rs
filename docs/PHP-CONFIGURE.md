# PHP configure 附加参数

状态：已实现。PHP 8.6 上完整构建验证（2026-12-01）；命令和 state 字段见
[CLI.md](CLI.md)、[STATE.md](STATE.md)。

PHP 的 sapi、线程模型这类常用配置有专用参数；其余 configure 选项用 `--configure`
透传，不需要为每个选项增加 recipe 字段或 CLI 参数。

## 1. 背景

PHP configure 里有些选项不属于 sapi，也没有必要单独抽象。例如：

```bash
./configure \
    --enable-embed \
    --enable-zts \
    --disable-zend-signals \
    --enable-zend-max-execution-timers
```

- `--enable-embed` 属于 sapi，用 `--sapi cli,embed` 表达。
- `--enable-zts` 属于线程模型，用 `--thread-safety zts` 表达。
- `--disable-zend-signals`、`--enable-zend-max-execution-timers` 没有专用参数，
  用 `--configure` 传给 configure。这两项在当前 PHP 8.6.0 源码上不能同时开启，
  见 §7；这里只说明各自的归属。

已经由 `--sapi` / `--thread-safety` 管理的选项继续用专用参数；`--configure` 是补充
入口，不替代它们。

## 2. 命令行

```text
--configure=ARG
```

```bash
phprt install php@8.6 --configure=--disable-zend-signals
```

- 每次一个参数，可重复。
- 值通常以 `-` 开头，必须写成 `--configure=ARG`；写成
  `--configure --disable-zend-signals` 会被 clap 当成未知选项。
- 只对 PHP 生效。其他产品使用时报错：

  ```text
  error: product:nginx@1.29.8 没有声明 configure 段，不能使用 --configure
  ```

- 在 `install` / `update` / `plan` 上接收；`add` / `remove` 沿用 state 里的参数。

## 3. 生效与持久化

```text
CLI --configure > state.configure > 空
```

- 本次给了就整体替换 state 里记录的列表，不在旧列表上追加。
- 没给就沿用 state，所以后续 `install`、`update`、`add`、`remove` 都会继续使用。
- 只传 `--configure=`（空值）表示清空之前记录。
- 参数按给定顺序去重，保留第一次出现的位置；空值丢弃。

state 按产品系列保存：

```json
{
  "thread_safety": "nts",
  "configure": ["--disable-zend-signals"]
}
```

没有参数时不写这个字段。

## 4. 构建顺序

用户的参数按顺序追加在以下内容之后：

1. 产品 recipe 的 `configure`；
2. `configure_options`；
3. `--sapi` 生成的正向 / 禁用参数；
4. `--thread-safety` 生成的参数。

规则：

- 原样作为独立 argv 元素传给 configure，不展开 `{tree}` 等模板，也不经过 shell。
- 结果会去重，保留首次出现的参数。
- 用户参数在最后，所以可以用反向开关覆盖前面的默认值，例如传
  `--configure=--disable-filter` 覆盖 recipe 里的 `--enable-filter`。

`plan` 里可以直接看到追加结果：

```text
configure  --enable-cli
configure  --disable-cgi
configure  --disable-zend-signals
```

## 5. state、scheme 与导入

`scheme` / `scheme --lock` 都原样导出：

```bash
phprt install php@8.6 'curl=mode:static' --sapi 'cli' --thread-safety nts --configure=--disable-zend-signals
```

- 值含空格或引号时给值加 shell 引号：`--configure='--with-foo=a b'`。
- `scheme --lock` 只额外锁版本，不锁 configure 参数。
- 导出的命令可以原样粘贴执行；state 里已有同样的参数时，再执行会命中
  “方案与本次一致，没有改动”。

## 6. 重编判定

附加参数属于构建输入，不算方案指纹：

```text
inputs  = recipe 构建参数 + 选中项 + 附加 configure 参数
scheme  = 组件选择 + 版本绑定 + 段选择
```

所以改 `--configure` 不会要求 `--force`，也不会备份整棵安装树，而是走增量重编：

```text
已装版本不变，构建参数有变化：按签名增量重编，不备份原安装树
```

产品节点的构建签名本来就包含 configure 命令，参数变化会让这个节点重编。

## 7. 已知上游问题

以下组合在 PHP 8.6 上不能构建（当前 catalog 的 8.6.0）：

```bash
phprt install php@8.6 \
  --configure=--disable-zend-signals \
  --configure=--enable-zend-max-execution-timers
```

失败点在 PHP 8.6.0 上游源码：

```text
Zend/zend_globals.h:332:26: error: field 'oldact' has incomplete type
  332 |         struct sigaction oldact;
```

原因：

- `--disable-zend-signals` 关闭 `ZEND_SIGNALS` 后，`Zend/zend_signal.h` 不再包含
  `<signal.h>`；
- `--enable-zend-max-execution-timers` 打开 `ZEND_MAX_EXECUTION_TIMERS` 后，
  `Zend/zend_globals.h` 仍然声明 `struct sigaction oldact`。

phprt 已经把两个参数按顺序传进 configure；问题在 PHP 8.6 的源码组合，不是参数传递
失败。需要这两个能力时，使用带修复的 PHP 8.6 源码或上游补丁。

本次在 PHP 8.6 上完整构建验证的是单参数组合：

```bash
phprt install php@8.6 --configure=--disable-zend-signals
```

另一个参数没有单独做完整构建验证。

## 8. 验收

```bash
# 参数进入 php 的 configure，且排在段参数之后
phprt plan php@8.6 --json --configure=--disable-zend-signals

# 可重复
phprt plan php@8.6 --configure=--disable-zend-signals \
                   --configure=--disable-filter

# 非 PHP 产品必须失败
phprt plan nginx@1.29 --configure=--with-debug

# 真实安装后检查 configure 命令和 state
phprt install php@8.6 --configure=--disable-zend-signals
./.phprt/php-8.6.0/bin/php -i | grep -i "signal"
grep -A 2 '"configure"' .phprt/php-8.6/state.json

# scheme 导出，scheme --lock 同样带 --configure
phprt scheme php@8.6
phprt scheme php@8.6 --lock

# 不重复传参数，state 里的参数仍会生效
phprt install php@8.6
```
