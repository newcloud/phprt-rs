<?php
declare(strict_types=1);

/*
 * PHP amqp 扩展连接 RabbitMQ：声明一条 durable 队列，经默认交换机发送一条消息，
 * 取回并校验消息体，最后删除队列。
 *
 * 环境变量：
 *   AMQP_HOST     默认 127.0.0.1
 *   AMQP_PORT     默认 5672
 *   AMQP_USER     默认 guest
 *   AMQP_PASSWORD 默认 guest
 *   AMQP_VHOST    默认 /
 *   AMQP_QUEUE    测试队列名（默认 php_amqp_share_<pid>_<nonce>）
 */

if (!extension_loaded('amqp')) {
    fwrite(STDERR, "PHP 缺少 amqp 扩展\n");
    exit(2);
}

$host = getenv('AMQP_HOST') ?: '127.0.0.1';
$port = (int) (getenv('AMQP_PORT') ?: '5672');
$user = getenv('AMQP_USER') ?: 'guest';
$password = getenv('AMQP_PASSWORD') ?: 'guest';
$vhost = getenv('AMQP_VHOST') ?: '/';
$nonce = bin2hex(random_bytes(4));
$queueName = getenv('AMQP_QUEUE') ?: 'php_amqp_share_' . getmypid() . '_' . $nonce;
$payload = json_encode(
    ['source' => 'php-amqp-share', 'nonce' => $nonce],
    JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE,
);

$connection = new AMQPConnection([
    'host' => $host,
    'port' => $port,
    'login' => $user,
    'password' => $password,
    'vhost' => $vhost,
]);

$queue = null;
try {
    $connection->connect();
    $channel = new AMQPChannel($connection);
    $queue = new AMQPQueue($channel);
    $queue->setName($queueName);
    $queue->setFlags(AMQP_DURABLE);
    $queue->declareQueue();

    $exchange = new AMQPExchange($channel);
    $exchange->setName('');
    $exchange->setType(AMQP_EX_TYPE_DIRECT);
    $exchange->publish($payload, $queueName);

    $message = $queue->get(AMQP_AUTOACK);
    if ($message === false) {
        throw new RuntimeException("队列 {$queueName} 没有收到消息");
    }
    $body = $message->getBody();
    if ($body !== $payload) {
        throw new RuntimeException("消息内容不符：期望 {$payload}，实际 {$body}");
    }

    echo "connected={$host}:{$port} vhost={$vhost}\n";
    echo "queue={$queueName} durable=1\n";
    echo "received={$body}\n";
    echo "PHP_AMQP_SMOKE_OK\n";
} finally {
    if ($queue !== null) {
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
