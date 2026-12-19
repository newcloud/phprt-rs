2026-12-19 20:58 批量接入常用 PIE 扩展：ast / mailparse / pcov / ds。

来源与元数据（用 PIE/Packagist 查询，再按 phprt 规则固化）：
- ast 1.1.4：PIE 包 nikic/php-ast；Packagist `dist` 是 GitHub zipball 且无 shasum，
  改用上游 tag 归档，sha256 = e507786e402a8204dbd24e9ad6841be8e2819922cc36d4812e34513125f52038；
  上游 release note 明确支持 PHP 8.6；config.m4 只有 `--enable-ast`。
- mailparse 3.2.2：PIE 包 pecl/mailparse；PECL 包，sha256 =
  3d7219423e72e01bc525b2b3307724ebf5820aba642a122cbd4876f50c1db073；config.m4
  只有 `--enable-mailparse`，7.4～8.6。
- pcov 1.0.12：PIE 包 pecl/pcov；PECL 包，sha256 =
  23255c8c9335a9636ccb743f5302436a97a582a0bbde9869485be911bbc15da8；config.m4
  只有 `--enable-pcov`。PHP 8.6 上 `INI_STR` 返回类型变化导致编译失败，因此 compat
  只写 7.4～8.5。
- ds 2.0.0：PIE 包 php-ds/ext-ds；PECL 包，sha256 =
  52dfed624fbca90ad9e426f7f91a0929db3575a1b8ff6ea0cf2606b7edbc3940；config.m4
  只有 `--enable-ds`。2.0.0 在 PHP 8.6 上因 `XtOffsetOf` 被删除而失败，因此 compat
  只写上游要求且实测可编的 8.2～8.5。

统一测试脚本 `test.sh` 结果（2026-12-19 21:00）：
- 7.4 / 8.0 / 8.1：ast + mailparse 编译并在运行时通过检查；
- 8.2 / 8.3 / 8.4 / 8.5：ast + mailparse + pcov + ds 编译并在运行时通过检查；
- 8.6：ast + mailparse 编译并在运行时通过检查；
- 8.6 上额外验证 remove ast -> add ast 生命周期；
- 运行时检查覆盖：`ast\parse_code()` 返回 `ast\Node`、`mailparse_msg_parse()`、
  `pcov\start/stop` 存在、`Ds\Seq` 创建和 count。

没测：pcov/ds 在 8.6 上等上游新版本；各扩展所有功能用例；zts-embed 组合。
可能问题：PIE 元数据不会给出真实库依赖，后续扩展仍需看源码 config.m4 和编译结果。
