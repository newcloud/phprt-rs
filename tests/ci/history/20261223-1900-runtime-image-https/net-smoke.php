<?php
// 最小运行镜像的网络访问与 CA 证书读取烟测（只用 PHP 扩展，不依赖 shell / curl 命令）。
declare(strict_types=1);

$failures = 0;
function check(string $name, bool $ok, string $detail = ''): void {
    global $failures;
    echo ($ok ? 'PASS ' : 'FAIL ') . $name;
    if ($detail !== '') {
        echo ': ' . $detail;
    }
    echo "\n";
    if (!$ok) {
        $failures++;
    }
}

echo 'PHP ', PHP_VERSION, " (", PHP_SAPI, ")\n";
check('openssl extension', extension_loaded('openssl'));
check('curl extension', extension_loaded('curl'));
if (!extension_loaded('openssl') || !extension_loaded('curl')) {
    exit(1);
}

$tree = '/opt/php-8.5.13';
$envCa = getenv('SSL_CERT_FILE');
$iniOpenSslCa = ini_get('openssl.cafile');
$iniCurlCa = ini_get('curl.cainfo');
echo "SSL_CERT_FILE=$envCa\n";
echo "openssl.cafile=$iniOpenSslCa\n";
echo "curl.cainfo=$iniCurlCa\n";

$caFile = is_string($envCa) && $envCa !== '' ? $envCa : "$tree/etc/ssl/cert.pem";
check('CA file exists', is_file($caFile) && is_readable($caFile), $caFile);
check('openssl.cafile points to CA file', $iniOpenSslCa === $caFile, (string) $iniOpenSslCa);
check('curl.cainfo points to CA file', $iniCurlCa === $caFile, (string) $iniCurlCa);
check('CA file size > 100KB', ($size = @filesize($caFile)) !== false && $size > 100000, (string) $size);
check('minimal image has no system CA fallback',
    !is_file('/etc/pki/tls/cert.pem') && !is_file('/etc/ssl/certs/ca-certificates.crt'),
    'no /etc/pki/tls/cert.pem and no /etc/ssl/certs/ca-certificates.crt');

$pem = (string) @file_get_contents($caFile);
preg_match_all('/-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----/s', $pem, $matches);
$certCount = count($matches[0]);
check('CA bundle parses certificates', $certCount > 10, "certificates=$certCount");
if ($certCount > 0) {
    $parsed = @openssl_x509_parse($matches[0][0]);
    check('openssl_x509_parse first CA', is_array($parsed) && !empty($parsed['subject']));
    echo '  first CA subject: ', is_array($parsed) ? ($parsed['name'] ?? json_encode($parsed['subject'])) : 'n/a', "\n";
    echo '  first CA validTo: ', is_array($parsed) ? ($parsed['validTo'] ?? 'n/a') : 'n/a', "\n";
    echo '  first CA sha256: ', (string) @openssl_x509_fingerprint($matches[0][0], 'sha256'), "\n";
}

$curl = curl_version();
check('curl has HTTPS protocol', in_array('https', $curl['protocols'] ?? [], true), implode(',', $curl['protocols'] ?? []));
check('curl has a TLS backend', !empty($curl['ssl_version']), (string) ($curl['ssl_version'] ?? ''));
echo 'curl version: ', $curl['version'] ?? 'n/a', "\n";
echo 'openssl version: ', OPENSSL_VERSION_TEXT, "\n";
$certLocations = openssl_get_cert_locations();
echo 'openssl cert locations: ', json_encode($certLocations), "\n";

$urls = [
    'https://example.com/',
    'https://www.php.net/',
    'https://curl.se/',
];

foreach ($urls as $url) {
    // 1) curl 扩展，走默认 ini 里的 curl.cainfo / SSL_CERT_FILE。
    $ch = curl_init($url);
    curl_setopt_array($ch, [
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_HEADER => true,
        CURLOPT_NOBODY => true,
        CURLOPT_FOLLOWLOCATION => true,
        CURLOPT_MAXREDIRS => 3,
        CURLOPT_TIMEOUT => 20,
        CURLOPT_CONNECTTIMEOUT => 10,
        CURLOPT_SSL_VERIFYPEER => true,
        CURLOPT_SSL_VERIFYHOST => 2,
    ]);
    if (defined('CURLOPT_CERTINFO')) {
        curl_setopt($ch, CURLOPT_CERTINFO, true);
    }
    $body = curl_exec($ch);
    $errno = curl_errno($ch);
    $error = curl_error($ch);
    $http = (int) curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
    $effective = (string) curl_getinfo($ch, CURLINFO_EFFECTIVE_URL);
    $certinfo = curl_getinfo($ch, CURLINFO_CERTINFO);
    curl_close($ch);
    check("curl HTTPS $url", $body !== false && $errno === 0 && $http >= 200 && $http < 400,
        "http=$http errno=$errno effective=$effective" . ($error !== '' ? " error=$error" : ''));
    if (is_array($certinfo) && isset($certinfo[0]) && is_array($certinfo[0])) {
        $first = $certinfo[0];
        echo '  certinfo: ', count($certinfo), ' cert(s); subject=', ($first['Subject'] ?? 'n/a'),
            '; issuer=', ($first['Issuer'] ?? 'n/a'), '; expire=', ($first['Expire date'] ?? 'n/a'), "\n";
    }

    // 2) PHP stream wrapper：走 openssl.cafile / SSL_CERT_FILE。
    $ctx = stream_context_create([
        'http' => ['timeout' => 20, 'follow_location' => 1, 'max_redirects' => 3],
    ]);
    $content = @file_get_contents($url, false, $ctx);
    $headers = $http_response_header ?? [];
    $status = $headers[0] ?? 'no-response';
    check("stream HTTPS $url", $content !== false, "$status bytes=" . ($content === false ? 0 : strlen($content)));
}

// 3) 用 openssl 扩展直接做 TLS 握手，并校验远端证书链。
$host = 'example.com';
$ctx = stream_context_create([
    'ssl' => [
        'verify_peer' => true,
        'verify_peer_name' => true,
        'allow_self_signed' => false,
        'cafile' => $caFile,
        'peer_name' => $host,
        'capture_peer_cert' => true,
    ],
]);
$errno = 0;
$errstr = '';
$socket = @stream_socket_client("ssl://$host:443", $errno, $errstr, 15, STREAM_CLIENT_CONNECT, $ctx);
check("openssl TLS handshake $host", $socket !== false, $socket === false ? "errno=$errno err=$errstr" : 'connected');
if ($socket !== false) {
    $params = stream_context_get_params($socket);
    $cert = $params['options']['ssl']['peer_certificate'] ?? null;
    check("openssl peer certificate $host", $cert !== null);
    if ($cert !== null) {
        $info = openssl_x509_parse($cert);
        check("openssl peer cert parse $host", is_array($info));
        echo '  peer subject: ', $info['name'] ?? 'n/a', "\n";
        echo '  peer validTo: ', $info['validTo'] ?? 'n/a', "\n";
        echo '  peer sha256: ', (string) openssl_x509_fingerprint($cert, 'sha256'), "\n";
    }
    fclose($socket);
}

// 4) 负向对照：明确传入错误 CA 必须失败，证明确实在用镜像里的 CA 文件。
$ch = curl_init('https://example.com/');
curl_setopt_array($ch, [
    CURLOPT_RETURNTRANSFER => true,
    CURLOPT_NOBODY => true,
    CURLOPT_TIMEOUT => 10,
    CURLOPT_SSL_VERIFYPEER => true,
    CURLOPT_SSL_VERIFYHOST => 2,
    CURLOPT_CAINFO => '/dev/null',
]);
$body = curl_exec($ch);
$errno = curl_errno($ch);
$error = curl_error($ch);
curl_close($ch);
check('curl with empty CA fails (negative control)', $body === false && $errno !== 0, "errno=$errno error=$error");

$badCtx = stream_context_create([
    'ssl' => [
        'verify_peer' => true,
        'verify_peer_name' => true,
        'cafile' => '/dev/null',
        'peer_name' => 'example.com',
    ],
]);
$badErrno = 0;
$badErrstr = '';
$badSocket = @stream_socket_client('ssl://example.com:443', $badErrno, $badErrstr, 10, STREAM_CLIENT_CONNECT, $badCtx);
$badOpenSslError = '';
while (($e = openssl_error_string()) !== false) {
    $badOpenSslError .= ($badOpenSslError === '' ? '' : '; ') . $e;
}
check('openssl with empty CA fails (negative control)', $badSocket === false,
    "errno=$badErrno err=$badErrstr" . ($badOpenSslError !== '' ? " openssl=$badOpenSslError" : ''));
if ($badSocket !== false) {
    fclose($badSocket);
}

echo $failures === 0 ? "RESULT: ALL PASS\n" : "RESULT: $failures FAILURE(S)\n";
exit($failures === 0 ? 0 : 1);
