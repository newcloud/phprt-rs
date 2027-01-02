<?php
declare(strict_types=1);

/*
 * 用纯 PHP（curl + hash_hmac）实现 AWS Signature V4 的最小 S3 客户端，对 RustFS
 * 做 bucket/object 创建、读回、列表、删除测试；不依赖 Composer 或 AWS SDK。
 *
 * 环境变量：
 *   S3_ENDPOINT        默认 http://127.0.0.1:9000
 *   S3_ACCESS_KEY      必填
 *   S3_SECRET_KEY      必填
 *   S3_REGION          默认 us-east-1
 *   S3_BUCKET_PREFIX   桶名前缀，默认 rustfs-share
 *   S3_EXPECT_AUTH_DENIED=1  只用错误签名探测 403/401，成功时输出
 *                            PHP_S3_AUTH_DENIED_OK
 */

foreach (['curl', 'hash', 'json'] as $ext) {
    if (!extension_loaded($ext)) {
        fwrite(STDERR, "PHP 缺少 {$ext} 扩展\n");
        exit(2);
    }
}

$endpoint = rtrim(getenv('S3_ENDPOINT') ?: 'http://127.0.0.1:9000', '/');
$accessKey = getenv('S3_ACCESS_KEY') ?: '';
$secretKey = getenv('S3_SECRET_KEY') ?: '';
$region = getenv('S3_REGION') ?: 'us-east-1';
$expectDenied = getenv('S3_EXPECT_AUTH_DENIED') === '1';

if ($accessKey === '' || $secretKey === '') {
    fwrite(STDERR, "需要设置 S3_ACCESS_KEY 和 S3_SECRET_KEY\n");
    exit(2);
}

$endpointParts = parse_url($endpoint);
if (!is_array($endpointParts) || !isset($endpointParts['scheme'], $endpointParts['host'])) {
    fwrite(STDERR, "S3_ENDPOINT 不是合法 URL: {$endpoint}\n");
    exit(2);
}
$host = $endpointParts['host'];
if (isset($endpointParts['port'])) {
    $host .= ':' . $endpointParts['port'];
}
$service = 's3';

function s3_sign(string $method, string $path, string $body): array
{
    global $endpoint, $host, $accessKey, $secretKey, $region, $service;

    $segments = explode('/', $path);
    $canonicalUri = implode('/', array_map(static fn (string $s): string => rawurlencode($s), $segments));
    $payloadHash = hash('sha256', $body);
    $amzDate = gmdate('Ymd\THis\Z');
    $dateStamp = substr($amzDate, 0, 8);
    $canonicalHeaders = "host:{$host}\n"
        . "x-amz-content-sha256:{$payloadHash}\n"
        . "x-amz-date:{$amzDate}\n";
    $signedHeaders = 'host;x-amz-content-sha256;x-amz-date';
    $canonicalRequest = "{$method}\n{$canonicalUri}\n\n"
        . "{$canonicalHeaders}\n"
        . "{$signedHeaders}\n"
        . $payloadHash;

    $scope = "{$dateStamp}/{$region}/{$service}/aws4_request";
    $stringToSign = "AWS4-HMAC-SHA256\n{$amzDate}\n{$scope}\n"
        . hash('sha256', $canonicalRequest);

    $kDate = hash_hmac('sha256', $dateStamp, 'AWS4' . $secretKey, true);
    $kRegion = hash_hmac('sha256', $region, $kDate, true);
    $kService = hash_hmac('sha256', $service, $kRegion, true);
    $kSigning = hash_hmac('sha256', 'aws4_request', $kService, true);
    $signature = hash_hmac('sha256', $stringToSign, $kSigning);

    $authorization = "AWS4-HMAC-SHA256 Credential={$accessKey}/{$scope}, "
        . "SignedHeaders={$signedHeaders}, Signature={$signature}";
    return [
        "Authorization: {$authorization}",
        "x-amz-content-sha256: {$payloadHash}",
        "x-amz-date: {$amzDate}",
        'Expect:',
    ];
}

function s3_request(string $method, string $path, string $body = ''): array
{
    global $endpoint;

    $headers = s3_sign($method, $path, $body);
    $ch = curl_init($endpoint . $path);
    curl_setopt_array($ch, [
        CURLOPT_CUSTOMREQUEST => $method,
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_HTTPHEADER => $headers,
        CURLOPT_CONNECTTIMEOUT => 3,
        CURLOPT_TIMEOUT => 10,
        CURLOPT_NOSIGNAL => true,
    ]);
    if ($method === 'PUT' || $body !== '') {
        curl_setopt($ch, CURLOPT_POSTFIELDS, $body);
    }
    $response = curl_exec($ch);
    if ($response === false) {
        $error = curl_error($ch);
        curl_close($ch);
        return ['status' => 0, 'body' => '', 'error' => $error];
    }
    $status = (int) curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
    curl_close($ch);
    return ['status' => $status, 'body' => (string) $response, 'error' => ''];
}

function fail(string $message, array $response): never
{
    $detail = $response['error'] !== '' ? $response['error'] : substr($response['body'], 0, 300);
    fwrite(STDERR, "{$message}: HTTP {$response['status']} {$detail}\n");
    exit(1);
}

if ($expectDenied) {
    $response = s3_request('GET', '/');
    if (in_array($response['status'], [401, 403], true)) {
        echo "auth_denied=HTTP {$response['status']}\n";
        echo "PHP_S3_AUTH_DENIED_OK\n";
        exit(0);
    }
    fail('错误凭证本应被拒绝', $response);
}

$bucketPrefix = strtolower(preg_replace('/[^a-z0-9-]/', '-', getenv('S3_BUCKET_PREFIX') ?: 'rustfs-share'));
$bucket = trim($bucketPrefix, '-') . '-' . getmypid() . '-' . bin2hex(random_bytes(4));
$objectKey = 'obj-' . bin2hex(random_bytes(4)) . '.txt';
$payload = json_encode(
    ['source' => 'php-s3-smoke', 'nonce' => bin2hex(random_bytes(8))],
    JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE,
);
$objectPath = "/{$bucket}/{$objectKey}";

try {
    $r = s3_request('PUT', "/{$bucket}");
    if (!in_array($r['status'], [200, 201], true)) {
        fail('创建 bucket 失败', $r);
    }

    $r = s3_request('PUT', $objectPath, $payload);
    if ($r['status'] !== 200) {
        fail('上传对象失败', $r);
    }

    $r = s3_request('GET', $objectPath);
    if ($r['status'] !== 200 || $r['body'] !== $payload) {
        fail('读取对象或内容比对失败', $r);
    }

    $r = s3_request('GET', "/{$bucket}");
    if ($r['status'] !== 200 || !str_contains($r['body'], "<Key>{$objectKey}</Key>")) {
        fail('列举 bucket 未找到刚上传的对象', $r);
    }

    $r = s3_request('DELETE', $objectPath);
    if (!in_array($r['status'], [200, 204], true)) {
        fail('删除对象失败', $r);
    }

    $r = s3_request('GET', $objectPath);
    if ($r['status'] !== 404) {
        fail('对象删除后仍可读取', $r);
    }

    $r = s3_request('DELETE', "/{$bucket}");
    if (!in_array($r['status'], [200, 204], true)) {
        fail('删除 bucket 失败', $r);
    }
} catch (Throwable $e) {
    fwrite(STDERR, 'PHP S3 smoke 异常: ' . $e->getMessage() . "\n");
    exit(1);
}

echo "endpoint={$endpoint}\n";
echo "bucket={$bucket} object={$objectKey} bytes=" . strlen($payload) . "\n";
echo "create/put/get/list/delete=ok\n";
echo "PHP_S3_SMOKE_OK\n";
