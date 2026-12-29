# runtime-lib 和产品共用依赖

状态：第 1、2 节已实现（`docs/manual/USER.md` §4.10），第 3 节待讨论

从 [RUNTIME-LIBS.md](RUNTIME-LIBS.md) 拆出：`install php@8.5 --runtime-lib libvips@8.19` 时，
产品和 runtime-lib 是两件没有直接关系的东西，写在同一条命令里。要讨论的是用户怎么指定，
不是 phprt 替用户选。

## 1. 已确认

- **和产品一起装：一次求解，依赖版本两边一致（已确认）**：产品和 runtime-lib 运行在同一个
  进程里，同一个 SONAME 只加载一份，所以不能各自求解。求解范围是产品闭包加上每个
  runtime-lib 根库和它的闭包：
  - `--dep` 作用于两边：槽在产品或任一 runtime-lib 闭包里用到就合法，两边都不用时仍报错。
    产品不用 glib、libvips 用 glib 时，`--dep glib=2.86` 合法。
  - 版本线、provider、feature、source：一个槽只有一个结果，两边共用；编不出两边不同版本的
    同一个依赖。
  - variant：`--static` 只作用于产品；runtime-lib 根库固定 shared，闭包形态见第 2 节。
  - runtime-lib 根库不在产品闭包里，不能写 `--dep <根>=...`。
  - `--dep <槽>=variant:...` 写在只属于 runtime-lib 闭包的槽上报错（已确认）。
- **冲突不替用户选（已确认的原则）**：同一个库在进程里会出现两份时，phprt 不自动处理（不自动
  static+shared 两遍构建、不自动换来源），报错并列出用户可以执行的写法，由用户选。和
  [MULTI-VERSION-CONFLICT.md](MULTI-VERSION-CONFLICT.md) 的「报错、列出可执行的改法、不加跳过
  参数」一致。判定条件见第 2 节。

## 2. 产品命令里 runtime-lib 自己的配置（已确认，已实现）

产品命令里 `--dep`、`--static` 属于产品，runtime-lib 根库和它闭包的配置写在 `--runtime-lib`
的值上，和 `--component 'gd=mode:shared,dep:jpeg[simd]'` 一样：

```bash
phprt install php@8.5 --static \
  --runtime-lib 'libvips@8.19=feature:[jpeg],deps-variant:static' \
  --dep glib=2.86
```

| 配置 | 写在 | 作用 |
|---|---|---|
| 根库版本 | `libvips@8.19` | runtime-lib 根库 |
| 根库 feature | `=feature:[...]` | runtime-lib 根库 |
| 根库形态 | 不能写 | 固定 shared（dlopen 只能加载 `.so`），写 `lib-variant:` 报错 |
| 闭包形态 | `=deps-variant:static\|shared` | 只作用于 runtime-lib 独有的依赖（产品不用的，如 glib、libffi）；和产品共用的依赖固定 shared |
| 产品形态 | `--static` | 产品和组件 |
| 依赖版本 / 包 / source / feature | `--dep` | 两边共用（一次求解，一个结果） |
| 依赖形态 | `--dep x=variant:` | 产品链接用的那份 |

共用的依赖两边都必须是 shared（已确认，取代上一轮「形态不一致就报错」）：要保证的是同一个
依赖在进程里只有一份，只有两边都 shared 时成立（进程里只有一个 `libz.so.1`）。「两边都
static」也会有两份代码（一份在 `bin/php`，一份链进 `libvips.so`），所以规则是：产品和
runtime-lib 闭包共用的依赖，任一边是 static 都报错。只用 phprt 自己知道的事实判断，不按某个
产品去实测能否共存。报错列出的写法只有两条：

- 产品这份改 shared：`--dep zlib=variant:shared`
- 去掉这个 runtime-lib

`deps-variant:static` 不能当改法：产品命令里它只作用于 runtime-lib 独有的依赖（如 glib、libffi
编进 `libvips.so`，`lib/phprt` 少几个文件），共用的依赖不受它影响、固定 shared。这是上面
两条已确认规则的推论：共用依赖两边都要 shared，而 `--dep x=variant:` 只管产品那份，没有别的
地方能把共用依赖在 runtime-lib 一侧改回 shared；若 `deps-variant:static` 也作用于共用依赖，
产品用到 zlib 时它必然报错且无改法。单独装（`--type=runtime-lib`）没有产品，`--deps-variant`
照常作用于整个闭包。

产品源码自带、没有声明成依赖槽的库（如 PHP 内置的 `ext/pcre/pcre2lib`）phprt 判断不出来。
PHP 已改用外部 pcre2（各系列 `php.star` 的 `needs = ["pcre2"]` + `--with-external-pcre`），
pcre2 成了普通依赖槽，走上面的规则。

## 3. 待讨论

- runtime-lib 复用产品的依赖：共用依赖两边都 shared、一次求解得到同一个 build_id，所以应当
  是同一个 opt 条目、同一份 `lib/phprt` 文件；实现时验证。
- 写成类组件包：不做（已选不写包，任何 dep 都能装；测试版 vips 组件已删除）。
