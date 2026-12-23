<?php
// PHP 功能烟测：raphf 始终检查；http 在传入 SMOKE_HTTP=1 时检查（包括本地 HTTP 请求）。
function smoke_fail(string $message): void {
    fwrite(STDERR, "FAIL: $message\n");
    exit(1);
}
function smoke_check(bool $ok, string $message): void {
    if (!$ok) {
        smoke_fail($message);
    }
}

smoke_check(extension_loaded('raphf'), 'raphf extension not loaded');
smoke_check(function_exists('raphf\\stat_persistent_handles'), 'raphf\\stat_persistent_handles missing');
smoke_check(function_exists('raphf\\clean_persistent_handles'), 'raphf\\clean_persistent_handles missing');
$stats = raphf\stat_persistent_handles();
smoke_check($stats instanceof stdClass || $stats === false, 'raphf stats unexpected return');
raphf\clean_persistent_handles();

$with_http = getenv('SMOKE_HTTP') === '1';
if ($with_http) {
    smoke_check(extension_loaded('http'), 'http extension not loaded');
    smoke_check(class_exists('http\\Url'), 'http\\Url missing');
    smoke_check(class_exists('http\\Message'), 'http\\Message missing');
    smoke_check(class_exists('http\\Client'), 'http\\Client missing');
    smoke_check(class_exists('http\\Client\\Request'), 'http\\Client\\Request missing');
    smoke_check(class_exists('http\\Encoding\\Stream\\Deflate'), 'http deflate stream missing');
    smoke_check(class_exists('http\\Encoding\\Stream\\Inflate'), 'http inflate stream missing');

    $url = new http\Url('http://example.com:8080/a/b?x=1&y=two#frag');
    smoke_check((string) $url === 'http://example.com:8080/a/b?x=1&y=two#frag', 'http\\Url roundtrip failed');
    smoke_check($url->mod(['path' => '/c'])->toString() === 'http://example.com:8080/c?x=1&y=two#frag', 'http\\Url mod failed');

    $query = new http\QueryString(['a' => '1', 'b' => 'two']);
    smoke_check($query->toString() === 'a=1&b=two', 'http\\QueryString failed');

    $message = new http\Message();
    $message->addHeader('X-Smoke', 'yes');
    smoke_check($message->getHeader('X-Smoke') === 'yes', 'http\\Message header failed');

    $encoded = http\Encoding\Stream\Deflate::encode(str_repeat('smoke-', 32));
    smoke_check($encoded !== '' && strlen($encoded) < 192, 'http deflate encode failed');
    smoke_check(http\Encoding\Stream\Inflate::decode($encoded) === str_repeat('smoke-', 32), 'http deflate decode failed');

    $client = new http\Client('curl');
    smoke_check($client instanceof http\Client, 'http\\Client curl driver failed');
    $base = getenv('SMOKE_URL');
    smoke_check(is_string($base) && $base !== '', 'SMOKE_URL not set');
    $request = new http\Client\Request('GET', new http\Url($base . '/hello'));
    $client->enqueue($request)->send();
    $response = $client->getResponse();
    smoke_check($response instanceof http\Client\Response, 'http response missing');
    smoke_check($response->getResponseCode() === 200, 'http response code not 200');
    smoke_check((string) $response->getBody() === 'hello-from-local-server', 'http response body mismatch');
}

echo "smoke OK\n";
