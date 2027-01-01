<?php
declare(strict_types=1);

/*
 * 验证 PHP session 写入 Memcached：
 *   1. session_start() 写入 session 并关闭；
 *   2. 用 Memcached 类直接读取 memcached.sess_prefix + session id，确认数据落到
 *      Memcached；
 *   3. 用同一 session id 重新 session_start()，读出并更新数据后再读一次。
 *
 * 运行前把 session.save_handler 设为 memcached，session.save_path 指向 Memcached，
 * 例如：
 *   php -d session.save_handler=memcached \
 *     -d 'session.save_path=127.0.0.1:11211' \
 *     share/php-memcached-session.php
 *
 * 环境变量：
 *   MEMCACHED_HOST  默认 127.0.0.1
 *   MEMCACHED_PORT  默认 11211
 *   SESSION_PREFIX  默认取 ini 的 memcached.sess_prefix（通常 memc.sess.key.）
 */

$handler = ini_get('session.save_handler');
if ($handler !== 'memcached') {
    fwrite(STDERR, "session.save_handler 当前为 '{$handler}'，需要先用 -d 或 php.ini 设为 memcached\n");
    exit(2);
}
if (!extension_loaded('memcached') || !class_exists('Memcached')) {
    fwrite(STDERR, "PHP 缺少 memcached 扩展或 Memcached 类\n");
    exit(2);
}
if (!defined('Memcached::HAVE_SESSION') || !Memcached::HAVE_SESSION) {
    fwrite(STDERR, "当前 memcached 扩展未启用 session 支持（需要 session feature）\n");
    exit(2);
}

$host = getenv('MEMCACHED_HOST') ?: '127.0.0.1';
$port = (int) (getenv('MEMCACHED_PORT') ?: '11211');
$prefix = getenv('SESSION_PREFIX');
if ($prefix === false || $prefix === '') {
    $prefix = ini_get('memcached.sess_prefix') ?: 'memc.sess.key.';
}

$sid = 'memcached' . getmypid() . bin2hex(random_bytes(8));
$key = $prefix . $sid;
$nonce = bin2hex(random_bytes(8));

$client = new Memcached();
$client->setOption(Memcached::OPT_CONNECT_TIMEOUT, 2000);
$client->addServer($host, $port);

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

    $raw = $client->get($key);
    if (!is_string($raw) || $raw === '' || !str_contains($raw, $nonce)) {
        throw new RuntimeException("Memcached 里没有找到 session key {$key}");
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
    fwrite(STDERR, "PHP Memcached session 测试失败: " . $e->getMessage() . "\n");
    try {
        $client->delete($key);
    } catch (Throwable) {
    }
    exit(1);
}

try {
    $client->delete($key);
    $client->quit();
} catch (Throwable) {
}

echo "handler={$handler}\n";
echo "connected={$host}:{$port} prefix={$prefix}\n";
echo "key={$key} read/write/resume=ok\n";
echo "PHP_MEMCACHED_SESSION_OK\n";
