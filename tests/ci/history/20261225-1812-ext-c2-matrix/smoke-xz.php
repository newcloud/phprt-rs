<?php
if (!extension_loaded('xz')) {
    fwrite(STDERR, "xz missing\n");
    exit(1);
}

$s = str_repeat('xz matrix ', 1000);
foreach ([0, 6] as $level) {
    $c = xzencode($s, $level);
    if (!is_string($c) || $c === '' || xzdecode($c) !== $s) {
        fwrite(STDERR, "xz roundtrip failed at level $level\n");
        exit(2);
    }
}

$tmp = tempnam(sys_get_temp_dir(), 'xzsmoke');
$fh = xzopen($tmp, 'w');
if ($fh === false || xzwrite($fh, $s) !== strlen($s)) {
    fwrite(STDERR, "xz stream write failed\n");
    exit(3);
}
xzclose($fh);
$fh = xzopen($tmp, 'r');
ob_start();
$n = xzpassthru($fh);
$out = ob_get_clean();
xzclose($fh);
unlink($tmp);
if ($n !== strlen($s) || $out !== $s) {
    fwrite(STDERR, "xz stream read failed\n");
    exit(4);
}

echo "xz smoke ok\n";
