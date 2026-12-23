<?php

declare(strict_types=1);

// sqlite3 扩展功能烟测；由入口或组件测试脚本执行，任何失败必须非 0 退出。
function phprt_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

phprt_check(extension_loaded('sqlite3'), 'sqlite3 extension not loaded');
$version = SQLite3::version();
phprt_check(is_array($version) && isset($version['versionString']), 'SQLite3::version() failed');
phprt_check(
    version_compare($version['versionString'], '3.55.0', '>='),
    'SQLite library version is not 3.55+'
);

$db = new SQLite3(':memory:');
phprt_check(
    (int) $db->querySingle("SELECT sqlite_compileoption_used('ENABLE_COLUMN_METADATA')") === 1,
    'SQLite was not built with SQLITE_ENABLE_COLUMN_METADATA'
);
phprt_check($db->exec('CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT)'), 'CREATE TABLE failed');
phprt_check($db->exec("INSERT INTO t (name) VALUES ('hello')"), 'INSERT failed');
phprt_check($db->querySingle('SELECT name FROM t WHERE id = 1') === 'hello', 'SELECT mismatch');
$db->close();
