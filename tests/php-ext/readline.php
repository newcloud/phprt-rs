<?php

declare(strict_types=1);

// readline 扩展功能烟测；由入口或组件测试脚本执行，任何失败必须非 0 退出。
function phprt_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

phprt_check(extension_loaded('readline'), 'readline extension not loaded');
foreach (['readline', 'readline_add_history', 'readline_list_history', 'readline_info'] as $fn) {
    phprt_check(function_exists($fn), "{$fn} missing");
}

readline_add_history('phprt_readline_test');
$history = readline_list_history();
phprt_check(is_array($history), 'readline_list_history() failed');
phprt_check(in_array('phprt_readline_test', $history, true), 'history entry missing');

$info = readline_info();
phprt_check(is_array($info), 'readline_info() failed');
$library = (string) ($info['library_version'] ?? '');
phprt_check(
    stripos($library, 'editline') !== false || stripos($library, 'libedit') !== false,
    'library is not libedit'
);
