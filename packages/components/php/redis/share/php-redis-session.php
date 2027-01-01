<?php
declare(strict_types=1);

/*
 * 验证 PHP session 写入 Redis：
 *   1. session_start() 写入 session 并关闭；
 *   2. 用 Redis 类直接读取 PHPREDIS_SESSION:<sid>，确认数据落到 Redis；
 *   3. 用同一 session id 重新 session_start()，读出并更新数据后再读一次。
 *
 * 运行前必须把 session.save_handler 设为 redis，session.save_path 指向 Redis，
 * 例如（CLI 的 -d 按 php.ini 语法解析，带查询参数的值要保留双引号）：
 *   php -d session.save_handler=redis \
 *     -d 'session.save_path="tcp://127.0.0.1:6379?database=0&prefix=PHPREDIS_SESSION:&timeout=2&read_timeout=2"' \
 *     share/php-redis-session.php
 *
 * 环境变量：
 *   REDIS_HOST       默认 127.0.0.1
 *   REDIS_PORT       默认 6379
 *   REDIS_DB         默认 0
 *   SESSION_PREFIX   默认 PHPREDIS_SESSION:
 */

$handler = ini_get('session.save_handler');
if ($handler !== 'redis') {
    fwrite(STDERR, "session.save_handler 当前为 '{$handler}'，需要先用 -d 或 php.ini 设为 redis\n");
    exit(2);
}
if (!extension_loaded('redis') || !class_exists('Redis')) {
    fwrite(STDERR, "PHP 缺少 redis 扩展或 Redis 类\n");
    exit(2);
}

$host = getenv('REDIS_HOST') ?: '127.0.0.1';
$port = (int) (getenv('REDIS_PORT') ?: 6379);
$db = (int) (getenv('REDIS_DB') ?: 0);
$prefix = getenv('SESSION_PREFIX');
if ($prefix === false) {
    $prefix = 'PHPREDIS_SESSION:';
}

$sid = 'redis' . getmypid() . bin2hex(random_bytes(8));
$key = $prefix . $sid;
$nonce = bin2hex(random_bytes(8));

$redis = new Redis();

try {
    ini_set('session.use_strict_mode', '0');

    session_id($sid);
    if (!session_start()) {
        throw new RuntimeException('首次 session_start 失败');
    }
    $_SESSION['nonce'] = $nonce;
    $_SESSION['count'] = 1;
    if (!session_write_close()) {
        throw new RuntimeException('首次 session_write_close 失败');
    }

    if (!$redis->connect($host, $port, 2.0)) {
        throw new RuntimeException("连接 {$host}:{$port} 失败");
    }
    if (!$redis->select($db)) {
        throw new RuntimeException("选择 Redis database {$db} 失败");
    }
    $raw = $redis->get($key);
    if (!is_string($raw) || $raw === '' || !str_contains($raw, $nonce)) {
        throw new RuntimeException("Redis 里没有找到 session key {$key}");
    }

    session_id($sid);
    if (!session_start()) {
        throw new RuntimeException('第二次 session_start 失败');
    }
    if (($_SESSION['nonce'] ?? null) !== $nonce || ($_SESSION['count'] ?? null) !== 1) {
        session_write_close();
        throw new RuntimeException('第二次 session_start 读回的数据不一致');
    }
    $_SESSION['count'] = 2;
    if (!session_write_close()) {
        throw new RuntimeException('第二次 session_write_close 失败');
    }

    session_id($sid);
    if (!session_start()) {
        throw new RuntimeException('第三次 session_start 失败');
    }
    $resumed = ($_SESSION['nonce'] ?? null) === $nonce && ($_SESSION['count'] ?? null) === 2;
    session_write_close();
    if (!$resumed) {
        throw new RuntimeException('第三次 session_start 读回的数据不一致');
    }
} catch (Throwable $e) {
    if (session_status() === PHP_SESSION_ACTIVE) {
        session_write_close();
    }
    fwrite(STDERR, "PHP Redis session 测试失败: " . $e->getMessage() . "\n");
    try {
        $redis->del($key);
    } catch (Throwable) {
    }
    exit(1);
}

try {
    $redis->del($key);
} catch (Throwable) {
}

echo "handler={$handler}\n";
echo "connected={$host}:{$port} db={$db} prefix={$prefix}\n";
echo "key={$key} read/write/resume=ok\n";
echo "PHP_REDIS_SESSION_OK\n";
