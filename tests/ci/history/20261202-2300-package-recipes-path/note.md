# 预编译包在任意目录运行找不到 recipes

现象：解压 `phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz` 后 `cd /tmp` 执行
`.../phprt install nginx@1.31`，报
`error: 加载 recipes/catalog.toml: 读不到 recipes/catalog.toml: No such file or directory`。

原因：v0.1.0 的二进制里 recipes 默认值只有 `<root>/recipes`（相对当前目录），
没有“可执行文件同级目录”这一项。按 exe 位置回落的代码当时还在工作区未提交，
所以打出来的包不含该修复。

修复（`ac22aa3`）：候选顺序改成 `<root>/recipes` → 可执行文件同级 `recipes/`，
只在含 `catalog.toml` 时命中；显式 `--recipes` / `phprt.toml` 不存在时直接报错。

验证：把修复后的二进制拷进旧包目录，从 `/tmp` 执行 `list nginx@1.31` 与
`plan nginx@1.31` 均正常。v0.1.2 的发行包即包含该修复。
