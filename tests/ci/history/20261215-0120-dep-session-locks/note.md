# dep 工作区、build-session、product / dep 锁端到端验证

2026-12-15。用临时 root + 已有下载缓存离线安装 nginx@1.30，验证：

- opt 条目为 `<包名>-<版本>-<short8>`；依赖工作区为
  `.phprt/build/deps/src/<包名>/<stem>-<short8>/{build-session,src/}`。
- 删除 pcre2 的 opt 条目后 `--reinstall`：不重新解压，按 session 跳过 configure，
  只重跑 build / install / cleanup；失败日志/成功日志追加（分隔头 2 条）。
- 用 python `flock` 持有 `dep-pcre2-10.49-<short8>.lock` 时，进程先输出
  `等待锁：<build-dir>/.locks/dep-...lock` 再等待；释放后继续并成功提交。
- 持有 `product-nginx@1.30.lock` 时，install 输出
  `等待锁：<build-dir>/.locks/product-nginx@1.30.lock` 后等待。
- `<build-dir>/.lock` 和 `<opt>/.lock` 不再创建。

没测：真实两进程同时构建不同产品（用文件锁持有模拟等待）；kill -9 由内核释放
文件锁的单独脚本未跑（同一机制由 OS 文件锁保证）。
