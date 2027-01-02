# tests/ci

开发期的一次性测试脚本和记录。不是正式 CI，不是合并门槛，也不定义“开发完成”。

## 为什么是一次性

固定脚本、固定矩阵、固定 TSV 会变成下一个 agent 的完成标准：它会认为“测试脚本
跑通”就是任务结束，不再继续找扩展真正的问题。

所以这里不要求：

- 固定的脚本名或入口；
- 固定的测试顺序；
- 固定的 PHP 版本 / 模式 / feature / 依赖版本组合；
- 固定的记录格式。

每次针对当前扩展写一份临时脚本，跑完把脚本和一句话记录留在 `history/` 里。复用
旧脚本只是为了少写代码，不是必须遵守的流程。

如果同一段机械逻辑（跑 phprt、建临时根、断言模块/文件）反复出现，可以加一个
`tests/ci/lib.sh` 只放这些函数；它是可选的，不规定测试内容，不 source 也能跑。

## 目录

```text
tests/ci/
  README.md
  php-ext-matrix.sh     # 可选：多 PHP 版本扩展 plan/编译矩阵脚本
  php-reset-install.sh  # 可复用：PHP 7.4～8.6 并发 --reset 安装 + 可选 --static
  sched-check.py        # 可复用：按实际时间线核对调度顺序
  dep-audit.py          # 可复用：全部 dep × 版本线 × shared/static × wrapper/环境变量 两条路径审核
  history/
    20261129-1238-ffi/
      note.md       # 一句话描述 + 未测项 + 可能问题
      test.sh       # 这次实际跑的脚本，可以硬编码、可以很脏
```

## dep 全量审核脚本

`tests/ci/dep-audit.py` 对每个 dep 的每条版本线、shared / static，wrapper 和环境变量两条路径各编一次
（`install --type=runtime-lib`），检查：能否编过；产物 `ldd` 缺库或落到系统非基础库（系统库依赖如
libverto 只记为备注，不算失败）；RPATH 含构建目录；wrapper 路径的 `ccwrap-leak.log` 里本包的宿主
`-I` / `-L`；`Ignoring jobserver`；`sched-check.py`；两条路径 build_id 是否相同（meson 包和闭包含
meson 包的传递差异归为预期不同）。两条路径各用一个根目录，同一路径里闭包依赖只编一次。

```bash
tests/ci/dep-audit.py --out /path/dep-audit                      # 全部
tests/ci/dep-audit.py --out /path/t --only zstd,openssl --variants shared --paths wrapper
# 闭包静态 + 仅审核用依赖线默认值（不改 Platform Bundle）
tests/ci/dep-audit.py --out /path/static --deps-variant static
tests/ci/dep-audit.py --out /path/lines --dep-lines openssl=3.5,ncurses=6.6,libxml2=2.15,sqlite=3.55
```

`--deps-variant`、`--dep-lines` 写进 `<out>/meta.json`，同一目录混用不同参数会报错；`--dep-lines` 只给
该包闭包里存在的槽传 `--dep`。结果写 `<out>/results.tsv`（一次一行）和 `<out>/summary.md`；重跑同一
命令从断点继续；磁盘剩余低于 `--min-free-gb`（默认 5）时停下。

## 调度顺序核对脚本

`tests/ci/sched-check.py` 读批次目录的 `steps.tsv` 和各 dep 节点日志：日志里引用了别的
opt 前缀（`-L` / `-I` / `PKG_CONFIG_PATH`），那个节点就必须在本节点开始前完成，否则报 `BAD`。
用来发现漏掉的依赖边；cmake 找不到可选依赖只会跳过、不报错，光看构建成功发现不了。

```bash
tests/ci/sched-check.py .phprt/build/logs/<批次>/steps.tsv
```

## 多版本 PHP --reset / --static 安装脚本

`tests/ci/php-reset-install.sh` 在仓库根（或 `ROOT` 指定的项目根）并发执行
`install php@<系列> --reset`，并对所有测试系列执行 `--static`。脚本会校验
入口、`php -v`、默认模块、`php -n -m` 静态模块、扩展函数、state 与 `--static`
的 `ldd`。

```bash
tests/ci/php-reset-install.sh                       # 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6 + 全部 static
JOBS=4 tests/ci/php-reset-install.sh
SERIES="8.4 8.5 8.6" STATIC_SERIES="" tests/ci/php-reset-install.sh
STATIC_SERIES=8.6 tests/ci/php-reset-install.sh
tests/ci/php-reset-install.sh 8.5 8.6               # 位置参数覆盖 SERIES
ROOT=/tmp/phprt-reset-test tests/ci/php-reset-install.sh
```

默认使用仓库根的 `.phprt` 和 `phprt.local.toml`（共享 build/opt 目录）；不同系列由
产品锁和 dep 锁保护可并发，同系列的 reset 与 static 顺序执行。

## 多版本扩展矩阵脚本

`tests/ci/php-ext-matrix.sh` 是机械逻辑的复用脚本：自动读内置 recipe 和外部扩展
`[compat]` 推导各 PHP 系列支持的组件，按系列跑 `plan`，再按需每系列一次安装编译并做
模块/功能烟测；存在 `tests/php-ext/<组件>.php` 时自动随入口执行。
`JOBS` 控制并发测试系列数（默认 1），`PARALLEL` 控制每次 `phprt install` 的编译
并发数（`JOBS>1` 未设置时按核数均分）；`--isolate` / `ISOLATE=1` 给 `plan` 和
`install` 加 `--disable-default-component all`，只装目标组件做最小测试。
它不规定测试内容，批次脚本仍放在 `history/<时间>-<主题>/test.sh` 里调用：

```bash
tests/ci/php-ext-matrix.sh simplexml xml xmlreader xmlwriter zstd brotli
PLAN_ONLY=1 tests/ci/php-ext-matrix.sh simplexml zstd
STATIC=1 tests/ci/php-ext-matrix.sh --series "8.6" simplexml
tests/ci/php-ext-matrix.sh --series "7.4 8.6" --matrix "7.4:ast;8.6:ast"
JOBS=4 tests/ci/php-ext-matrix.sh --isolate --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" apcu
```

每次测试新建一个带时间戳的目录：

- `note.md`：自由格式。至少写日期、扩展、测了哪个 PHP 版本、用了什么方式
  （install / remove / add / 模式 / `--dep`）、结果、没测什么、可能有什么问题。
- `test.sh`：这次真正执行的脚本。允许只跑一个组合，允许调试输出。

示例：

```text
2026-11-29 12:38 添加 ffi 扩展测试脚本 ffitest.sh

测试 8.5：install 加 ffi；remove 后 add；static / shared；--dep libffi=3.4。
结果：8.5 通过。
没测：8.3（recipe 还没有 ffi 的线）；libffi 3.2 线。
可能问题：8.3 的 PHP API 可能不兼容；3.2 线没验证过。
```

失败也记录，写清日志路径。不需要为了“记录完整”补格式；下一次需要时直接看脚本、
改脚本、重跑。

## 和 tests/local-ci.sh 的关系

- `tests/local-ci.sh` 是稳定回归，不属于这个目录。
- 新扩展的临时脚本可以从 `tests/local-ci.sh` 或上一次的 `history/.../test.sh`
  复制，再按当前需要改。
- 一个扩展稳定后，把 8.6 的最小场景收敛到 `tests/local-ci.sh` 或新的固定脚本，
  作为回归；全矩阵不固化。
- `cargo test` 和 GitHub Actions 不跑 `tests/ci/history/`。

## 提交

`note.md` 和 `test.sh` 可以提交，方便下次参考；它们只是实验记录，不是审计凭证。
需要重跑时直接改脚本或重跑，不要为了“历史完整”把它变成固定流程。验证日志只保留
在本地，不提交到仓库或上传到 CI。
