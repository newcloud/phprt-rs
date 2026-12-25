<?php
class YacSmokeValue
{
    public $a = 7;
    public $b = 'text';
}

if (!extension_loaded('yac')) {
    fwrite(STDERR, "yac not loaded\n");
    exit(10);
}
if (phpversion('yac') !== '3.0.3' || YAC_VERSION !== '3.0.3') {
    fwrite(STDERR, 'yac version=' . var_export(phpversion('yac'), true) . "\n");
    exit(11);
}
foreach (['YAC_MAX_KEY_LEN' => 48, 'YAC_MAX_VALUE_RAW_LEN' => 67108863, 'YAC_MAX_RAW_COMPRESSED_LEN' => 1048576] as $name => $want) {
    if (!defined($name) || constant($name) !== $want) {
        fwrite(STDERR, 'constant mismatch: ' . $name . "\n");
        exit(12);
    }
}

$warnings = [];
set_error_handler(function (int $no, string $msg) use (&$warnings): bool {
    $warnings[] = [$no, $msg];
    return true;
});

$yac = new Yac();
$yac->flush();

// 基本 set/get/add/delete 与默认值语义。
if ($yac->set('k', 'value') !== true || $yac->get('k') !== 'value') {
    fwrite(STDERR, "basic set/get failed\n");
    exit(13);
}
if ($yac->get('missing') !== false || $yac->get('missing', 'sentinel') !== 'sentinel') {
    fwrite(STDERR, "missing/default semantics failed\n");
    exit(14);
}
$yac->set('stored_false', false);
if ($yac->get('stored_false', 'none') !== false) {
    fwrite(STDERR, "stored false disambiguation failed\n");
    exit(15);
}
if ($yac->add('k', 'other') !== false || $yac->add('new', 'added') !== true || $yac->get('new') !== 'added') {
    fwrite(STDERR, "add semantics failed\n");
    exit(16);
}
if ($yac->delete('k') !== true || $yac->get('k') !== false) {
    fwrite(STDERR, "delete failed\n");
    exit(17);
}

// 属性访问与多键读写。
$yac->foo = 'bar';
if ($yac->foo !== 'bar' || isset($yac->missing) !== false) {
    fwrite(STDERR, "property access failed\n");
    exit(18);
}
unset($yac->foo);
if ($yac->get('foo') !== false) {
    fwrite(STDERR, "property unset failed\n");
    exit(19);
}
if ($yac->set(['a' => 1, 'b' => [2, 3]]) !== true) {
    fwrite(STDERR, "multi set failed\n");
    exit(20);
}
$multi = $yac->get(['a', 'b', 'missing'], 'dflt');
if ($multi !== ['a' => 1, 'b' => [2, 3], 'missing' => 'dflt']) {
    fwrite(STDERR, 'multi get=' . var_export($multi, true) . "\n");
    exit(21);
}

// 前缀隔离、has()、info()/dump()。
$p1 = new Yac('p1_');
$p2 = new Yac('p2_');
$p1->set('same', 'one');
$p2->set('same', 'two');
if ($p1->get('same') !== 'one' || $p2->get('same') !== 'two') {
    fwrite(STDERR, "prefix isolation failed\n");
    exit(22);
}
if (!$p1->has('same') || $p1->has('missing')) {
    fwrite(STDERR, "has() failed\n");
    exit(23);
}
$info = $p1->info();
if (!is_array($info) || ($info['memory_size'] ?? 0) <= 0 || ($info['slots_size'] ?? 0) <= 0) {
    fwrite(STDERR, 'info=' . var_export($info, true) . "\n");
    exit(24);
}
$dump = $p1->dump();
$dumpKeys = is_array($dump) ? array_map(function (array $item): string {
    return $item['key'];
}, $dump) : [];
if (!in_array('same', $dumpKeys, true) || in_array('p1_same', $dumpKeys, true)) {
    fwrite(STDERR, 'dump=' . var_export($dump, true) . "\n");
    exit(25);
}

// 数组 / stdClass / 自定义对象与二进制串往返。
$obj = new stdClass();
$obj->name = 'yac';
$obj->nested = ['x' => 1, 'y' => true];
$payloads = [
    'array' => ['list' => [1, 2, 3], 'assoc' => ['k' => 'v'], 'null' => null],
    'stdclass' => $obj,
    'custom' => new YacSmokeValue(),
    'binary' => "\0\xff\x01binary\0tail",
    'null' => null,
    'int' => 42,
    'float' => 3.5,
    'bool' => true,
];
foreach ($payloads as $key => $value) {
    if ($yac->set($key, $value) !== true) {
        fwrite(STDERR, "set failed: $key\n");
        exit(26);
    }
    $got = $yac->get($key);
    if ($got != $value || gettype($got) !== gettype($value)) {
        fwrite(STDERR, "roundtrip mismatch: $key\n");
        exit(27);
    }
}

// 超过 compress_threshold（测试传 1024）的重复文本走随包 LZ4 压缩往返。
$large = str_repeat("The quick brown fox jumps over the lazy dog.\n", 500);
if ($yac->set('large', $large) !== true || $yac->get('large') !== $large) {
    fwrite(STDERR, "compressed roundtrip failed\n");
    exit(28);
}

// 校验和/损坏检测：直接覆盖共享内存不可行，至少确认重写与 flush 后一致。
$yac->set('replace', 'old');
$yac->set('replace', 'new-value');
if ($yac->get('replace') !== 'new-value') {
    fwrite(STDERR, "replace failed\n");
    exit(29);
}
$p1->flush();
if ($yac->get('a') !== false || $p2->get('same') !== false) {
    fwrite(STDERR, "flush failed\n");
    exit(30);
}

// 超出 key 长度应拒绝并抛异常? 仅验证非法前缀构造抛异常。
$threw = false;
try {
    new Yac(str_repeat('x', 49));
} catch (Throwable $e) {
    $threw = true;
}
if (!$threw) {
    fwrite(STDERR, "overlong prefix did not throw\n");
    exit(31);
}

restore_error_handler();
if ($warnings !== []) {
    fwrite(STDERR, 'warnings=' . var_export($warnings, true) . "\n");
    exit(32);
}

echo "yac smoke ok\n";
