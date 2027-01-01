<?php
declare(strict_types=1);

/*
 * 用 PHP amqp 扩展连接 RabbitMQ：声明一条 durable 队列，经默认交换机发送一条
 * 消息，取回并校验消息体，最后删除队列。
 *
 * 环境变量：
 *   AMQP_HOST     默认 127.0.0.1
 *   AMQP_PORT     默认 5672
 *   AMQP_USER     默认 guest
 *   AMQP_PASSWORD 默认 guest
 *   AMQP_VHOST    默认 /
 *   AMQP_QUEUE    测试队列名（默认 phprt_rmq_smoke）
 *   AMQP_PAYLOAD  消息体（默认 hello-rabbitmq-php）
 *   AMQP_CA_CERT  可选，TLS 服务端 CA 证书路径
 *   AMQP_CERT     可选，TLS 客户端证书路径
 *   AMQP_KEY      可选，TLS 客户端私钥路径
 *   AMQP_VERIFY   可选，1/0（默认启用对端证书校验；设置 AMQP_CA_CERT 时一同使用）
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
$queueName = getenv('AMQP_QUEUE') ?: 'phprt_rmq_smoke';
$payload = getenv('AMQP_PAYLOAD') ?: 'hello-rabbitmq-php';

$connectionOptions = [
    'host' => $host,
    'port' => $port,
    'login' => $user,
    'password' => $password,
    'vhost' => $vhost,
];
foreach ([
    'cacert' => 'AMQP_CA_CERT',
    'cert' => 'AMQP_CERT',
    'key' => 'AMQP_KEY',
] as $option => $envName) {
    $value = getenv($envName);
    if ($value !== false && $value !== '') {
        $connectionOptions[$option] = $value;
    }
}
$verify = getenv('AMQP_VERIFY');
if ($verify !== false && $verify !== '') {
    $connectionOptions['verify'] = !in_array(strtolower(trim($verify)), ['0', 'false', 'no', 'off'], true);
}
$connection = new AMQPConnection($connectionOptions);
$connection->connect();

try {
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
        fwrite(STDERR, "队列 {$queueName} 没有收到消息\n");
        exit(1);
    }
    $body = $message->getBody();
    if ($body !== $payload) {
        fwrite(STDERR, "消息内容不符：期望 {$payload}，实际 {$body}\n");
        exit(1);
    }

    echo "php=" . PHP_VERSION
        . " amqp=" . phpversion('amqp')
        . " queue=" . $queueName
        . " received=" . $body . "\n";

    $queue->delete();
} finally {
    $connection->disconnect();
}
