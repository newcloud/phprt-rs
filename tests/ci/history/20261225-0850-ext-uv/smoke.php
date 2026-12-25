<?php
if (!extension_loaded('uv')) {
    fwrite(STDERR, "uv not loaded\n");
    exit(10);
}
if (!extension_loaded('sockets')) {
    fwrite(STDERR, "sockets not loaded\n");
    exit(11);
}
if (phpversion('uv') !== '0.3.1') {
    fwrite(STDERR, 'uv version=' . var_export(phpversion('uv'), true) . "\n");
    exit(12);
}

$warnings = [];
set_error_handler(function (int $no, string $msg) use (&$warnings): bool {
    $warnings[] = [$no, $msg];
    return true;
});

// uv_async 回调与 close。
$loop = uv_loop_new();
$out = '';
$async = uv_async_init($loop, function ($handle) use (&$out): void {
    $out .= 'async';
    uv_close($handle);
});
uv_async_send($async);
uv_run($loop);
if ($out !== 'async') {
    fwrite(STDERR, "async output=" . var_export($out, true) . "\n");
    exit(13);
}

// uv_timer 两次触发后停止。
$loop = uv_loop_new();
$timer = uv_timer_init($loop);
$ticks = 0;
uv_timer_start($timer, 1, 1, function ($handle) use (&$ticks): void {
    $ticks++;
    if ($ticks >= 2) {
        uv_timer_stop($handle);
        uv_close($handle);
    }
});
uv_run($loop);
if ($ticks !== 2) {
    fwrite(STDERR, "timer ticks=$ticks\n");
    exit(14);
}

// sockets 扩展的 Socket 对象直接交给 uv_tcp_open。
$pair = [];
if (!socket_create_pair(AF_UNIX, SOCK_STREAM, 0, $pair)) {
    fwrite(STDERR, "socket_create_pair failed\n");
    exit(15);
}
$loop = uv_loop_new();
$tcp = uv_tcp_init($loop);
$rc = uv_tcp_open($tcp, $pair[0]);
if ($rc !== 0) {
    fwrite(STDERR, 'uv_tcp_open rc=' . var_export($rc, true) . "\n");
    exit(16);
}
$got = '';
uv_read_start($tcp, function ($client, $buffer) use (&$got): void {
    $got .= $buffer;
    uv_close($client);
});
$wrote = socket_write($pair[1], 'socket-ok');
if ($wrote !== 9) {
    fwrite(STDERR, 'socket_write=' . var_export($wrote, true) . "\n");
    exit(17);
}
uv_run($loop);
socket_close($pair[0]);
socket_close($pair[1]);
if ($got !== 'socket-ok') {
    fwrite(STDERR, "socket read=" . var_export($got, true) . "\n");
    exit(18);
}

// stream 资源交给 uv_poll_init / uv_poll_start。
$streams = stream_socket_pair(STREAM_PF_UNIX, STREAM_SOCK_STREAM, STREAM_IPPROTO_IP);
if ($streams === false) {
    fwrite(STDERR, "stream_socket_pair failed\n");
    exit(19);
}
$loop = uv_loop_new();
$poll = uv_poll_init($loop, $streams[0]);
$polled = '';
uv_poll_start($poll, UV::READABLE, function ($handle, $status, $events, $fd) use (&$polled, $streams): void {
    $polled .= fread($streams[0], 32);
    uv_poll_stop($handle);
    uv_close($handle);
});
fwrite($streams[1], 'poll-ok');
uv_run($loop);
fclose($streams[0]);
fclose($streams[1]);
if ($polled !== 'poll-ok') {
    fwrite(STDERR, "poll read=" . var_export($polled, true) . "\n");
    exit(20);
}

restore_error_handler();
if ($warnings !== []) {
    fwrite(STDERR, 'warnings=' . var_export($warnings, true) . "\n");
    exit(21);
}

echo "uv smoke ok\n";
