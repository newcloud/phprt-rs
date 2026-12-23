<?php

declare(strict_types=1);

// redis 扩展功能烟测；由入口或组件测试脚本执行，任何失败必须非 0 退出。
function phprt_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

phprt_check(extension_loaded('redis'), 'redis extension not loaded');
phprt_check(
    is_string(phpversion('redis')) && version_compare(phpversion('redis'), '6.4.0', '>='),
    'redis version is not 6.4+'
);

phprt_check(class_exists('Redis'), 'Redis class missing');
phprt_check(class_exists('RedisException'), 'RedisException class missing');
phprt_check(class_exists('RedisCluster'), 'RedisCluster class missing');
phprt_check(defined('Redis::SERIALIZER_PHP'), 'Redis::SERIALIZER_PHP missing');
phprt_check(defined('Redis::SERIALIZER_JSON'), 'Redis::SERIALIZER_JSON missing');

$methods = get_class_methods('Redis');
foreach (['connect', 'get', 'set', 'exists', 'del'] as $method) {
    phprt_check(in_array($method, $methods, true), "Redis::{$method} missing");
}

// 无 Redis 服务环境下，只检查对象初始化和常量/配置存在性，不做网络连接。
$redis = new Redis();
phprt_check($redis->isConnected() === false, 'new Redis() should not be connected');
phprt_check(
    $redis->getOption(Redis::OPT_SERIALIZER) === Redis::SERIALIZER_NONE,
    'default serializer should be SERIALIZER_NONE'
);

// bundle 默认启用 session feature；有该 feature 时扩展注册 redis.session.* 配置。
phprt_check(
    ini_get('redis.session.locking_enabled') !== false,
    'redis session feature is not compiled in'
);
