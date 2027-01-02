<?php
declare(strict_types=1);

/*
 * 纯 PHP ClamAV clamd socket API 客户端（stream socket，不依赖扩展/Composer）。
 *
 * 支持 Unix LocalSocket 和回环 TCP，协议为 clamd 的 `z` 前缀命令：
 *   zPING / zVERSION / zINSTREAM
 * INSTREAM 按 4 字节大端长度分块发送数据，以 0 长度块结束；适合把文件、stdin
 * 或 RustFS/S3 对象流直接送给 clamd，不需要落地临时文件。
 *
 * CLI：
 *   php clamd-scan.php [--socket PATH | --host HOST --port PORT] [--timeout SEC]
 *                       FILE|-
 *   php clamd-scan.php [连接选项] --ping
 *   php clamd-scan.php [连接选项] --version
 *
 * 环境变量：
 *   CLAMD_SOCKET   Unix socket 路径（优先于 TCP）
 *   CLAMD_HOST     TCP 地址，默认 127.0.0.1
 *   CLAMD_PORT     TCP 端口，默认 3310
 *   CLAMD_TIMEOUT  超时秒数，默认 30
 *
 * 退出码：0=干净、1=发现恶意、2=连接/协议/扫描错误。
 * 标准输出：CLEAN / FOUND <signature> / PONG / ClamAV 版本字符串。
 */

const CLAMD_MAX_CHUNK = 1048576;

function clamd_connect(
    ?string $socket = null,
    string $host = '127.0.0.1',
    int $port = 3310,
    float $timeout = 30.0
): mixed {
    if ($timeout <= 0) {
        throw new InvalidArgumentException('timeout 必须大于 0');
    }
    if ($socket !== null && $socket !== '') {
        $address = str_starts_with($socket, 'unix://') ? $socket : 'unix://' . $socket;
        $label = "unix socket {$socket}";
    } else {
        if ($host === '' || $port < 1 || $port > 65535) {
            throw new InvalidArgumentException('host/port 不合法');
        }
        $hostPart = str_contains($host, ':') && $host[0] !== '[' ? "[{$host}]" : $host;
        $address = "tcp://{$hostPart}:{$port}";
        $label = "{$host}:{$port}";
    }
    $errno = 0;
    $errstr = '';
    $fp = @stream_socket_client($address, $errno, $errstr, $timeout);
    if ($fp === false) {
        throw new RuntimeException("无法连接 clamd ({$label}): [{$errno}] {$errstr}");
    }
    $seconds = max(1, (int) ceil($timeout));
    stream_set_timeout($fp, $seconds);
    stream_set_blocking($fp, true);
    return $fp;
}

function clamd_write_all(mixed $fp, string $data): void
{
    $length = strlen($data);
    $offset = 0;
    while ($offset < $length) {
        $written = @fwrite($fp, substr($data, $offset));
        if ($written === false || $written === 0) {
            $meta = stream_get_meta_data($fp);
            if (!empty($meta['timed_out'])) {
                throw new RuntimeException('写入 clamd 超时');
            }
            throw new RuntimeException('写入 clamd 失败（连接可能被 daemon 关闭）');
        }
        $offset += $written;
    }
}

function clamd_read_response(mixed $fp): string
{
    $buffer = '';
    while (true) {
        $chunk = @fread($fp, 4096);
        if ($chunk === false) {
            throw new RuntimeException('读取 clamd 响应失败');
        }
        if ($chunk !== '') {
            $buffer .= $chunk;
            $pos = strpos($buffer, "\0");
            if ($pos !== false) {
                return substr($buffer, 0, $pos);
            }
            if (strlen($buffer) > 1048576) {
                throw new RuntimeException('clamd 响应过长');
            }
            continue;
        }
        $meta = stream_get_meta_data($fp);
        if (!empty($meta['timed_out'])) {
            throw new RuntimeException('读取 clamd 响应超时');
        }
        if (feof($fp)) {
            $pos = strpos($buffer, "\0");
            if ($pos !== false) {
                return substr($buffer, 0, $pos);
            }
            throw new RuntimeException('clamd 提前关闭连接，未返回完整响应');
        }
    }
}

function clamd_command(mixed $fp, string $command): string
{
    clamd_write_all($fp, "z{$command}\0");
    return clamd_read_response($fp);
}

function clamd_parse_scan_response(string $raw): array
{
    if ($raw === 'stream: OK' || str_ends_with($raw, ': OK')) {
        return ['status' => 'clean', 'signature' => '', 'raw' => $raw];
    }
    if (preg_match('/^(?:stream: )?(.+?) FOUND$/', $raw, $m)) {
        return ['status' => 'found', 'signature' => $m[1], 'raw' => $raw];
    }
    return ['status' => 'error', 'signature' => '', 'raw' => $raw];
}

/**
 * 从回调读取数据块并发送 clamd INSTREAM。
 * $reader 接收块大小上限，返回非空 string；返回 ''/null/false 表示输入结束。
 */
function clamd_scan_reader(mixed $fp, callable $reader, int $chunkSize = 65536): array
{
    if ($chunkSize < 1 || $chunkSize > CLAMD_MAX_CHUNK) {
        throw new InvalidArgumentException('chunkSize 必须在 1..1048576');
    }
    clamd_write_all($fp, "zINSTREAM\0");
    while (true) {
        $chunk = $reader($chunkSize);
        if ($chunk === false || $chunk === null || $chunk === '') {
            break;
        }
        if (!is_string($chunk)) {
            throw new RuntimeException('扫描输入回调必须返回字符串或空值');
        }
        if (strlen($chunk) > CLAMD_MAX_CHUNK) {
            throw new RuntimeException('扫描输入块过大');
        }
        clamd_write_all($fp, pack('N', strlen($chunk)) . $chunk);
    }
    clamd_write_all($fp, pack('N', 0));
    return clamd_parse_scan_response(clamd_read_response($fp));
}

function clamd_scan_stream(mixed $fp, mixed $stream, int $chunkSize = 65536): array
{
    return clamd_scan_reader(
        $fp,
        static function (int $max) use ($stream): string {
            $chunk = @fread($stream, $max);
            if ($chunk === false) {
                throw new RuntimeException('读取扫描输入失败');
            }
            return $chunk;
        },
        $chunkSize
    );
}

function clamd_scan_path(mixed $fp, string $path, int $chunkSize = 65536): array
{
    $stream = @fopen($path, 'rb');
    if ($stream === false) {
        throw new RuntimeException("无法打开扫描文件: {$path}");
    }
    try {
        return clamd_scan_stream($fp, $stream, $chunkSize);
    } finally {
        fclose($stream);
    }
}

function clamd_cli_usage(): string
{
    return <<<TXT
用法:
  php clamd-scan.php [--socket PATH | --host HOST --port PORT] [--timeout SEC] FILE|-
  php clamd-scan.php [连接选项] --ping
  php clamd-scan.php [连接选项] --version

TXT;
}

if (PHP_SAPI === 'cli' && realpath($_SERVER['SCRIPT_FILENAME'] ?? '') === __FILE__) {
    $args = array_slice($argv, 1);
    $socket = null;
    $host = null;
    $port = null;
    $timeout = null;
    $ping = false;
    $version = false;
    $file = null;
    $cliSocket = false;
    $cliTcp = false;

    for ($i = 0; $i < count($args); $i++) {
        $arg = $args[$i];
        if ($arg === '--help' || $arg === '-h') {
            echo clamd_cli_usage();
            exit(0);
        }
        if ($arg === '--ping') {
            $ping = true;
            continue;
        }
        if ($arg === '--version') {
            $version = true;
            continue;
        }
        if (str_starts_with($arg, '--')) {
            $name = substr($arg, 2);
            $value = null;
            $eq = strpos($name, '=');
            if ($eq !== false) {
                $value = substr($name, $eq + 1);
                $name = substr($name, 0, $eq);
            }
            if (!in_array($name, ['socket', 'host', 'port', 'timeout'], true)) {
                fwrite(STDERR, "未知选项: --{$name}\n" . clamd_cli_usage());
                exit(2);
            }
            if ($value === null) {
                if ($i + 1 >= count($args)) {
                    fwrite(STDERR, "选项 --{$name} 缺少值\n");
                    exit(2);
                }
                $value = $args[++$i];
            }
            if ($name === 'socket') {
                if ($value === '') {
                    fwrite(STDERR, "--socket 不能为空\n");
                    exit(2);
                }
                $socket = $value;
                $cliSocket = true;
            } elseif ($name === 'host') {
                if ($value === '') {
                    fwrite(STDERR, "--host 不能为空\n");
                    exit(2);
                }
                $host = $value;
                $cliTcp = true;
            } elseif ($name === 'port') {
                if (!preg_match('/^\d+$/', $value) || (int) $value < 1 || (int) $value > 65535) {
                    fwrite(STDERR, "--port 必须是 1..65535\n");
                    exit(2);
                }
                $port = (int) $value;
                $cliTcp = true;
            } elseif ($name === 'timeout') {
                if (!is_numeric($value) || (float) $value <= 0) {
                    fwrite(STDERR, "--timeout 必须是正数秒\n");
                    exit(2);
                }
                $timeout = (float) $value;
            }
            continue;
        }
        if ($file !== null) {
            fwrite(STDERR, "只能指定一个输入文件\n" . clamd_cli_usage());
            exit(2);
        }
        $file = $arg;
    }

    if ($cliSocket && $cliTcp) {
        fwrite(STDERR, "--socket 与 --host/--port 不能同时使用\n");
        exit(2);
    }
    if ($ping && $version) {
        fwrite(STDERR, "--ping 与 --version 不能同时使用\n");
        exit(2);
    }
    if (($ping || $version) && $file !== null) {
        fwrite(STDERR, "--ping/--version 不接受输入文件\n");
        exit(2);
    }
    if (!$ping && !$version && $file === null) {
        fwrite(STDERR, "缺少输入文件（使用 - 读取 stdin）\n" . clamd_cli_usage());
        exit(2);
    }

    if ($socket === null && !$cliTcp) {
        $envSocket = getenv('CLAMD_SOCKET');
        if ($envSocket !== false && $envSocket !== '') {
            $socket = $envSocket;
        }
    }
    $host ??= (getenv('CLAMD_HOST') ?: '127.0.0.1');
    $port ??= (int) (getenv('CLAMD_PORT') ?: '3310');
    $timeout ??= (float) (getenv('CLAMD_TIMEOUT') ?: '30');
    if ($timeout <= 0) {
        fwrite(STDERR, 'CLAMD_TIMEOUT 必须大于 0\n');
        exit(2);
    }

    $fp = null;
    try {
        $fp = clamd_connect($socket, $host, $port, $timeout);
        if ($ping) {
            $reply = clamd_command($fp, 'PING');
            if ($reply !== 'PONG') {
                throw new RuntimeException("clamd PING 返回异常: {$reply}");
            }
            echo "PONG\n";
            exit(0);
        }
        if ($version) {
            $reply = clamd_command($fp, 'VERSION');
            if (!str_starts_with($reply, 'ClamAV ')) {
                throw new RuntimeException("clamd VERSION 返回异常: {$reply}");
            }
            echo $reply . "\n";
            exit(0);
        }
        if ($file === '-') {
            $result = clamd_scan_stream($fp, STDIN);
        } else {
            $result = clamd_scan_path($fp, $file);
        }
        if ($result['status'] === 'clean') {
            echo "CLEAN\n";
            exit(0);
        }
        if ($result['status'] === 'found') {
            echo "FOUND {$result['signature']}\n";
            exit(1);
        }
        fwrite(STDERR, "ERROR clamd 返回: {$result['raw']}\n");
        exit(2);
    } catch (Throwable $e) {
        fwrite(STDERR, 'ERROR ' . $e->getMessage() . "\n");
        exit(2);
    } finally {
        if (is_resource($fp)) {
            fclose($fp);
        }
    }
}
