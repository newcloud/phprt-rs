<?php

declare(strict_types=1);

// pdo_sqlite 扩展功能烟测；由入口或组件测试脚本执行，任何失败必须非 0 退出。
function phprt_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

phprt_check(extension_loaded('pdo_sqlite'), 'pdo_sqlite extension not loaded');
phprt_check(class_exists('PDO'), 'PDO class missing');
phprt_check(in_array('sqlite', PDO::getAvailableDrivers(), true), 'PDO sqlite driver missing');

$pdo = new PDO('sqlite::memory:');
$pdo->setAttribute(PDO::ATTR_ERRMODE, PDO::ERRMODE_EXCEPTION);
$pdo->exec('CREATE TABLE phprt_pdo_sqlite_test (id INTEGER PRIMARY KEY, name TEXT)');
$stmt = $pdo->prepare('INSERT INTO phprt_pdo_sqlite_test (name) VALUES (?)');
$stmt->execute(['hello']);
phprt_check(
    $pdo->query('SELECT name FROM phprt_pdo_sqlite_test WHERE id = 1')->fetchColumn() === 'hello',
    'PDO sqlite SELECT mismatch'
);

$stmt = $pdo->query('SELECT id, name FROM phprt_pdo_sqlite_test');
phprt_check($stmt !== false, 'PDO sqlite metadata query failed');
$metadata = $stmt->getColumnMeta(0);
phprt_check(
    ($metadata['table'] ?? null) === 'phprt_pdo_sqlite_test',
    'PDO sqlite column metadata does not include the origin table'
);
