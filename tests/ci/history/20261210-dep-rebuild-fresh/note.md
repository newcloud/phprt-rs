2026-12-10 dep 的 rebuild = "fresh" 验证

扩展：nginx 的 lua-nginx-module（依赖 luajit）。
方式：`recipes/dep/luajit.star` 临时加 `rebuild = "fresh"`（脚本结束会还原）；在源码树放
`STALE-MARKER`，删掉 luajit 的 opt 前缀，用 `install nginx@1.31 --offline --reinstall
--component lua-nginx-module` 触发重建。

结果：
- 解压阶段出现“清理 删除旧源码目录”和“重新解压”，`STALE-MARKER` 消失；
- 前缀按原 build_id 重建，运行时 `/lua` 返回 `lua-ok 10029`；
- 重建完成后再跑一次不带 `--reinstall` 的 install，源码目录里的 `KEEP-MARKER` 还在，
  说明复用路径不会删共享目录（需求的第 5 条）。

说明：
- `fresh` 只在“本次确实要构建这个依赖”时生效；opt 条目 ready 时解压阶段直接跳过。
- 进 `Source.rebuild_fresh`，不参与 `build_id` / `build.json`。
- 独立构建目录（cmake 的 `{build}/cmake-build*`）在源码目录下，随源码目录一起删除；
  recipe 加载时已有“build_dir 必须在 {build}/ 下”的校验。
- 删 luajit 前缀时必须同时删 `lua-resty-core` / `lua-resty-lrucache` 的前缀：它们把
  `.lua` 装进 luajit 的前缀，条目仍 ready 时不会重装（已知问题，见
  `docs/plan/LUA-RESTY-LIBS.md`），否则 nginx 启动时报 `resty.core not found`。

没测：
- shared 变体同时构建的情况（fresh 在解压阶段只执行一次，第二个变体仍靠自己的
  clean / 签名）；
- 解压失败后的重试路径（只做了正常路径）。
