<?php
declare(strict_types=1);

/*
 * 用 PHP rdkafka 扩展连接 Kafka：发送一条消息，再从同一个 topic 读回。
 *
 * 环境变量：
 *   KAFKA_BOOTSTRAP  默认 127.0.0.1:19092
 *   KAFKA_TOPIC      默认 php-smoke
 */

if (!extension_loaded('rdkafka')) {
    fwrite(STDERR, "PHP 缺少 rdkafka 扩展\n");
    exit(2);
}

$bootstrap = getenv('KAFKA_BOOTSTRAP') ?: '127.0.0.1:19092';
$topicName = getenv('KAFKA_TOPIC') ?: 'php-smoke';
$payload = json_encode([
    'source' => 'php',
    'time' => date(DATE_ATOM),
    'nonce' => bin2hex(random_bytes(8)),
], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);

echo "[produce] bootstrap={$bootstrap} topic={$topicName} payload={$payload}\n";

$deliveryError = null;
$deliveredOffset = null;

$producerConf = new RdKafka\Conf();
$producerConf->set('bootstrap.servers', $bootstrap);
$producerConf->set('socket.timeout.ms', '10000');
$producerConf->set('message.timeout.ms', '10000');
$producerConf->setDrMsgCb(function (RdKafka\Producer $producer, RdKafka\Message $message) use (&$deliveryError, &$deliveredOffset): void {
    if ($message->err !== RD_KAFKA_RESP_ERR_NO_ERROR) {
        $deliveryError = $message->errstr();
        return;
    }
    $deliveredOffset = $message->offset;
});

$producer = new RdKafka\Producer($producerConf);
$topic = $producer->newTopic($topicName);
$topic->produce(RD_KAFKA_PARTITION_UA, 0, $payload);
$remaining = $producer->flush(10000);

if ($deliveryError !== null) {
    fwrite(STDERR, "[produce] 投递失败: {$deliveryError}\n");
    exit(1);
}
if ($remaining !== 0 || $deliveredOffset === null) {
    fwrite(STDERR, "[produce] 10 秒内未确认投递（队列剩余 {$remaining} 条）\n");
    exit(1);
}
echo "[produce] 已确认投递 offset={$deliveredOffset}\n";

$group = 'php-smoke-' . getmypid() . '-' . bin2hex(random_bytes(4));
$consumerConf = new RdKafka\Conf();
$consumerConf->set('bootstrap.servers', $bootstrap);
$consumerConf->set('group.id', $group);
$consumerConf->set('auto.offset.reset', 'earliest');
$consumerConf->set('enable.auto.commit', 'false');
$consumerConf->set('socket.timeout.ms', '10000');

$consumer = new RdKafka\KafkaConsumer($consumerConf);
$consumer->subscribe([$topicName]);
echo "[consume] group={$group} 开始订阅\n";

$deadline = microtime(true) + 20;
while (microtime(true) < $deadline) {
    $message = $consumer->consume(1000);
    if ($message->err === RD_KAFKA_RESP_ERR__TIMED_OUT
        || $message->err === RD_KAFKA_RESP_ERR__PARTITION_EOF) {
        continue;
    }
    if ($message->err !== RD_KAFKA_RESP_ERR_NO_ERROR) {
        fwrite(STDERR, "[consume] 失败: {$message->errstr()}\n");
        $consumer->close();
        exit(1);
    }
    if ($message->payload !== $payload) {
        continue;
    }
    echo "[consume] 收到匹配消息 partition={$message->partition} offset={$message->offset} payload={$message->payload}\n";
    $consumer->close();
    echo "PHP_KAFKA_SMOKE_OK\n";
    exit(0);
}

fwrite(STDERR, "[consume] 20 秒内未收到刚发送的消息\n");
$consumer->close();
exit(1);
