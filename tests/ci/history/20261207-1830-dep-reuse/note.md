2026-12-07 18:30 依赖复用状态注入

背景：`opt` 条目只在编译阶段复用，下载和解压仍对每个依赖照常执行；同一个 install
里出现“下载/解压 9 个、编译列表里没有依赖”的口径落差。`--offline` 时还会因为用不到
的源码包缺失而报错。

改动：
- `src/build.rs`：新增只读的 `build::plan()`，在下载之前按拓扑序算工具签名和依赖
  `build_id`，输出 `DepPlan`；`build::run()` 消费同一份结果，复用条目压一条只显示
  状态的步骤，执行前在 `<opt>/.lock` 内复核。
- 共享 `Paths`（canonical root / tree / opt / build），plan 和 run 用同一路径口径；
  相对 / 绝对 `--root` 命中同一批条目。
- `crates/download`：`Options.reuse` 按压缩包跳过下载，汇总加“复用”；
  `crates/extract`：按 `unpack_display` 跳过解压；`crates/build`：`Step.reuse`。
- `--downloads` 不调用 `build::plan`、不传复用集合，保持全量下载。
- `opt gc` 拿 `<opt>/.lock`，避免删掉正在写的条目。
- 文档：`manual/USER.md` §4.2 / §6.5 / §8.1 / §9.1 / §10.4，
  `design/DESIGN.md` §5.6–5.8，`design/DEP-STORE.md` §2.1 / §5 / §8 / §9。

验证（`/tmp/opencode/phprt-full`，php 8.5/8.6 已装，opt 条目完整）：
- `install php@8.6 --static --reinstall`：下载/解压/编译三段各 9 条复用；
  `.phprt/build/logs/dep-*.log` 的 mtime 不变。
- `install php@8.5 --static --reinstall`：跨系列同样三段 9 条复用。
- `rm -rf .phprt/build/deps` + 依赖压缩包不存在 + `--offline`：安装成功，三段复用。
- 删掉 `opt/libzip-1.12.1` 后强制重编：只有 libzip 重新下载（1 个）、解压（1 个）、
  编译（1 个），其余 8 个复用。
- `--downloads`：9 个依赖压缩包重新下载，`下载完成: 9 个，已存在 2 个，复用 0 个`，
  输出没有复用，不写 state。
- 清空依赖压缩包后 `--downloads --offline`：退出 1，9 个依赖报“离线模式，缓存里
  没有这个文件”。
- 相对 `--root .` 与绝对 `--root` 命中同一批条目：三段各 9 条复用。
- `add php@8.5 xdebug`：依赖复用 9 个，只下载/解压/编译 xdebug 本身。
- `readelf -d .phprt/php-8.5.13/bin/php` 的 NEEDED 只有 libm / libgcc_s / libc。
- `opt gc`：保留 18 个条目，删除 0 个。

没测：
- 真正的并发构建 + `opt gc` 竞争（只验了 gc 能拿锁、不误删）。
- `plan` / `plan --json` 预览真实复用状态（仍是 `<build_id>` 占位）。

日志：`/tmp/opencode/reuse-85.log`、`reuse-86.log`、`reuse-86-offline.log`、
`reuse-one-missing.log`、`reuse-relative-root.log`、`reuse-add.log`、
`downloads-all.log`、`downloads-offline.log`。
