<?php
// lzf 烟测：compress/decompress（含固定向量、二进制、空串）、lzf_optimized_for、
// lzf.compress 流过滤器的 ZV 分块 framing 与损坏数据 warning。

declare(strict_types=1);

function lzf_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

function lzf_parse_filter(string $data): string
{
    $out = '';
    $off = 0;
    $len = strlen($data);
    while ($off < $len) {
        lzf_check($len - $off >= 5, 'filter block header truncated');
        lzf_check(substr($data, $off, 2) === 'ZV', 'filter block signature');
        $type = ord($data[$off + 2]);
        if ($type === 0) {
            $usize = (ord($data[$off + 3]) << 8) | ord($data[$off + 4]);
            $off += 5;
            lzf_check($off + $usize <= $len, 'uncompressed block truncated');
            $out .= substr($data, $off, $usize);
            $off += $usize;
        } elseif ($type === 1) {
            lzf_check($len - $off >= 7, 'compressed block header truncated');
            $csize = (ord($data[$off + 3]) << 8) | ord($data[$off + 4]);
            $usize = (ord($data[$off + 5]) << 8) | ord($data[$off + 6]);
            $off += 7;
            lzf_check($csize > 0 && $off + $csize <= $len, 'compressed block truncated');
            $chunk = lzf_decompress(substr($data, $off, $csize));
            lzf_check(is_string($chunk) && strlen($chunk) === $usize, 'compressed block size');
            $out .= $chunk;
            $off += $csize;
        } else {
            lzf_check(false, 'unknown filter block type');
        }
    }
    return $out;
}

function lzf_filter_roundtrip(string $input): string
{
    $path = tempnam(sys_get_temp_dir(), 'lzf');
    lzf_check($path !== false, 'tempnam');
    $fp = fopen($path, 'wb');
    lzf_check($fp !== false, 'fopen');
    $filter = stream_filter_append($fp, 'lzf.compress', STREAM_FILTER_WRITE);
    lzf_check($filter !== false, 'append lzf.compress filter');
    lzf_check(fwrite($fp, $input) === strlen($input), 'fwrite');
    fclose($fp);
    $encoded = file_get_contents($path);
    @unlink($path);
    lzf_check(is_string($encoded) && $encoded !== '', 'filter output');
    lzf_check(strncmp($encoded, 'ZV', 2) === 0, 'filter signature');
    lzf_check(lzf_parse_filter($encoded) === $input, 'filter payload roundtrip');
    return $encoded;
}

lzf_check(extension_loaded('lzf'), 'lzf extension not loaded');
foreach (['lzf_compress', 'lzf_decompress', 'lzf_optimized_for'] as $function) {
    lzf_check(function_exists($function), "missing function {$function}");
}
lzf_check(lzf_optimized_for() === 1, 'default build is optimized for speed');

$text = 'This is test of LZF extension';
$compressed = lzf_compress($text);
lzf_check(is_string($compressed) && $compressed !== '', 'compress text');
lzf_check(lzf_decompress($compressed) === $text, 'text roundtrip');
lzf_check(
    lzf_decompress(base64_decode('BFRoaXMgIAIUdGVzdCBvZiBMWkYgZXh0ZW5zaW9u')) === $text,
    'fixed vector decompress'
);
lzf_check(lzf_compress('') === false, 'empty compress returns false');

// 二进制、NUL、重复数据与不可压的确定性序列。
$binary = '';
for ($i = 0; $i < 5000; $i++) {
    $binary .= chr(($i * 73 + 19) & 0xff) . "\0";
}
$binary .= str_repeat("lzf-repeat-block-", 5000);
$binary .= "\0\0tail\0";
$binaryCompressed = lzf_compress($binary);
lzf_check(is_string($binaryCompressed) && strlen($binaryCompressed) < strlen($binary), 'compress binary');
lzf_check(lzf_decompress($binaryCompressed) === $binary, 'binary roundtrip');

// 流过滤器：小输入与超过单块上限（65535 字节）的输入。
$smallEncoded = lzf_filter_roundtrip($text);
lzf_check($smallEncoded === "ZV\0\0\x1d" . $text, 'small filter falls back to uncompressed block');
$big = str_repeat("The quick brown fox jumps over the lazy dog.\n", 4000);
$bigEncoded = lzf_filter_roundtrip($big);
lzf_check(strlen($bigEncoded) < strlen($big), 'big filter compresses');

// 损坏的压缩数据：warning + false。
$warnings = [];
set_error_handler(static function (int $errno, string $errstr) use (&$warnings): bool {
    $warnings[] = $errstr;
    return true;
});
$bad = lzf_decompress("\xff\x00");
restore_error_handler();
lzf_check($bad === false, 'corrupt input returns false');
lzf_check(
    count($warnings) === 1 && strpos($warnings[0], 'LZF decompression failed') !== false,
    'corrupt input warning'
);

echo "lzf smoke ok\n";
