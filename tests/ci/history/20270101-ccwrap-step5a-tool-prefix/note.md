# 工具目录按签名分（2027-01-01）

工具前缀从 `<build-dir>/tools/<名字>-<版本>` 改成 `<名字>-<版本>-<签名前 8 位>`，和 opt 一样。
`tools::resolve` 先给 store 工具占位前缀，`build::plan` 用占位前缀渲染一次算签名，再用真实前缀渲染执行命令；
执行阶段用 `DepPlan` 里换上真实前缀的解析结果。

| 场景 | 结果 |
| --- | --- |
| php@8.5 gd 完整重建 | rc=0，218 s；`tools/patchelf-0.19.3-d013d4a3`，`.phprt-installed` 签名前 8 位一致；`php -m` 含 gd |
| 同一根目录 `--reinstall` | rc=0，81 s；编译 2 个、复用 21 个；patchelf `已复用`，目录不变 |
| `test.sh`：php-zts-embed@8.6 + frankenphp@1.14 完整重建 | php 247 s、frankenphp 80 s，都 rc=0；`go-1.27.5-a9bb3636`（预编译，直接解压到带签名的前缀）、`xcaddy-0.4.7-0df0befa`（用 go 构建）、`patchelf-0.19.3-0e3d0d42`；`frankenphp version` v2.11.9，`php-cli` 输出 `8.6.1 1` |
| `plan` 输出 | 工具前缀和依赖一样显示 `<build_id>` |
