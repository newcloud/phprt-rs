<?php
if (!extension_loaded('snappy')) {
    fwrite(STDERR, "snappy not loaded\n");
    exit(10);
}
if (!function_exists('snappy_compress') || !function_exists('snappy_uncompress')) {
    fwrite(STDERR, "snappy functions missing\n");
    exit(11);
}
if (phpversion('snappy') !== '0.2.3') {
    fwrite(STDERR, 'snappy version=' . var_export(phpversion('snappy'), true) . "\n");
    exit(12);
}

$small = "A small string to compress\n";
$compressed = snappy_compress($small);
if (!is_string($compressed) || bin2hex($compressed) !== '1b684120736d616c6c20737472696e6720746f20636f6d70726573730a') {
    fwrite(STDERR, 'small compress=' . var_export($compressed, true) . "\n");
    exit(13);
}
if (snappy_uncompress($compressed) !== $small) {
    fwrite(STDERR, "small roundtrip mismatch\n");
    exit(14);
}

$inputs = [
    '',
    'a',
    "\0\xff\x01binary",
    str_repeat("The quick brown fox jumps over the lazy dog.\n", 5000),
];
foreach ($inputs as $i => $data) {
    $out = snappy_compress($data);
    if (!is_string($out)) {
        fwrite(STDERR, "compress failed case $i\n");
        exit(15);
    }
    if (snappy_uncompress($out) !== $data) {
        fwrite(STDERR, "roundtrip mismatch case $i\n");
        exit(16);
    }
}

$warnings = [];
set_error_handler(function (int $no, string $msg) use (&$warnings): bool {
    $warnings[] = [$no, $msg];
    return true;
});
$bad = snappy_compress(123);
$bad2 = snappy_uncompress([]);
$bad3 = snappy_uncompress('not a snappy frame');
restore_error_handler();
if ($bad !== false || $bad2 !== false || $bad3 !== false) {
    fwrite(STDERR, "bad input did not return false\n");
    exit(17);
}
foreach (['snappy_compress : expects parameter to be string.',
          'snappy_uncompress : expects parameter to be string.',
          'snappy_uncompress : data error'] as $needle) {
    $found = false;
    foreach ($warnings as [$no, $msg]) {
        if ($no === E_WARNING && strpos($msg, $needle) !== false) {
            $found = true;
            break;
        }
    }
    if (!$found) {
        fwrite(STDERR, "missing warning: $needle\n");
        exit(18);
    }
}

echo 'snappy smoke ok' . "\n";
