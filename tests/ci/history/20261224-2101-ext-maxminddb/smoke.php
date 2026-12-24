<?php
if (!extension_loaded('maxminddb')) {
    fwrite(STDERR, "maxminddb not loaded\n");
    exit(10);
}
if (!class_exists('MaxMind\\Db\\Reader')) {
    fwrite(STDERR, "MaxMind\\Db\\Reader missing\n");
    exit(11);
}
if (\MaxMind\Db\Reader::MMDB_LIB_VERSION !== '1.14.1') {
    fwrite(STDERR, 'MMDB_LIB_VERSION=' . \MaxMind\Db\Reader::MMDB_LIB_VERSION . "\n");
    exit(12);
}

$data = __DIR__ . '/data';
$v4 = $data . '/MaxMind-DB-test-ipv4-24.mmdb';
$v6 = $data . '/MaxMind-DB-test-ipv6-24.mmdb';

$r4 = new \MaxMind\Db\Reader($v4);
$m4 = $r4->metadata();
$checks = [
    'binaryFormatMajorVersion' => 2,
    'binaryFormatMinorVersion' => 0,
    'ipVersion' => 4,
    'databaseType' => 'Test',
    'recordSize' => 24,
    'nodeByteSize' => 6,
    'languages' => ['en', 'zh'],
    'description' => ['en' => 'Test Database', 'zh' => 'Test Database Chinese'],
];
foreach ($checks as $prop => $want) {
    if ($m4->$prop !== $want) {
        fwrite(STDERR, "metadata $prop=" . var_export($m4->$prop, true) . "\n");
        exit(13);
    }
}
if (!is_int($m4->nodeCount) || $m4->nodeCount <= 0 || !is_int($m4->buildEpoch) || $m4->buildEpoch <= 0
    || !is_int($m4->searchTreeSize) || $m4->searchTreeSize <= 0) {
    fwrite(STDERR, "metadata numeric fields invalid\n");
    exit(14);
}

$expectV4 = [
    '1.1.1.1' => [['ip' => '1.1.1.1'], 32],
    '1.1.1.2' => [['ip' => '1.1.1.2'], 31],
    '1.1.1.255' => [null, 0],
];
foreach ($expectV4 as $ip => [$record, $prefixLen]) {
    $got = $r4->get($ip);
    if ($got !== $record) {
        fwrite(STDERR, "v4 get($ip)=" . var_export($got, true) . "\n");
        exit(15);
    }
    if ($record !== null) {
        $pair = $r4->getWithPrefixLen($ip);
        if (!is_array($pair) || count($pair) !== 2 || $pair[0] !== $record || $pair[1] !== $prefixLen) {
            fwrite(STDERR, "v4 getWithPrefixLen($ip)=" . var_export($pair, true) . "\n");
            exit(16);
        }
    }
}
try {
    $r4->get('2001:db8::1');
    fwrite(STDERR, "v4 IPv6 lookup did not throw\n");
    exit(17);
} catch (\InvalidArgumentException $e) {
    // expected
}
$r4->close();
try {
    $r4->get('1.1.1.1');
    fwrite(STDERR, "get after close did not throw\n");
    exit(18);
} catch (\BadMethodCallException $e) {
    // expected
}

$r6 = new \MaxMind\Db\Reader($v6);
$m6 = $r6->metadata();
if ($m6->ipVersion !== 6 || $m6->databaseType !== 'Test' || $m6->recordSize !== 24) {
    fwrite(STDERR, "v6 metadata invalid\n");
    exit(19);
}
$expectV6 = [
    '::2:0:0' => [['ip' => '::2:0:0'], 122],
    '::2:0:40' => [['ip' => '::2:0:40'], 124],
    '::1:ffff:ffff' => [['ip' => '::1:ffff:ffff'], 128],
];
foreach ($expectV6 as $ip => [$record, $prefixLen]) {
    if ($r6->get($ip) !== $record) {
        fwrite(STDERR, "v6 get($ip)=" . var_export($r6->get($ip), true) . "\n");
        exit(20);
    }
    $pair = $r6->getWithPrefixLen($ip);
    if (!is_array($pair) || $pair[0] !== $record || $pair[1] !== $prefixLen) {
        fwrite(STDERR, "v6 getWithPrefixLen($ip)=" . var_export($pair, true) . "\n");
        exit(21);
    }
}
if ($r6->get('2001:db8::1') !== null) {
    fwrite(STDERR, "v6 unmatched lookup should be null\n");
    exit(22);
}
$r6->close();

try {
    new \MaxMind\Db\Reader($data . '/does-not-exist.mmdb');
    fwrite(STDERR, "missing file did not throw\n");
    exit(23);
} catch (\InvalidArgumentException $e) {
    // expected
}
try {
    new \MaxMind\Db\Reader($data . '/README.md');
    fwrite(STDERR, "invalid db did not throw\n");
    exit(24);
} catch (\MaxMind\Db\Reader\InvalidDatabaseException $e) {
    if (!($e instanceof \Exception)) {
        fwrite(STDERR, "InvalidDatabaseException parent mismatch\n");
        exit(25);
    }
}

echo 'maxminddb smoke ok (lib ' . \MaxMind\Db\Reader::MMDB_LIB_VERSION . ')' . "\n";
