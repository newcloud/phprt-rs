<?php
declare(strict_types=1);

/*
 * 用 PHP Redis 扩展连接 Redis：PING、SET/GET/DEL 一条临时 key。
 *
 * 环境变量：
 *   REDIS_HOST  默认 127.0.0.1
 *   REDIS_PORT  默认 6379
 *   REDIS_DB    默认 0
 */

if (!extension_loaded('redis')) {
    fwrite(STDERR, "PHP 缺少 redis 扩展\n");
    exit(2);
}
if (!class_exists('Redis')) {
    fwrite(STDERR, "redis 扩展里没有 Redis 类\n");
    exit(2);
}

$host = getenv('REDIS_HOST') ?: '127.0.0.1';
$port = (int) (getenv('REDIS_PORT') ?: 6379);
$db = (int) (getenv('REDIS_DB') ?: 0);

$key = 'php-redis-share:smoke:' . getmypid() . ':' . bin2hex(random_bytes(4));
$value = json_encode([
    'source' => 'php',
    'nonce' => bin2hex(random_bytes(8)),
], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);

$redis = new Redis();

try {
    if (!$redis->connect($host, $port, 2.0)) {
        throw new RuntimeException("连接 {$host}:{$port} 失败");
    }
    if (!$redis->select($db)) {
        throw new RuntimeException("选择 Redis database {$db} 失败");
    }

    $pong = $redis->ping();
    if ($pong !== true && $pong !== 'PONG' && $pong !== '+PONG') {
        throw new RuntimeException('PING 返回异常: ' . var_export($pong, true));
    }
    if ($redis->set($key, $value, ['EX' => 60]) !== true) {
        throw new RuntimeException('SET 失败');
    }
    $got = $redis->get($key);
    if ($got !== $value) {
        throw new RuntimeException('GET 内容不一致');
    }
    $ttl = $redis->ttl($key);
    if ($ttl <= 0 || $ttl > 60) {
        throw new RuntimeException("TTL 异常: {$ttl}");
    }
    $deleted = $redis->del($key);
    if ($deleted !== 1) {
        throw new RuntimeException('DEL 返回异常: ' . var_export($deleted, true));
    }
} catch (Throwable $e) {
    fwrite(STDERR, "PHP Redis smoke 测试失败: " . $e->getMessage() . "\n");
    try {
        $redis->del($key);
    } catch (Throwable) {
    }
    exit(1);
}

echo "php=", PHP_VERSION, " ", (PHP_ZTS ? 'ZTS' : 'NTS'), "\n";
echo "redis_ext=", phpversion('redis'), "\n";
echo "connected={$host}:{$port} db={$db}\n";
echo "set/get/del key={$key} ttl={$ttl} value={$value}\n";
echo "PHP_REDIS_SMOKE_OK\n";
