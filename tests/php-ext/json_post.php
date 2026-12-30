<?php
// json_post 烟测：模块加载、phpinfo/INI 输出、JSON POST（application/json / text/json）、
// flags / 空对象 / 畸形 JSON 错误配置，以及加载 apfd 时 PUT/PATCH JSON 联合解析。
// 行为只能在 SAPI 请求中验证，因此用当前 PHP 二进制启动内置服务器（php -S）。

declare(strict_types=1);

if (PHP_SAPI === 'cli-server') {
    $post = $_POST;
    header('Content-Type: application/json');
    echo json_encode([
        'method' => $_SERVER['REQUEST_METHOD'] ?? null,
        'post' => $post,
        'post_type' => gettype($_POST),
        'json_post_error' => defined('JSON_POST_ERROR') ? JSON_POST_ERROR : null,
        'json_last_error' => json_last_error(),
    ], JSON_UNESCAPED_SLASHES);
    return true;
}

$jp_servers = [];

register_shutdown_function(function () use (&$jp_servers) {
    foreach ($jp_servers as $server) {
        if (is_resource($server['proc'])) {
            @proc_terminate($server['proc']);
            @proc_close($server['proc']);
        }
        @unlink($server['log']);
    }
});

function jp_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

function jp_start_server(array $ini = []): array
{
    global $jp_servers;

    $probe = @stream_socket_server('tcp://127.0.0.1:0', $errno, $errstr);
    jp_check(is_resource($probe), "reserve port: {$errstr}");
    $name = stream_socket_get_name($probe, false);
    fclose($probe);
    $port = (int) substr($name, strrpos($name, ':') + 1);
    jp_check($port > 0, 'reserve port number');

    $log = tempnam(sys_get_temp_dir(), 'phprt-json-post-srv-');
    jp_check($log !== false, 'create server log');
    $cmd = [
        PHP_BINARY,
        '-d', 'extension_dir=' . ini_get('extension_dir'),
        '-d', 'display_errors=0',
        '-d', 'log_errors=1',
    ];
    foreach ($ini as $setting) {
        $cmd[] = '-d';
        $cmd[] = $setting;
    }
    $cmd[] = '-S';
    $cmd[] = "127.0.0.1:{$port}";
    $cmd[] = __FILE__;
    $desc = [
        0 => ['file', '/dev/null', 'r'],
        1 => ['file', $log, 'a'],
        2 => ['file', $log, 'a'],
    ];
    $proc = proc_open($cmd, $desc, $pipes);
    jp_check(is_resource($proc), 'start built-in server');
    $server = ['proc' => $proc, 'port' => $port, 'log' => $log];
    $jp_servers[] = $server;

    $deadline = microtime(true) + 5.0;
    do {
        $status = proc_get_status($proc);
        if (!$status['running']) {
            jp_check(false, 'server exited early: ' . @file_get_contents($log));
        }
        $fp = @fsockopen('127.0.0.1', $port, $e1, $e2, 0.2);
        if (is_resource($fp)) {
            fclose($fp);
            return $server;
        }
        usleep(50000);
    } while (microtime(true) < $deadline);
    jp_check(false, 'server did not become ready');
    return $server;
}

function jp_stop_server(array $server): void
{
    global $jp_servers;
    if (is_resource($server['proc'])) {
        proc_terminate($server['proc']);
        proc_close($server['proc']);
    }
    @unlink($server['log']);
    foreach ($jp_servers as $i => $item) {
        if ($item['port'] === $server['port']) {
            unset($jp_servers[$i]);
        }
    }
}

function jp_request(int $port, string $method, array $headers, string $body = ''): array
{
    $fp = stream_socket_client("tcp://127.0.0.1:{$port}", $errno, $errstr, 5);
    jp_check(is_resource($fp), "connect server: {$errstr}");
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
    jp_check(is_string($raw) && $raw !== '', 'empty HTTP response');

    $parts = explode("\r\n\r\n", $raw, 2);
    $lines = explode("\r\n", $parts[0]);
    jp_check(preg_match('#^HTTP/\d\.\d\s+(\d{3})#', $lines[0], $m) === 1, 'HTTP status line');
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

function jp_json(array $response, string $label, int $expect_status = 200): array
{
    jp_check($response['status'] === $expect_status, "{$label}: HTTP {$expect_status}, got {$response['status']}");
    $data = json_decode($response['body'], true);
    jp_check(is_array($data), "{$label}: JSON body: {$response['body']}");
    return $data;
}

function jp_post_json(int $port, string $content_type, string $body, string $label): array
{
    return jp_json(jp_request($port, 'POST', ['Content-Type' => $content_type], $body), $label);
}

jp_check(extension_loaded('json_post'), 'json_post extension not loaded');
jp_check(phpversion('json_post') === '1.1.0', 'json_post version is 1.1.0');
$info = '';
ob_start();
(new ReflectionExtension('json_post'))->info();
$info = ob_get_clean();
jp_check(strpos($info, 'json_post support') !== false, 'phpinfo json_post support');
foreach ([
    'json_post.flags',
    'json_post.onerror.response',
    'json_post.onerror.exit',
    'json_post.onerror.warning',
] as $ini_name) {
    jp_check(strpos($info, $ini_name) !== false, "phpinfo INI {$ini_name}");
}

$server = jp_start_server();
$port = $server['port'];

// application/json 与 text/json 都注册为表单处理器。
$data = jp_post_json(
    $port,
    'application/json',
    '{"greeting":"Hello World","n":2,"nested":{"ok":true},"list":[1,2]}',
    'POST application/json'
);
jp_check($data['method'] === 'POST', 'application/json method');
jp_check($data['post'] === [
    'greeting' => 'Hello World',
    'n' => 2,
    'nested' => ['ok' => true],
    'list' => [1, 2],
], 'application/json parsed into $_POST');
jp_check($data['post_type'] === 'array', 'default flags decode to array');
jp_check($data['json_post_error'] === 0, 'application/json JSON_POST_ERROR = 0');

$data = jp_post_json($port, 'text/json', '{"a":"b"}', 'POST text/json');
jp_check($data['post'] === ['a' => 'b'], 'text/json parsed into $_POST');

$data = jp_post_json($port, 'application/json; charset=UTF-8', '{"charset":true}', 'POST json charset');
jp_check($data['post'] === ['charset' => true], 'application/json with charset parsed');

// 空对象 / 根因数组 / 标量：按上游实现只有非空数组或对象才替换 $_POST。
$data = jp_post_json($port, 'application/json', '{}', 'POST empty object');
jp_check($data['post'] === [] && $data['post_type'] === 'array' && $data['json_post_error'] === 0, 'empty object keeps empty $_POST');

$data = jp_post_json($port, 'application/json', '[1,2,3]', 'POST root array');
jp_check($data['post'] === [1, 2, 3], 'root array parsed into $_POST');

$data = jp_post_json($port, 'application/json', '"scalar"', 'POST scalar');
jp_check($data['post'] === [] && $data['post_type'] === 'array' && $data['json_post_error'] === 0, 'scalar ignored');

// 畸形 JSON：默认不终止脚本，JSON_POST_ERROR 为 JSON_ERROR_SYNTAX，无 warning。
$data = jp_post_json($port, 'application/json', '{', 'POST malformed default');
jp_check($data['post'] === [], 'malformed JSON leaves empty $_POST');
jp_check($data['json_post_error'] === JSON_ERROR_SYNTAX, 'malformed JSON JSON_POST_ERROR');
$log = (string) @file_get_contents($server['log']);
jp_check(strpos($log, 'json_post: json_decode failed') === false, 'default malformed JSON does not warn');

jp_stop_server($server);

// flags=0：JSON 对象解析为 stdClass，空对象不替换 $_POST。
$server = jp_start_server(['json_post.flags=0']);
$port = $server['port'];
$data = jp_post_json($port, 'application/json', '{"a":1}', 'POST flags=0 object');
jp_check($data['post_type'] === 'object' && $data['post'] === ['a' => 1], 'flags=0 decodes object');
$data = jp_post_json($port, 'application/json', '{}', 'POST flags=0 empty object');
jp_check($data['post_type'] === 'array' && $data['post'] === [], 'flags=0 empty object keeps $_POST');
jp_stop_server($server);

// onerror.response + onerror.warning：畸形 JSON 返回指定 HTTP 状态并记录 warning。
$server = jp_start_server([
    'json_post.onerror.response=400',
    'json_post.onerror.warning=1',
]);
$port = $server['port'];
$data = jp_json(
    jp_request($port, 'POST', ['Content-Type' => 'application/json'], '{'),
    'POST malformed response+warning',
    400
);
jp_check($data['post'] === [] && $data['json_post_error'] === JSON_ERROR_SYNTAX, 'error response request parsed');
$log = (string) @file_get_contents($server['log']);
jp_check(
    strpos($log, 'json_post: json_decode failed with error code: ' . JSON_ERROR_SYNTAX) !== false,
    'onerror.warning logged warning'
);
$data = jp_post_json($port, 'application/json', '{"after_error":true}', 'POST valid after malformed');
jp_check($data['post'] === ['after_error' => true], 'valid request after error on same server');
jp_stop_server($server);

// onerror.exit：畸形 JSON 在 RINIT 终止请求，路由器脚本不执行，无输出。
$server = jp_start_server(['json_post.onerror.exit=1']);
$port = $server['port'];
$response = jp_request($port, 'POST', ['Content-Type' => 'application/json'], '{');
jp_check($response['status'] === 200 && $response['body'] === '', 'onerror.exit skips script with empty body');
jp_stop_server($server);

// 联合测试：同时加载 apfd 时，PUT / PATCH 的 JSON 请求由 apfd 调到 json_post 处理器。
if (extension_loaded('apfd')) {
    $server = jp_start_server();
    $port = $server['port'];
    $payload = '{"put":{"a":1},"list":[1,2,3]}';
    $data = jp_json(
        jp_request($port, 'PUT', ['Content-Type' => 'application/json'], $payload),
        'joint PUT application/json'
    );
    jp_check($data['method'] === 'PUT', 'joint PUT method');
    jp_check($data['post'] === json_decode($payload, true), 'joint PUT JSON $_POST');
    jp_check($data['json_post_error'] === 0, 'joint PUT JSON_POST_ERROR = 0');

    $data = jp_json(
        jp_request($port, 'PATCH', ['Content-Type' => 'text/json'], '{"patched":true}'),
        'joint PATCH text/json'
    );
    jp_check($data['post'] === ['patched' => true], 'joint PATCH JSON $_POST');
    jp_stop_server($server);
}

echo "json_post smoke ok\n";
