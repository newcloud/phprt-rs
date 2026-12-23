<?php

declare(strict_types=1);

// apcu 扩展功能烟测；由入口或组件测试脚本执行，任何失败必须非 0 退出。
function phprt_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

phprt_check(extension_loaded('apcu'), 'apcu extension not loaded');
phprt_check(
    is_string(phpversion('apcu')) && version_compare(phpversion('apcu'), '5.2.0', '>='),
    'apcu version is not 5.2+'
);

// 隔离上次运行留下的缓存项。
apcu_clear_cache();

phprt_check(apcu_store('phprt_value', ['answer' => 42], 60), 'apcu_store failed');
$ok = false;
$value = apcu_fetch('phprt_value', $ok);
phprt_check($ok === true && $value === ['answer' => 42], 'apcu_fetch mismatch');
phprt_check(apcu_add('phprt_value', 'duplicate') === false, 'apcu_add should fail for existing key');

phprt_check(apcu_store('phprt_counter', 10), 'apcu_store counter failed');
phprt_check(apcu_inc('phprt_counter', 5) === 15, 'apcu_inc mismatch');
phprt_check(apcu_dec('phprt_counter', 3) === 12, 'apcu_dec mismatch');

phprt_check(apcu_delete('phprt_value') === true, 'apcu_delete failed');
$ok = true;
apcu_fetch('phprt_value', $ok);
phprt_check($ok === false, 'deleted key should not be fetchable');

phprt_check(is_array(apcu_cache_info(true)), 'apcu_cache_info failed');
phprt_check(is_array(apcu_sma_info(true)), 'apcu_sma_info failed');
