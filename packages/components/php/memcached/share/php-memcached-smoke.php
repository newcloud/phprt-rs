<?php
declare(strict_types=1);

/*
 * PHP memcached 扩展连接 Memcached：写入、读回并删除一个带过期时间的键。
 *
 * 环境变量：
 *   MEMCACHED_HOST  默认 127.0.0.1
 *   MEMCACHED_PORT  默认 11211
 */

if (!extension_loaded('memcached') || !class_exists('Memcached')) {
    fwrite(STDERR, "PHP 缺少 memcached 扩展或 Memcached 类\n");
    exit(2);
}

$host = getenv('MEMCACHED_HOST') ?: '127.0.0.1';
$port = (int) (getenv('MEMCACHED_PORT') ?: '11211');
$nonce = bin2hex(random_bytes(8));
$key = 'php-memcached-share:smoke:' . getmypid() . ':' . $nonce;
$value = json_encode(
    ['source' => 'php-memcached-share', 'nonce' => $nonce],
    JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE,
);

$client = new Memcached();
$client->setOption(Memcached::OPT_CONNECT_TIMEOUT, 2000);
if (!$client->addServer($host, $port)) {
    fwrite(STDERR, "Memcached::addServer 失败: {$host}:{$port}\n");
    exit(1);
}

try {
    if (!$client->set($key, $value, 60)) {
        throw new RuntimeException(
            'set 失败: ' . $client->getResultMessage()
            . ' (' . $client->getResultCode() . ')'
        );
    }
    $got = $client->get($key);
    if ($client->getResultCode() !== Memcached::RES_SUCCESS) {
        throw new RuntimeException(
            'get 失败: ' . $client->getResultMessage()
            . ' (' . $client->getResultCode() . ')'
        );
    }
    if ($got !== $value) {
        throw new RuntimeException("读回值不一致：期望 {$value}，实际 " . var_export($got, true));
    }
    echo "connected={$host}:{$port}\n";
    echo "key={$key} ttl=60 value={$got}\n";
    echo "PHP_MEMCACHED_SMOKE_OK\n";
} finally {
    try {
        $client->delete($key);
    } catch (Throwable) {
    }
    try {
        $client->quit();
    } catch (Throwable) {
    }
}
