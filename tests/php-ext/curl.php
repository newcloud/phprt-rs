<?php

declare(strict_types=1);

// curl 扩展功能烟测；由入口或组件测试脚本执行，任何失败必须非 0 退出。
function phprt_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

phprt_check(extension_loaded('curl'), 'curl extension not loaded');
$version = curl_version();
phprt_check(is_array($version) && isset($version['version']), 'curl_version() failed');
phprt_check(
    version_compare($version['version'], '8.24.0', '>='),
    'libcurl version is not 8.24+'
);
foreach (['CURL_VERSION_SSL', 'CURL_VERSION_HTTP2', 'CURL_VERSION_LIBZ'] as $constant) {
    phprt_check(defined($constant), "{$constant} missing");
}
phprt_check(($version['features'] & CURL_VERSION_SSL) !== 0, 'libcurl built without SSL');
phprt_check(($version['features'] & CURL_VERSION_HTTP2) !== 0, 'libcurl built without HTTP2');
phprt_check(($version['features'] & CURL_VERSION_LIBZ) !== 0, 'libcurl built without zlib');
phprt_check(!empty($version['ssl_version']), 'libcurl ssl_version missing');
phprt_check(
    isset($version['protocols'])
        && in_array('http', $version['protocols'], true)
        && in_array('https', $version['protocols'], true),
    'libcurl protocols missing http/https'
);

$ch = curl_init();
phprt_check($ch !== false, 'curl_init failed');
phprt_check(curl_setopt($ch, CURLOPT_URL, 'http://127.0.0.1:1/') !== false, 'curl_setopt failed');
phprt_check(curl_setopt($ch, CURLOPT_RETURNTRANSFER, true) !== false, 'curl_setopt RETURNTRANSFER failed');
$multi = curl_multi_init();
phprt_check($multi !== false, 'curl_multi_init failed');
phprt_check(curl_multi_add_handle($multi, $ch) === 0, 'curl_multi_add_handle failed');
curl_multi_remove_handle($multi, $ch);
curl_multi_close($multi);
