<?php
foreach (['mysqli', 'mysqlnd', 'mysqlnd_ed25519', 'mysqlnd_parsec'] as $e) {
    if (!extension_loaded($e)) {
        fwrite(STDERR, "missing $e\n");
        exit(1);
    }
}
if (!function_exists('mysqli_get_client_info')) {
    fwrite(STDERR, "mysqli_get_client_info missing\n");
    exit(2);
}
$info = mysqli_get_client_info();
if (!is_string($info) || $info === '') {
    fwrite(STDERR, "mysqlnd client info empty\n");
    exit(3);
}
echo "mysqlnd smoke ok\n";
