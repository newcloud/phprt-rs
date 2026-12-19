2026-12-19 21:45 `parallel` 只支持 ZTS 的组件约束与真实构建验证。

本轮变更：
- 组件约束 `conflicts()` 的 `fact` 增加线程模型事实
  `{"unit": "parent", "thread_safety": "<禁止值>"}`，与链接事实 `dep` / `variant`
  互斥；值必须在产品 `domain.thread_safety.support` 里。
- 线程模型约束在 `plan::resolve` 形成最终依赖图后、构建前校验：NTS 下选择
  `parallel` 报 `error[parallel-zts]`，提示改用 `--thread-safety zts --reinstall`
  或移除组件；不改写选择，`remove` 仍允许清理。
- `plan` 的 `constraints` 段与 JSON 增加 `thread_safety` 和 `only` 剩余取值。
- 新增 `packages/components/php/parallel/`：1.2.16，PHP 8.0～8.6，shared，
  含 `constraints`（仅 ZTS）、`--enable-parallel` 和调试选项 `ignored`。
- 各 8.0～8.6 PHP bundle 与 `php-zts-embed@8.6` 写入 `parallel = "1.2"`。

统一脚本 `test.sh` 结果（2026-12-19 21:48）：
- NTS：`plan php@8.6 --component parallel` 与 `add` 均在求解阶段失败，state 不变；
- ZTS：`plan php@8.6 --thread-safety zts --component parallel` 与
  `php-zts-embed@8.6` 计划通过，configure 含 `--enable-zts` / `--enable-parallel`；
- 真实构建：`php-zts-embed@8.6` 编译 `parallel 1.2.16` 成功，`myphp-zts-8.6 -m`
  含 `parallel`，`Parallel\Runtime` 返回 Future 值 `42`；
- `audit php-zts-embed@8.6` 中 `parallel` 选项全部有处置；
- 测试：`static_plan` 的 ZTS/NTS 约束与声明校验、`php_86_package` 的
  plan/add/state/remove 回归通过。

没测：8.0～8.5 上的真实编译（本轮仅验证 8.6 ZTS）；parallel 跨线程复杂对象共享。
