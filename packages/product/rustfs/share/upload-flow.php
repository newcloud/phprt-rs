<?php
declare(strict_types=1);

/*
 * RustFS 浏览器直传参考后端：服务端只负责生成 presigned PUT URL、校验 staging 对象
 * 元数据、维护状态、复制转正和清理，不转发文件内容。
 *
 * 这是可读的 CLI 参考实现，使用 JSON 状态文件（不是生产数据库），不依赖
 * Composer/AWS SDK。需要 PHP curl/hash/json 扩展。
 *
 * 环境变量：
 *   S3_ENDPOINT / S3_ACCESS_KEY / S3_SECRET_KEY / S3_REGION
 *   S3_BUCKET                  bucket 名称（setup/init 等使用）
 *   UPLOAD_STATE_FILE          JSON 状态文件路径，默认 sys_get_temp_dir()/rustfs-upload-state.json
 *   UPLOAD_TTL                 init 的默认过期秒数，默认 900
 *   UPLOAD_MAX_BYTES           init 的默认单文件大小上限，默认 1048576
 *   UPLOAD_PRESIGN_TTL         presigned PUT 默认有效期秒数，默认 300
 *   UPLOAD_LIFECYCLE_FILE      setup 使用的生活周期 XML，默认同目录 lifecycle.xml.example
 *
 * 命令：
 *   setup
 *   init --user <id> --form-token <token> --filename <name> --content-type <mime>
 *        [--max-bytes <n>] [--ttl <seconds>]
 *   complete --upload-id <id> --form-token <token>
 *   commit   --upload-id <id> --form-token <token>
 *   cancel   --upload-id <id> --form-token <token>
 *   cleanup
 */

require_once __DIR__ . '/s3-presign.php';

const FLOW_USAGE = <<<TXT
用法:
  php upload-flow.php setup
  php upload-flow.php init --user <id> --form-token <token> --filename <name> --content-type <mime> [--max-bytes <n>] [--ttl <s>]
  php upload-flow.php complete --upload-id <id> --form-token <token>
  php upload-flow.php commit --upload-id <id> --form-token <token>
  php upload-flow.php cancel --upload-id <id> --form-token <token>
  php upload-flow.php cleanup

TXT;

function flow_die(string $message, int $code = 1): never
{
    fwrite(STDERR, $message . "\n");
    exit($code);
}

function flow_bucket(): string
{
    $bucket = getenv('S3_BUCKET') ?: '';
    if (!preg_match('/^[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]$/', $bucket)) {
        throw new InvalidArgumentException('S3_BUCKET 不合法或未设置');
    }
    return $bucket;
}

function flow_int_option(string $value, string $name, int $min, int $max): int
{
    if (!preg_match('/^\d+$/', $value)) {
        throw new InvalidArgumentException("{$name} 必须是正整数");
    }
    $int = (int) $value;
    if ($int < $min || $int > $max) {
        throw new InvalidArgumentException("{$name} 必须在 {$min}..{$max}");
    }
    return $int;
}

function flow_parse_options(array $args, array $required, array $optional = []): array
{
    $values = [];
    $allowed = array_merge($required, $optional);
    for ($i = 0; $i < count($args); $i++) {
        $arg = $args[$i];
        if (!str_starts_with($arg, '--')) {
            throw new InvalidArgumentException("未知参数: {$arg}");
        }
        $name = substr($arg, 2);
        $value = null;
        $eq = strpos($name, '=');
        if ($eq !== false) {
            $value = substr($name, $eq + 1);
            $name = substr($name, 0, $eq);
        }
        if (!in_array($name, $allowed, true)) {
            throw new InvalidArgumentException("未知选项: --{$name}");
        }
        if ($value === null) {
            if ($i + 1 >= count($args)) {
                throw new InvalidArgumentException("选项 --{$name} 缺少值");
            }
            $value = $args[++$i];
        }
        if (isset($values[$name])) {
            throw new InvalidArgumentException("选项 --{$name} 重复");
        }
        $values[$name] = $value;
    }
    foreach ($required as $name) {
        if (!isset($values[$name]) || $values[$name] === '') {
            throw new InvalidArgumentException("缺少选项 --{$name}");
        }
    }
    return $values;
}

function flow_state_file(): string
{
    $file = getenv('UPLOAD_STATE_FILE') ?: (sys_get_temp_dir() . '/rustfs-upload-state.json');
    if ($file === '' || str_ends_with($file, '/')) {
        throw new InvalidArgumentException('UPLOAD_STATE_FILE 不合法');
    }
    return $file;
}

function flow_load_state(string $file): array
{
    if (!is_file($file)) {
        return ['uploads' => []];
    }
    $raw = file_get_contents($file);
    if ($raw === false) {
        throw new RuntimeException("无法读取状态文件: {$file}");
    }
    try {
        $state = json_decode($raw, true, 512, JSON_THROW_ON_ERROR);
    } catch (JsonException $e) {
        throw new RuntimeException("状态文件不是合法 JSON: {$file}: " . $e->getMessage());
    }
    if (!is_array($state) || !isset($state['uploads']) || !is_array($state['uploads'])) {
        throw new RuntimeException("状态文件结构错误: {$file}");
    }
    return $state;
}

function flow_save_state(string $file, array $state): void
{
    $dir = dirname($file);
    if (!is_dir($dir) && !mkdir($dir, 0700, true) && !is_dir($dir)) {
        throw new RuntimeException("无法创建状态目录: {$dir}");
    }
    $json = json_encode($state, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
    if ($json === false) {
        throw new RuntimeException('无法编码状态 JSON');
    }
    $tmp = $file . '.' . getmypid() . '.tmp';
    $oldMask = umask(0077);
    try {
        if (file_put_contents($tmp, $json . "\n", LOCK_EX) === false) {
            throw new RuntimeException("无法写入临时状态文件: {$tmp}");
        }
        @chmod($tmp, 0600);
        if (!rename($tmp, $file)) {
            @unlink($tmp);
            throw new RuntimeException("无法替换状态文件: {$file}");
        }
    } finally {
        umask($oldMask);
    }
}

function flow_with_state(callable $callback): array
{
    $file = flow_state_file();
    $dir = dirname($file);
    if (!is_dir($dir) && !mkdir($dir, 0700, true) && !is_dir($dir)) {
        throw new RuntimeException("无法创建状态目录: {$dir}");
    }
    $lockFile = $file . '.lock';
    $lock = fopen($lockFile, 'c');
    if ($lock === false) {
        throw new RuntimeException("无法打开状态锁: {$lockFile}");
    }
    @chmod($lockFile, 0600);
    if (!flock($lock, LOCK_EX)) {
        fclose($lock);
        throw new RuntimeException("无法锁定状态文件: {$lockFile}");
    }
    try {
        $state = flow_load_state($file);
        $result = $callback($state);
        flow_save_state($file, $state);
        return $result;
    } finally {
        flock($lock, LOCK_UN);
        fclose($lock);
    }
}

function flow_public_record(array $record): array
{
    $out = $record;
    unset($out['form_token']);
    return $out;
}

function flow_find_owned(array $state, string $uploadId, string $formToken): void
{
    if (!isset($state['uploads'][$uploadId]) || !is_array($state['uploads'][$uploadId])) {
        throw new RuntimeException('upload 不存在');
    }
    $record = $state['uploads'][$uploadId];
    if (!isset($record['form_token']) || !is_string($record['form_token']) || !hash_equals($record['form_token'], $formToken)) {
        throw new RuntimeException('表单 token 不匹配');
    }
}

function flow_http_ok(int $status, array $ok): bool
{
    return in_array($status, $ok, true);
}

function flow_signed_or_throw(array $cfg, string $method, string $target, string $body = '', array $headers = [], array $ok = [200]): array
{
    $response = rustfs_s3_request($cfg, $method, $target, $body, $headers);
    if ($response['status'] === 0) {
        throw new RuntimeException("请求失败: {$method} {$target}: {$response['error']}");
    }
    if (!flow_http_ok($response['status'], $ok)) {
        $detail = substr($response['body'], 0, 300);
        throw new RuntimeException("请求返回 HTTP {$response['status']}: {$method} {$target} {$detail}");
    }
    return $response;
}

function flow_delete_staging(array $cfg, string $bucket, string $key): void
{
    $encodedKey = rustfs_s3_encode_path($key);
    flow_signed_or_throw($cfg, 'DELETE', "/{$bucket}/{$encodedKey}", '', [], [200, 204, 404]);
}

function flow_cmd_setup(array $args): array
{
    if ($args !== []) {
        throw new InvalidArgumentException('setup 不接受额外参数');
    }
    $cfg = rustfs_s3_config_from_env();
    $bucket = flow_bucket();

    $create = rustfs_s3_request($cfg, 'PUT', "/{$bucket}");
    if ($create['status'] === 0) {
        throw new RuntimeException("创建 bucket 请求失败: {$create['error']}");
    }
    if (!in_array($create['status'], [200, 201, 409], true)) {
        throw new RuntimeException("创建 bucket 失败: HTTP {$create['status']} " . substr($create['body'], 0, 300));
    }

    $lifecycleFile = getenv('UPLOAD_LIFECYCLE_FILE') ?: (__DIR__ . '/lifecycle.xml.example');
    if (!is_file($lifecycleFile)) {
        throw new RuntimeException("缺少生命周期配置: {$lifecycleFile}");
    }
    $lifecycle = file_get_contents($lifecycleFile);
    if ($lifecycle === false || trim($lifecycle) === '') {
        throw new RuntimeException("生命周期配置为空或无法读取: {$lifecycleFile}");
    }
    flow_signed_or_throw($cfg, 'PUT', "/{$bucket}?lifecycle=", $lifecycle, [], [200, 204]);
    $read = flow_signed_or_throw($cfg, 'GET', "/{$bucket}?lifecycle=", '', [], [200]);
    if (!str_contains($read['body'], '<Prefix>staging/</Prefix>')) {
        throw new RuntimeException('lifecycle 读回未找到 staging/ 前缀规则');
    }
    return ['code' => 0, 'output' => "UPLOAD_SETUP_OK bucket={$bucket}"];
}

function flow_cmd_init(array $args): array
{
    $opts = flow_parse_options(
        $args,
        ['user', 'form-token', 'filename', 'content-type'],
        ['max-bytes', 'ttl', 'presign-ttl']
    );
    $cfg = rustfs_s3_config_from_env();
    $bucket = flow_bucket();

    $user = $opts['user'];
    if (!preg_match('/^[A-Za-z0-9._-]{1,64}$/', $user) || $user === '.' || $user === '..') {
        throw new InvalidArgumentException('user 只允许 1..64 位字母、数字、点、下划线、短横线');
    }
    $formToken = $opts['form-token'];
    if (!preg_match('/^[A-Za-z0-9._~+\/=-]{1,256}$/', $formToken)) {
        throw new InvalidArgumentException('form-token 格式不合法');
    }
    $filename = $opts['filename'];
    if ($filename === '' || strlen($filename) > 255 || preg_match('/[\x00-\x1f\x7f]/', $filename)) {
        throw new InvalidArgumentException('filename 不合法');
    }
    $filename = basename(str_replace('\\', '/', $filename));
    $contentType = strtolower(trim($opts['content-type']));
    if (!preg_match('/^[a-z0-9][a-z0-9!#$&^_.+-]*\/[a-z0-9][a-z0-9!#$&^_.+-]*$/', $contentType)) {
        throw new InvalidArgumentException('content-type 必须是简单的 type/subtype，不能带参数');
    }
    $maxBytes = flow_int_option(
        $opts['max-bytes'] ?? (string) (getenv('UPLOAD_MAX_BYTES') ?: '1048576'),
        'max-bytes',
        1,
        PHP_INT_MAX
    );
    $ttl = flow_int_option($opts['ttl'] ?? (string) (getenv('UPLOAD_TTL') ?: '900'), 'ttl', 1, 31_536_000);
    $presignTtl = flow_int_option(
        $opts['presign-ttl'] ?? (string) (getenv('UPLOAD_PRESIGN_TTL') ?: '300'),
        'presign-ttl',
        1,
        604800
    );
    $ext = strtolower(pathinfo($filename, PATHINFO_EXTENSION));
    $ext = preg_replace('/[^a-z0-9]/', '', $ext) ?? '';
    $ext = $ext === '' ? '' : '.' . substr($ext, 0, 16);

    return flow_with_state(static function (array &$state) use ($cfg, $bucket, $user, $formToken, $filename, $contentType, $maxBytes, $ttl, $presignTtl, $ext): array {
        do {
            $uploadId = bin2hex(random_bytes(8));
        } while (isset($state['uploads'][$uploadId]));
        $token = bin2hex(random_bytes(8));
        $stagingKey = "staging/{$user}/{$uploadId}/{$token}{$ext}";
        $finalKey = "final/{$user}/{$uploadId}/{$token}{$ext}";
        $now = time();
        $presignedPut = rustfs_s3_presign_url(
            $cfg,
            'PUT',
            "/{$bucket}/{$stagingKey}",
            $presignTtl,
            ['content-type' => $contentType]
        );
        $record = [
            'upload_id' => $uploadId,
            'user_id' => $user,
            'form_token' => $formToken,
            'state' => 'initiated',
            'staging_key' => $stagingKey,
            'final_key' => $finalKey,
            'original_name' => $filename,
            'content_type' => $contentType,
            'max_bytes' => $maxBytes,
            'created_at' => $now,
            'expires_at' => $now + $ttl,
        ];
        $state['uploads'][$uploadId] = $record;
        $out = flow_public_record($record);
        $out['presigned_put'] = $presignedPut;
        return ['code' => 0, 'output' => $out];
    });
}

function flow_cmd_complete(array $args): array
{
    $opts = flow_parse_options($args, ['upload-id', 'form-token']);
    $cfg = rustfs_s3_config_from_env();
    $bucket = flow_bucket();
    $uploadId = $opts['upload-id'];
    $formToken = $opts['form-token'];

    return flow_with_state(static function (array &$state) use ($cfg, $bucket, $uploadId, $formToken): array {
        flow_find_owned($state, $uploadId, $formToken);
        $record = &$state['uploads'][$uploadId];
        if ($record['state'] === 'uploaded') {
            return ['code' => 0, 'output' => flow_public_record($record)];
        }
        if ($record['state'] !== 'initiated') {
            throw new RuntimeException("当前状态不能 complete: {$record['state']}");
        }
        if (time() > (int) $record['expires_at']) {
            throw new RuntimeException('upload 已过期，等待 cleanup 清理');
        }
        $keyPath = rustfs_s3_encode_path($record['staging_key']);
        $head = rustfs_s3_request($cfg, 'HEAD', "/{$bucket}/{$keyPath}");
        if ($head['status'] === 0) {
            throw new RuntimeException("HeadObject 请求失败: {$head['error']}");
        }
        if ($head['status'] === 404) {
            $record['state'] = 'rejected';
            $record['reason'] = 'object-missing';
            return ['code' => 1, 'output' => flow_public_record($record)];
        }
        if ($head['status'] !== 200) {
            throw new RuntimeException("HeadObject 返回 HTTP {$head['status']}");
        }
        $actualType = strtolower(trim($head['headers']['content-type'] ?? ''));
        $lengthRaw = $head['headers']['content-length'] ?? '';
        $size = preg_match('/^\d+$/', $lengthRaw) ? (int) $lengthRaw : -1;
        $reason = '';
        if ($actualType !== strtolower($record['content_type'])) {
            $reason = 'content-type-mismatch';
        } elseif ($size <= 0) {
            $reason = 'empty-or-bad-length';
        } elseif ($size > (int) $record['max_bytes']) {
            $reason = 'too-large';
        }
        $record['size'] = $size >= 0 ? $size : null;
        $record['etag'] = $head['headers']['etag'] ?? '';
        if ($reason !== '') {
            flow_delete_staging($cfg, $bucket, $record['staging_key']);
            $record['state'] = 'rejected';
            $record['reason'] = $reason;
            return ['code' => 1, 'output' => flow_public_record($record)];
        }
        $record['state'] = 'uploaded';
        unset($record['reason']);
        return ['code' => 0, 'output' => flow_public_record($record)];
    });
}

function flow_cmd_commit(array $args): array
{
    $opts = flow_parse_options($args, ['upload-id', 'form-token']);
    $cfg = rustfs_s3_config_from_env();
    $bucket = flow_bucket();
    $uploadId = $opts['upload-id'];
    $formToken = $opts['form-token'];

    return flow_with_state(static function (array &$state) use ($cfg, $bucket, $uploadId, $formToken): array {
        flow_find_owned($state, $uploadId, $formToken);
        $record = &$state['uploads'][$uploadId];
        if ($record['state'] === 'committed') {
            return ['code' => 0, 'output' => flow_public_record($record)];
        }
        if ($record['state'] !== 'uploaded') {
            throw new RuntimeException("当前状态不能 commit: {$record['state']}");
        }
        $stagingPath = rustfs_s3_encode_path($record['staging_key']);
        $finalPath = rustfs_s3_encode_path($record['final_key']);
        $copy = rustfs_s3_request(
            $cfg,
            'PUT',
            "/{$bucket}/{$finalPath}",
            '',
            ['x-amz-copy-source' => "/{$bucket}/{$stagingPath}"]
        );
        if ($copy['status'] === 0) {
            throw new RuntimeException("CopyObject 请求失败: {$copy['error']}");
        }
        if ($copy['status'] !== 200 || !str_contains($copy['body'], '<CopyObjectResult') || str_contains($copy['body'], '<Error')) {
            throw new RuntimeException("CopyObject 失败: HTTP {$copy['status']} " . substr($copy['body'], 0, 300));
        }
        $head = flow_signed_or_throw($cfg, 'HEAD', "/{$bucket}/{$finalPath}", '', [], [200]);
        $finalSize = preg_match('/^\d+$/', $head['headers']['content-length'] ?? '') ? (int) $head['headers']['content-length'] : -1;
        if ($finalSize !== (int) $record['size']) {
            throw new RuntimeException("final 对象大小不一致: expected {$record['size']} actual {$finalSize}");
        }
        flow_delete_staging($cfg, $bucket, $record['staging_key']);
        $record['state'] = 'committed';
        $record['committed_at'] = time();
        $record['final_etag'] = $head['headers']['etag'] ?? '';
        return ['code' => 0, 'output' => flow_public_record($record)];
    });
}

function flow_cmd_cancel(array $args): array
{
    $opts = flow_parse_options($args, ['upload-id', 'form-token']);
    $cfg = rustfs_s3_config_from_env();
    $bucket = flow_bucket();
    $uploadId = $opts['upload-id'];
    $formToken = $opts['form-token'];

    return flow_with_state(static function (array &$state) use ($cfg, $bucket, $uploadId, $formToken): array {
        flow_find_owned($state, $uploadId, $formToken);
        $record = &$state['uploads'][$uploadId];
        if ($record['state'] === 'committed') {
            throw new RuntimeException('已提交的 upload 不能 cancel');
        }
        if ($record['state'] === 'deleted') {
            return ['code' => 0, 'output' => flow_public_record($record)];
        }
        flow_delete_staging($cfg, $bucket, $record['staging_key']);
        $record['state'] = 'deleted';
        $record['reason'] = 'canceled';
        $record['deleted_at'] = time();
        return ['code' => 0, 'output' => flow_public_record($record)];
    });
}

function flow_cmd_cleanup(array $args): array
{
    if ($args !== []) {
        throw new InvalidArgumentException('cleanup 不接受额外参数');
    }
    $cfg = rustfs_s3_config_from_env();
    $bucket = flow_bucket();

    return flow_with_state(static function (array &$state) use ($cfg, $bucket): array {
        $now = time();
        $deleted = [];
        foreach ($state['uploads'] as $uploadId => &$record) {
            if (!is_array($record)) {
                continue;
            }
            $stateName = $record['state'] ?? '';
            if (!in_array($stateName, ['initiated', 'uploaded', 'rejected'], true)) {
                continue;
            }
            if ((int) ($record['expires_at'] ?? PHP_INT_MAX) > $now) {
                continue;
            }
            $key = $record['staging_key'] ?? '';
            if (!is_string($key) || !str_starts_with($key, 'staging/')) {
                throw new RuntimeException("upload {$uploadId} 的 staging_key 不合法");
            }
            flow_delete_staging($cfg, $bucket, $key);
            $record['state'] = 'deleted';
            $record['reason'] = 'expired';
            $record['deleted_at'] = $now;
            $deleted[] = $uploadId;
        }
        unset($record);
        return ['code' => 0, 'output' => ['deleted' => count($deleted), 'upload_ids' => $deleted, 'at' => $now]];
    });
}

$command = $argv[1] ?? '';
$args = array_slice($argv, 2);
try {
    $result = match ($command) {
        'setup' => flow_cmd_setup($args),
        'init' => flow_cmd_init($args),
        'complete' => flow_cmd_complete($args),
        'commit' => flow_cmd_commit($args),
        'cancel' => flow_cmd_cancel($args),
        'cleanup' => flow_cmd_cleanup($args),
        default => flow_die(FLOW_USAGE, 2),
    };
    if (is_array($result['output'])) {
        echo json_encode($result['output'], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE) . "\n";
    } else {
        echo $result['output'] . "\n";
    }
    exit($result['code']);
} catch (Throwable $e) {
    flow_die('error: ' . $e->getMessage());
}
