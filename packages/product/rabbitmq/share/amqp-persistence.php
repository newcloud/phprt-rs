<?php
declare(strict_types=1);

/*
 * 持久化测试用 PHP amqp 脚本：在 durable 队列发布持久消息，或从同一队列取回
 * 并校验消息后删除队列。
 *
 * 环境变量：
 *   AMQP_ACTION   publish 或 consume
 *   AMQP_HOST     默认 127.0.0.1
 *   AMQP_PORT     默认 5672
 *   AMQP_USER     默认 guest
 *   AMQP_PASSWORD 默认 guest
 *   AMQP_VHOST    默认 /
 *   AMQP_QUEUE    durable 队列名（必填或由脚本生成）
 *   AMQP_PAYLOAD  消息体
 */

if (!extension_loaded('amqp')) {
    fwrite(STDERR, "PHP 缺少 amqp 扩展\n");
    exit(2);
}

$action = getenv('AMQP_ACTION') ?: '';
if ($action !== 'publish' && $action !== 'consume') {
    fwrite(STDERR, "AMQP_ACTION 必须是 publish 或 consume\n");
    exit(2);
}

$host = getenv('AMQP_HOST') ?: '127.0.0.1';
$port = (int) (getenv('AMQP_PORT') ?: '5672');
$user = getenv('AMQP_USER') ?: 'guest';
$password = getenv('AMQP_PASSWORD') ?: 'guest';
$vhost = getenv('AMQP_VHOST') ?: '/';
$nonce = bin2hex(random_bytes(4));
$queueName = getenv('AMQP_QUEUE') ?: 'php_amqp_persist_' . getmypid() . '_' . $nonce;
$payload = getenv('AMQP_PAYLOAD') ?: 'persist-' . $nonce;

$connection = new AMQPConnection([
    'host' => $host,
    'port' => $port,
    'login' => $user,
    'password' => $password,
    'vhost' => $vhost,
]);

$queue = null;
$deleted = false;
try {
    $connection->connect();
    $channel = new AMQPChannel($connection);
    $queue = new AMQPQueue($channel);
    $queue->setName($queueName);
    $queue->setFlags(AMQP_DURABLE);
    $queue->declareQueue();

    if ($action === 'publish') {
        $exchange = new AMQPExchange($channel);
        $exchange->setName('');
        $exchange->setType(AMQP_EX_TYPE_DIRECT);
        $exchange->publish(
            $payload,
            $queueName,
            AMQP_NOPARAM,
            ['delivery_mode' => AMQP_DELIVERY_MODE_PERSISTENT],
        );
        echo "published={$payload}\n";
    } else {
        $message = $queue->get(AMQP_AUTOACK);
        if ($message === false || $message === null) {
            throw new RuntimeException("队列 {$queueName} 没有收到持久消息");
        }
        $body = $message->getBody();
        if ($body !== $payload) {
            throw new RuntimeException("消息内容不符：期望 {$payload}，实际 {$body}");
        }
        echo "consumed={$body}\n";
        $queue->delete();
        $deleted = true;
    }
} finally {
    if ($action === 'consume' && $queue !== null && !$deleted) {
        try {
            $queue->delete();
        } catch (Throwable) {
        }
    }
    try {
        $connection->disconnect();
    } catch (Throwable) {
    }
}
