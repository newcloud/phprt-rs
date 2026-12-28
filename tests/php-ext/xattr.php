<?php
// xattr 烟测：set/get/list/remove、CREATE/REPLACE、命名空间标记、二进制值与错误路径。
// 需要在支持 user.* 扩展属性的文件系统上运行。

declare(strict_types=1);

function xattr_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

xattr_check(extension_loaded('xattr'), 'xattr extension not loaded');
foreach ([
    'XATTR_CREATE', 'XATTR_REPLACE', 'XATTR_DONTFOLLOW', 'XATTR_USER',
    'XATTR_ROOT', 'XATTR_TRUSTED', 'XATTR_SYSTEM', 'XATTR_SECURITY', 'XATTR_ALL',
] as $constant) {
    xattr_check(defined($constant), "missing constant {$constant}");
}
xattr_check(XATTR_CREATE === 1, 'XATTR_CREATE value');
xattr_check(XATTR_REPLACE === 2, 'XATTR_REPLACE value');
xattr_check(XATTR_ROOT === XATTR_TRUSTED, 'XATTR_ROOT alias');

$dir = sys_get_temp_dir() . '/xattr-smoke-' . getmypid();
@mkdir($dir, 0700, true);
$file = $dir . '/file.txt';
file_put_contents($file, 'hello');

if (!xattr_supported($file)) {
    @unlink($file);
    @rmdir($dir);
    fwrite(STDERR, "SKIP: filesystem does not support user.* xattrs\n");
    exit(0);
}
xattr_check(xattr_supported($file) === true, 'xattr_supported');

xattr_check(xattr_set($file, 'php.smoke', 'v1'), 'set new');
xattr_check(xattr_get($file, 'php.smoke') === 'v1', 'get new');
xattr_check(xattr_get($file, 'user.php.smoke', XATTR_ALL) === 'v1', 'get with XATTR_ALL');
xattr_check(xattr_set($file, 'php.smoke', 'v2', XATTR_REPLACE), 'replace existing');
xattr_check(xattr_get($file, 'php.smoke', XATTR_USER) === 'v2', 'get replaced');

$list = xattr_list($file);
xattr_check(is_array($list) && in_array('php.smoke', $list, true), 'list default namespace');
$all = xattr_list($file, XATTR_ALL);
xattr_check(is_array($all) && in_array('user.php.smoke', $all, true), 'list all namespaces');

// CREATE 只能创建不存在的属性；REPLACE 只能替换已存在的属性。
xattr_check(@xattr_set($file, 'php.smoke', 'v3', XATTR_CREATE) === false, 'CREATE on existing');
xattr_check(xattr_get($file, 'php.smoke') === 'v2', 'existing unchanged');
xattr_check(@xattr_set($file, 'php.missing', 'x', XATTR_REPLACE) === false, 'REPLACE on missing');
xattr_check(xattr_set($file, 'php.created', 'yes', XATTR_CREATE), 'CREATE new');
xattr_check(xattr_get($file, 'php.created') === 'yes', 'get created');

// 二进制值按长度往返，NUL 字节不能截断。
$binary = "a\0b\xff";
xattr_check(xattr_set($file, 'php.binary', $binary), 'set binary');
xattr_check(xattr_get($file, 'php.binary') === $binary, 'get binary');

// 缺失属性返回 false 且不发 warning。
$warnings = [];
set_error_handler(static function (int $errno, string $errstr) use (&$warnings): bool {
    $warnings[] = $errstr;
    return true;
});
$missing = xattr_get($file, 'php.missing');
$xattr_list_ok = is_array(xattr_list($file));
restore_error_handler();
xattr_check($missing === false, 'get missing returns false');
xattr_check($warnings === [], 'get missing has no warning');
xattr_check($xattr_list_ok, 'list after missing');

xattr_check(xattr_remove($file, 'php.smoke'), 'remove php.smoke');
xattr_check(xattr_get($file, 'php.smoke') === false, 'get after remove');
xattr_check(@xattr_remove($file, 'php.smoke') === false, 'remove missing');
xattr_check(xattr_remove($file, 'php.created'), 'remove php.created');
xattr_check(xattr_remove($file, 'php.binary'), 'remove php.binary');

// 不存在的路径：warning + false。
xattr_check(@xattr_set($dir . '/nope', 'php.smoke', 'x') === false, 'set on missing path');
xattr_check(@xattr_get($dir . '/nope', 'php.smoke') === false, 'get on missing path');

@unlink($file);
@rmdir($dir);
echo "xattr smoke ok\n";
