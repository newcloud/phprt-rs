<?php
declare(strict_types=1);

/*
 * 纯 PHP（curl + hash_hmac）AWS Signature V4 签名库和 presigned URL 生成器。
 *
 * 不依赖 Composer/AWS SDK。供 upload-flow.php 和其他脚本 require 使用；
 * 也可以直接作为 CLI 生成 GET/PUT presigned URL：
 *
 *   S3_ENDPOINT=http://127.0.0.1:9000 \
 *   S3_ACCESS_KEY=... S3_SECRET_KEY=... \
 *     php s3-presign.php PUT my-bucket staging/demo.txt 300 text/plain
 *
 * CLI 参数：<GET|PUT> <bucket> <key> [expires=300] [content-type]
 */

function rustfs_s3_config_from_env(): array
{
    $endpoint = rtrim(getenv('S3_ENDPOINT') ?: 'http://127.0.0.1:9000', '/');
    $accessKey = getenv('S3_ACCESS_KEY') ?: '';
    $secretKey = getenv('S3_SECRET_KEY') ?: '';
    $region = getenv('S3_REGION') ?: 'us-east-1';

    if ($accessKey === '' || $secretKey === '') {
        throw new InvalidArgumentException('需要设置 S3_ACCESS_KEY 和 S3_SECRET_KEY');
    }
    if (!preg_match('/^[A-Za-z0-9._-]+$/', $region)) {
        throw new InvalidArgumentException('S3_REGION 不合法');
    }

    $parts = parse_url($endpoint);
    if (
        !is_array($parts)
        || !isset($parts['scheme'], $parts['host'])
        || !in_array(strtolower($parts['scheme']), ['http', 'https'], true)
        || $parts['host'] === ''
        || isset($parts['query'])
        || isset($parts['fragment'])
        || isset($parts['user'])
        || isset($parts['pass'])
    ) {
        throw new InvalidArgumentException("S3_ENDPOINT 不是合法的 http(s) 基础地址: {$endpoint}");
    }

    $host = strtolower($parts['host']);
    if (str_contains($host, ':') && $host[0] !== '[') {
        $host = "[{$host}]";
    }
    if (isset($parts['port'])) {
        $host .= ':' . (int) $parts['port'];
    }
    $basePath = rtrim($parts['path'] ?? '', '/');
    if ($basePath !== '' && $basePath[0] !== '/') {
        $basePath = '/' . $basePath;
    }

    return [
        'endpoint' => strtolower($parts['scheme']) . '://' . $host . $basePath,
        'host' => $host,
        'base_path' => $basePath,
        'access_key' => $accessKey,
        'secret_key' => $secretKey,
        'region' => $region,
        'service' => 's3',
    ];
}

function rustfs_s3_encode_path(string $path): string
{
    return implode('/', array_map('rawurlencode', explode('/', $path)));
}

function rustfs_s3_split_target(string $target): array
{
    $pos = strpos($target, '?');
    $path = $pos === false ? $target : substr($target, 0, $pos);
    $query = $pos === false ? '' : substr($target, $pos + 1);
    if ($path === '' || $path[0] !== '/') {
        throw new InvalidArgumentException("S3 路径必须以 / 开头: {$target}");
    }
    return [$path, $query];
}

function rustfs_s3_canonical_query(string $query): string
{
    if ($query === '') {
        return '';
    }
    $pairs = [];
    foreach (explode('&', $query) as $part) {
        if ($part === '') {
            continue;
        }
        $eq = strpos($part, '=');
        if ($eq === false) {
            $key = rawurldecode($part);
            $value = '';
        } else {
            $key = rawurldecode(substr($part, 0, $eq));
            $value = rawurldecode(substr($part, $eq + 1));
        }
        $pairs[] = [rawurlencode($key), rawurlencode($value)];
    }
    usort($pairs, static function (array $a, array $b): int {
        return strcmp($a[0], $b[0]) ?: strcmp($a[1], $b[1]);
    });
    return implode('&', array_map(static fn (array $p): string => $p[0] . '=' . $p[1], $pairs));
}

function rustfs_s3_normalize_headers(array $headers): array
{
    $out = [];
    foreach ($headers as $name => $value) {
        if (!is_string($name) || !preg_match('/^[A-Za-z0-9-]+$/', $name)) {
            throw new InvalidArgumentException("HTTP 头名称不合法: {$name}");
        }
        if (!is_string($value) && !is_int($value)) {
            throw new InvalidArgumentException("HTTP 头 {$name} 的值必须是字符串");
        }
        $value = (string) $value;
        if (preg_match('/[\r\n]/', $value)) {
            throw new InvalidArgumentException("HTTP 头 {$name} 不能包含换行");
        }
        $lower = strtolower($name);
        $clean = preg_replace('/\s+/', ' ', trim($value)) ?? '';
        if (isset($out[$lower])) {
            $out[$lower] .= ',' . $clean;
        } else {
            $out[$lower] = $clean;
        }
    }
    return $out;
}

function rustfs_s3_signing_key(array $cfg, string $dateStamp): string
{
    $dateKey = hash_hmac('sha256', $dateStamp, 'AWS4' . $cfg['secret_key'], true);
    $regionKey = hash_hmac('sha256', $cfg['region'], $dateKey, true);
    $serviceKey = hash_hmac('sha256', $cfg['service'], $regionKey, true);
    return hash_hmac('sha256', 'aws4_request', $serviceKey, true);
}

function rustfs_s3_sign_request(array $cfg, string $method, string $target, string $body = '', array $extraHeaders = [], ?int $now = null): array
{
    [$path, $query] = rustfs_s3_split_target($target);
    $method = strtoupper($method);
    $now ??= time();
    $amzDate = gmdate('Ymd\THis\Z', $now);
    $dateStamp = substr($amzDate, 0, 8);
    $payloadHash = hash('sha256', $body);
    $scope = "{$dateStamp}/{$cfg['region']}/{$cfg['service']}/aws4_request";

    $headers = rustfs_s3_normalize_headers($extraHeaders);
    foreach (['host', 'x-amz-date', 'x-amz-content-sha256', 'authorization'] as $reserved) {
        if (isset($headers[$reserved])) {
            throw new InvalidArgumentException("不能自定义保留头: {$reserved}");
        }
    }
    $headers['host'] = $cfg['host'];
    $headers['x-amz-content-sha256'] = $payloadHash;
    $headers['x-amz-date'] = $amzDate;
    ksort($headers, SORT_STRING);

    $canonicalHeaders = '';
    foreach ($headers as $name => $value) {
        $canonicalHeaders .= $name . ':' . $value . "\n";
    }
    $signedHeaders = implode(';', array_keys($headers));
    $canonicalUri = rustfs_s3_encode_path($cfg['base_path'] . $path);
    $canonicalQuery = rustfs_s3_canonical_query($query);
    $canonicalRequest = implode("\n", [
        $method,
        $canonicalUri,
        $canonicalQuery,
        $canonicalHeaders,
        $signedHeaders,
        $payloadHash,
    ]);
    $stringToSign = "AWS4-HMAC-SHA256\n{$amzDate}\n{$scope}\n" . hash('sha256', $canonicalRequest);
    $signature = hash_hmac('sha256', $stringToSign, rustfs_s3_signing_key($cfg, $dateStamp));
    $authorization = "AWS4-HMAC-SHA256 Credential={$cfg['access_key']}/{$scope}, "
        . "SignedHeaders={$signedHeaders}, Signature={$signature}";

    $requestHeaders = ["Authorization: {$authorization}"];
    foreach ($headers as $name => $value) {
        if ($name === 'host') {
            continue;
        }
        $requestHeaders[] = "{$name}: {$value}";
    }
    $requestHeaders[] = 'Expect:';
    $url = $cfg['endpoint'] . $canonicalUri . ($query !== '' ? '?' . $query : '');

    return [
        'url' => $url,
        'method' => $method,
        'headers' => $requestHeaders,
    ];
}

function rustfs_s3_presign_url(
    array $cfg,
    string $method,
    string $target,
    int $expires = 300,
    array $extraHeaders = [],
    ?int $now = null
): string {
    if ($expires < 1 || $expires > 604800) {
        throw new InvalidArgumentException('presigned 有效期必须在 1..604800 秒');
    }
    [$path, $query] = rustfs_s3_split_target($target);
    if ($query !== '') {
        throw new InvalidArgumentException('presigned URL 暂不支持附加查询参数');
    }
    $method = strtoupper($method);
    $now ??= time();
    $amzDate = gmdate('Ymd\THis\Z', $now);
    $dateStamp = substr($amzDate, 0, 8);
    $scope = "{$dateStamp}/{$cfg['region']}/{$cfg['service']}/aws4_request";

    $headers = rustfs_s3_normalize_headers($extraHeaders);
    foreach (['host', 'x-amz-date', 'x-amz-content-sha256', 'authorization'] as $reserved) {
        if (isset($headers[$reserved])) {
            throw new InvalidArgumentException("不能自定义保留头: {$reserved}");
        }
    }
    $headers['host'] = $cfg['host'];
    ksort($headers, SORT_STRING);

    $canonicalHeaders = '';
    foreach ($headers as $name => $value) {
        $canonicalHeaders .= $name . ':' . $value . "\n";
    }
    $signedHeaders = implode(';', array_keys($headers));

    $params = [
        'X-Amz-Algorithm' => 'AWS4-HMAC-SHA256',
        'X-Amz-Credential' => "{$cfg['access_key']}/{$scope}",
        'X-Amz-Date' => $amzDate,
        'X-Amz-Expires' => (string) $expires,
        'X-Amz-SignedHeaders' => $signedHeaders,
    ];
    ksort($params, SORT_STRING);
    $pairs = [];
    foreach ($params as $key => $value) {
        $pairs[] = rawurlencode($key) . '=' . rawurlencode($value);
    }
    $canonicalQuery = implode('&', $pairs);
    $canonicalUri = rustfs_s3_encode_path($cfg['base_path'] . $path);
    $canonicalRequest = implode("\n", [
        $method,
        $canonicalUri,
        $canonicalQuery,
        $canonicalHeaders,
        $signedHeaders,
        'UNSIGNED-PAYLOAD',
    ]);
    $stringToSign = "AWS4-HMAC-SHA256\n{$amzDate}\n{$scope}\n" . hash('sha256', $canonicalRequest);
    $signature = hash_hmac('sha256', $stringToSign, rustfs_s3_signing_key($cfg, $dateStamp));

    return $cfg['endpoint'] . $canonicalUri . '?' . $canonicalQuery . '&X-Amz-Signature=' . $signature;
}

function rustfs_s3_request(array $cfg, string $method, string $target, string $body = '', array $extraHeaders = [], ?int $now = null): array
{
    $signed = rustfs_s3_sign_request($cfg, $method, $target, $body, $extraHeaders, $now);
    $method = $signed['method'];
    $responseHeaders = [];
    $ch = curl_init($signed['url']);
    curl_setopt_array($ch, [
        CURLOPT_CUSTOMREQUEST => $method,
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_HTTPHEADER => $signed['headers'],
        CURLOPT_CONNECTTIMEOUT => 3,
        CURLOPT_TIMEOUT => 15,
        CURLOPT_NOSIGNAL => true,
        CURLOPT_HEADERFUNCTION => static function ($ch, string $line) use (&$responseHeaders): int {
            $trimmed = trim($line);
            if (preg_match('#^HTTP/\S+\s+\d{3}#', $trimmed)) {
                $responseHeaders = [];
                return strlen($line);
            }
            $colon = strpos($line, ':');
            if ($colon !== false) {
                $name = strtolower(trim(substr($line, 0, $colon)));
                $value = trim(substr($line, $colon + 1));
                if ($name !== '') {
                    $responseHeaders[$name] = $value;
                }
            }
            return strlen($line);
        },
    ]);
    if ($method === 'HEAD') {
        curl_setopt($ch, CURLOPT_NOBODY, true);
    } elseif ($method === 'PUT' || $method === 'POST' || $body !== '') {
        curl_setopt($ch, CURLOPT_POSTFIELDS, $body);
    }
    $response = curl_exec($ch);
    if ($response === false) {
        $error = curl_error($ch);
        curl_close($ch);
        return ['status' => 0, 'body' => '', 'headers' => [], 'error' => $error];
    }
    $status = (int) curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
    curl_close($ch);
    return [
        'status' => $status,
        'body' => (string) $response,
        'headers' => $responseHeaders,
        'error' => '',
    ];
}

function rustfs_s3_fail(string $message, array $response): never
{
    $detail = $response['error'] !== '' ? $response['error'] : substr($response['body'], 0, 300);
    fwrite(STDERR, "{$message}: HTTP {$response['status']} {$detail}\n");
    exit(1);
}

if (PHP_SAPI === 'cli' && realpath($_SERVER['SCRIPT_FILENAME'] ?? '') === __FILE__) {
    $args = array_slice($argv, 1);
    if (count($args) < 3) {
        fwrite(STDERR, "用法: php s3-presign.php <GET|PUT> <bucket> <key> [expires=300] [content-type]\n");
        exit(2);
    }
    $method = strtoupper($args[0]);
    if (!in_array($method, ['GET', 'PUT'], true)) {
        fwrite(STDERR, "只支持生成 GET 或 PUT presigned URL\n");
        exit(2);
    }
    $bucket = $args[1];
    $key = $args[2];
    if ($bucket === '' || str_contains($bucket, '/')) {
        fwrite(STDERR, "bucket 不合法\n");
        exit(2);
    }
    if ($key === '' || $key[0] === '/') {
        fwrite(STDERR, "key 不能为空且不能以 / 开头\n");
        exit(2);
    }
    $expiresRaw = $args[3] ?? (getenv('S3_PRESIGN_EXPIRES') ?: '300');
    if (!preg_match('/^\d+$/', (string) $expiresRaw)) {
        fwrite(STDERR, "expires 必须是正整数秒\n");
        exit(2);
    }
    $expires = (int) $expiresRaw;
    $contentType = $args[4] ?? (getenv('S3_PRESIGN_CONTENT_TYPE') ?: '');
    $extraHeaders = [];
    if ($contentType !== '') {
        $extraHeaders['content-type'] = $contentType;
    }
    try {
        $cfg = rustfs_s3_config_from_env();
        $path = "/{$bucket}/{$key}";
        echo rustfs_s3_presign_url($cfg, $method, $path, $expires, $extraHeaders) . "\n";
    } catch (Throwable $e) {
        fwrite(STDERR, $e->getMessage() . "\n");
        exit(1);
    }
}
