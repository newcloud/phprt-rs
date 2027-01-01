<?php
declare(strict_types=1);

/*
 * 用 PHP 的 pgsql / pdo_pgsql 扩展连接 PostgreSQL，验证 PostGIS 与 pgvector 的
 * 基本 SQL 调用。
 *
 * 环境变量：
 *   PGHOST      默认 /tmp（也可以是 socket 目录）
 *   PGPORT      默认 5432
 *   PGUSER      默认 postgres
 *   PGDATABASE  默认 postgres
 *   PGPASSWORD  可选
 */

function fail(string $message): void
{
    fwrite(STDERR, "FAIL: {$message}\n");
    exit(1);
}

function check(bool $condition, string $message): void
{
    if (!$condition) {
        fail($message);
    }
}

if (!extension_loaded('pgsql')) {
    fail('PHP 缺少 pgsql 扩展');
}
if (!extension_loaded('pdo_pgsql')) {
    fail('PHP 缺少 pdo_pgsql 扩展');
}

$host = getenv('PGHOST') ?: '/tmp';
$port = getenv('PGPORT') ?: '5432';
$user = getenv('PGUSER') ?: 'postgres';
$database = getenv('PGDATABASE') ?: 'postgres';
$password = getenv('PGPASSWORD') ?: '';

$conn = pg_connect("host={$host} port={$port} user={$user} dbname={$database} password={$password}");
if ($conn === false) {
    fail('pg_connect 失败: ' . pg_last_error());
}

try {
    $pdo = new PDO(
        "pgsql:host={$host};port={$port};dbname={$database}",
        $user,
        $password,
        [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]
    );
} catch (Throwable $e) {
    fail('PDO pgsql 连接失败: ' . $e->getMessage());
}

function pgQuery($conn, string $sql): array
{
    $result = pg_query($conn, $sql);
    if ($result === false) {
        fail("pg_query 失败: " . pg_last_error($conn) . " SQL={$sql}");
    }
    return pg_fetch_all($result) ?: [];
}

function pgQueryParams($conn, string $sql, array $params): array
{
    $result = pg_query_params($conn, $sql, $params);
    if ($result === false) {
        fail("pg_query_params 失败: " . pg_last_error($conn) . " SQL={$sql}");
    }
    return pg_fetch_all($result) ?: [];
}

pgQuery($conn, 'CREATE EXTENSION IF NOT EXISTS postgis');
pgQuery($conn, 'CREATE EXTENSION IF NOT EXISTS vector');

// pgsql 扩展 + PostGIS
$row = pgQuery($conn, 'SELECT postgis_version() AS version')[0];
check(strpos($row['version'], '3.6') === 0, 'postgis_version 不是 3.6');

$row = pgQuery($conn, "SELECT ST_Distance(ST_GeomFromText('POINT(0 0)'), ST_GeomFromText('POINT(3 4)')) AS d")[0];
check(abs((float)$row['d'] - 5.0) < 1e-9, 'ST_Distance 结果不是 5');

$row = pgQueryParams($conn, 'SELECT ST_AsGeoJSON(ST_GeomFromText($1)) AS j', ['POINT(1 2)'])[0];
check(strpos($row['j'], '"coordinates":[1,2]') !== false, 'ST_AsGeoJSON 输出不符');

// pgsql 扩展 + pgvector
$row = pgQuery($conn, "SELECT extversion FROM pg_extension WHERE extname = 'vector'")[0];
check($row['extversion'] === '1.0.0', 'pgvector 版本不是 1.0.0');

pgQuery($conn, 'CREATE TEMP TABLE php_vec_pgsql (id int, embedding vector(3))');
pgQuery($conn, "INSERT INTO php_vec_pgsql VALUES (1, '[1,2,3]'), (2, '[4,5,6]')");
$row = pgQuery($conn, "SELECT id FROM php_vec_pgsql ORDER BY embedding <-> '[1,2,3]' LIMIT 1")[0];
check((int)$row['id'] === 1, 'pgvector 最近邻查询结果不符');

$row = pgQueryParams(
    $conn,
    'SELECT CAST($1 AS vector) <-> CAST($2 AS vector) AS d',
    ['[1,2,3]', '[1,2,3]']
)[0];
check(abs((float)$row['d']) < 1e-9, 'pgvector 参数化距离查询失败');

// PDO pgsql 扩展 + PostGIS / pgvector
$version = $pdo->query('SELECT postgis_version()')->fetchColumn();
check(is_string($version) && strpos($version, '3.6') === 0, 'PDO postgis_version 不是 3.6');

$distance = $pdo->query("SELECT ST_Distance(ST_GeomFromText('POINT(0 0)'), ST_GeomFromText('POINT(3 4)'))")->fetchColumn();
check(abs((float)$distance - 5.0) < 1e-9, 'PDO ST_Distance 结果不是 5');

$pdo->exec('CREATE TEMP TABLE php_vec_pdo (id int, embedding vector(3))');
$stmt = $pdo->prepare('INSERT INTO php_vec_pdo VALUES (?, CAST(? AS vector))');
$stmt->execute([1, '[1,2,3]']);
$stmt->execute([2, '[4,5,6]']);
$id = $pdo->query("SELECT id FROM php_vec_pdo ORDER BY embedding <-> '[1,2,3]' LIMIT 1")->fetchColumn();
check((int)$id === 1, 'PDO pgvector 最近邻查询结果不符');

$stmt = $pdo->prepare('SELECT CAST(? AS vector) <-> CAST(? AS vector)');
$stmt->execute(['[1,2,3]', '[1,2,3]']);
$d = $stmt->fetchColumn();
check(abs((float)$d) < 1e-9, 'PDO pgvector 参数化距离查询失败');

echo "PHP_PGSQL_POSTGIS_PGVECTOR_OK\n";
