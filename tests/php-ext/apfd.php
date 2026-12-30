<?php
// apfd 烟测：模块加载、phpinfo 输出、PUT/PATCH 表单与 multipart 解析、POST 保持原行为。
// 行为只能在 SAPI 请求中验证，因此用当前 PHP 二进制启动内置服务器（php -S）。

declare(strict_types=1);

if (PHP_SAPI === 'cli-server') {
    $files = [];
    foreach ($_FILES as $name => $file) {
        $files[$name] = [
            'name' => $file['name'] ?? null,
            'type' => $file['type'] ?? null,
            'error' => $file['error'] ?? null,
            'size' => $file['size'] ?? null,
            'content' => (($file['error'] ?? -1) === 0 && is_string($file['tmp_name'] ?? null))
                ? file_get_contents($file['tmp_name']) : null,
        ];
    }
    header('Content-Type: application/json');
    echo json_encode([
        'method' => $_SERVER['REQUEST_METHOD'] ?? null,
        'post' => $_POST,
        'files' => $files,
        'json_post_error' => defined('JSON_POST_ERROR') ? JSON_POST_ERROR : null,
    ], JSON_UNESCAPED_SLASHES);
    return true;
}

$apfd_servers = [];

register_shutdown_function(function () use (&$apfd_servers) {
    foreach ($apfd_servers as $server) {
        if (is_resource($server['proc'])) {
            @proc_terminate($server['proc']);
            @proc_close($server['proc']);
        }
        @unlink($server['log']);
    }
});

function apfd_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

function apfd_start_server(): array
{
    global $apfd_servers;

    $probe = @stream_socket_server('tcp://127.0.0.1:0', $errno, $errstr);
    apfd_check(is_resource($probe), "reserve port: {$errstr}");
    $name = stream_socket_get_name($probe, false);
    fclose($probe);
    $port = (int) substr($name, strrpos($name, ':') + 1);
    apfd_check($port > 0, 'reserve port number');

    $log = tempnam(sys_get_temp_dir(), 'phprt-apfd-srv-');
    apfd_check($log !== false, 'create server log');
    $cmd = [
        PHP_BINARY,
        '-d', 'extension_dir=' . ini_get('extension_dir'),
        '-d', 'display_errors=0',
        '-S', "127.0.0.1:{$port}",
        __FILE__,
    ];
    $desc = [
        0 => ['file', '/dev/null', 'r'],
        1 => ['file', $log, 'a'],
        2 => ['file', $log, 'a'],
    ];
    $proc = proc_open($cmd, $desc, $pipes);
    apfd_check(is_resource($proc), 'start built-in server');
    $server = ['proc' => $proc, 'port' => $port, 'log' => $log];
    $apfd_servers[] = $server;

    $deadline = microtime(true) + 5.0;
    do {
        $status = proc_get_status($proc);
        if (!$status['running']) {
            apfd_check(false, 'server exited early: ' . @file_get_contents($log));
        }
        $fp = @fsockopen('127.0.0.1', $port, $e1, $e2, 0.2);
        if (is_resource($fp)) {
            fclose($fp);
            return $server;
        }
        usleep(50000);
    } while (microtime(true) < $deadline);
    apfd_check(false, 'server did not become ready');
    return $server;
}

function apfd_stop_server(array $server): void
{
    global $apfd_servers;
    if (is_resource($server['proc'])) {
        proc_terminate($server['proc']);
        proc_close($server['proc']);
    }
    @unlink($server['log']);
    foreach ($apfd_servers as $i => $item) {
        if ($item['port'] === $server['port']) {
            unset($apfd_servers[$i]);
        }
    }
}

function apfd_request(int $port, string $method, array $headers, string $body = ''): array
{
    $fp = stream_socket_client("tcp://127.0.0.1:{$port}", $errno, $errstr, 5);
    apfd_check(is_resource($fp), "connect server: {$errstr}");
    $req = "{$method} / HTTP/1.1\r\nHost: 127.0.0.1:{$port}\r\nConnection: close\r\n";
    foreach ($headers as $key => $value) {
        $req .= "{$key}: {$value}\r\n";
    }
    if ($body !== '' || in_array($method, ['POST', 'PUT', 'PATCH'], true)) {
        $req .= 'Content-Length: ' . strlen($body) . "\r\n";
    }
    $req .= "\r\n" . $body;
    fwrite($fp, $req);
    $raw = stream_get_contents($fp);
    fclose($fp);
    apfd_check(is_string($raw) && $raw !== '', 'empty HTTP response');

    $parts = explode("\r\n\r\n", $raw, 2);
    $lines = explode("\r\n", $parts[0]);
    apfd_check(preg_match('#^HTTP/\d\.\d\s+(\d{3})#', $lines[0], $m) === 1, 'HTTP status line');
    $status = (int) $m[1];
    $resp_headers = [];
    foreach (array_slice($lines, 1) as $line) {
        $pos = strpos($line, ':');
        if ($pos !== false) {
            $resp_headers[strtolower(substr($line, 0, $pos))] = trim(substr($line, $pos + 1));
        }
    }
    return ['status' => $status, 'headers' => $resp_headers, 'body' => $parts[1] ?? ''];
}

function apfd_json(array $response, string $label): array
{
    apfd_check($response['status'] === 200, "{$label}: HTTP 200, got {$response['status']}");
    $data = json_decode($response['body'], true);
    apfd_check(is_array($data), "{$label}: JSON body: {$response['body']}");
    return $data;
}

apfd_check(extension_loaded('apfd'), 'apfd extension not loaded');
apfd_check(phpversion('apfd') === '1.0.3', 'apfd version is 1.0.3');
$info = '';
ob_start();
(new ReflectionExtension('apfd'))->info();
$info = ob_get_clean();
apfd_check(strpos($info, 'APFD Support') !== false && strpos($info, 'enabled') !== false, 'phpinfo APFD Support');
apfd_check(strpos($info, 'application/x-www-form-urlencoded') !== false, 'phpinfo content types');

$server = apfd_start_server();
$port = $server['port'];

// PUT + application/x-www-form-urlencoded，带字符集参数（验证分号截断）。
$data = apfd_json(apfd_request(
    $port,
    'PUT',
    ['Content-Type' => 'application/x-www-form-urlencoded; charset=UTF-8'],
    'foo=bar&arr[]=one&arr[]=two&num=42'
), 'PUT urlencoded');
apfd_check($data['method'] === 'PUT', 'PUT method');
apfd_check($data['post'] === ['foo' => 'bar', 'arr' => ['one', 'two'], 'num' => '42'], 'PUT urlencoded $_POST');
apfd_check($data['files'] === [], 'PUT urlencoded no files');

// PUT + multipart/form-data：字段 + 文件上传。
$boundary = '----phprtApfdBoundary7MA4YWxk';
$upload = "hello apfd upload\n";
$body = "--{$boundary}\r\n"
    . "Content-Disposition: form-data; name=\"title\"\r\n\r\n"
    . "apfd multipart\r\n"
    . "--{$boundary}\r\n"
    . "Content-Disposition: form-data; name=\"upload\"; filename=\"sample.txt\"\r\n"
    . "Content-Type: text/plain\r\n\r\n"
    . $upload . "\r\n"
    . "--{$boundary}--\r\n";
$data = apfd_json(apfd_request(
    $port,
    'PUT',
    ['Content-Type' => "multipart/form-data; boundary={$boundary}"],
    $body
), 'PUT multipart');
apfd_check($data['method'] === 'PUT', 'multipart method');
apfd_check($data['post'] === ['title' => 'apfd multipart'], 'multipart $_POST');
apfd_check(isset($data['files']['upload']), 'multipart uploaded file entry');
$file = $data['files']['upload'];
apfd_check($file['name'] === 'sample.txt' && $file['type'] === 'text/plain', 'uploaded file metadata');
apfd_check($file['error'] === 0 && $file['size'] === strlen($upload), 'uploaded file size/error');
apfd_check($file['content'] === $upload, 'uploaded file content');

// PATCH 也按非 POST 处理。
$data = apfd_json(apfd_request(
    $port,
    'PATCH',
    ['Content-Type' => 'application/x-www-form-urlencoded'],
    'patched=yes'
), 'PATCH urlencoded');
apfd_check($data['post'] === ['patched' => 'yes'], 'PATCH urlencoded $_POST');

// 普通 POST 仍由 PHP 原生流程解析，不受 apfd 干扰。
$data = apfd_json(apfd_request(
    $port,
    'POST',
    ['Content-Type' => 'application/x-www-form-urlencoded'],
    'x=1&y=2'
), 'POST urlencoded');
apfd_check($data['post'] === ['x' => '1', 'y' => '2'], 'POST urlencoded $_POST');

// 非 POST 但空请求体：$_POST 为空数组。
$data = apfd_json(apfd_request(
    $port,
    'PUT',
    ['Content-Type' => 'application/x-www-form-urlencoded'],
    ''
), 'PUT empty body');
apfd_check($data['post'] === [], 'PUT empty body $_POST');

// 联合测试：同时加载 json_post 时，PUT application/json 由 apfd 触发 json_post 解析。
if (extension_loaded('json_post')) {
    $payload = '{"alpha":1,"nested":{"beta":[true,null,"x"]}}';
    $data = apfd_json(apfd_request(
        $port,
        'PUT',
        ['Content-Type' => 'application/json'],
        $payload
    ), 'joint PUT application/json');
    apfd_check($data['method'] === 'PUT', 'joint PUT method');
    apfd_check($data['post'] === json_decode($payload, true), 'joint PUT JSON $_POST');
    apfd_check(($data['json_post_error'] ?? null) === 0, 'joint PUT JSON_POST_ERROR = 0');
    $data = apfd_json(apfd_request(
        $port,
        'PATCH',
        ['Content-Type' => 'text/json'],
        '{"patched_json":true}'
    ), 'joint PATCH text/json');
    apfd_check($data['post'] === ['patched_json' => true], 'joint PATCH JSON $_POST');
}

apfd_stop_server($server);
echo "apfd smoke ok\n";
