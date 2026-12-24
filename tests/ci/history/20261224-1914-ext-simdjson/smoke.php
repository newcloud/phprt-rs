<?php
if (!extension_loaded('simdjson')) {
    fwrite(STDERR, "simdjson not loaded\n");
    exit(10);
}
if (!function_exists('simdjson_decode')) {
    fwrite(STDERR, "simdjson_decode missing\n");
    exit(11);
}
if (!is_subclass_of('SimdJsonException', 'RuntimeException')) {
    fwrite(STDERR, "SimdJsonException parent mismatch\n");
    exit(24);
}
$veParent = PHP_VERSION_ID >= 80000 ? 'ValueError' : 'Error';
if (!is_subclass_of('SimdJsonValueError', $veParent)) {
    fwrite(STDERR, "SimdJsonValueError parent mismatch\n");
    exit(25);
}

$json = <<<'JSON'
{
  "Image": {
    "Width": 800,
    "Height": 600,
    "Title": "View from 15th Floor",
    "Thumbnail": {
      "Url": "http://www.example.com/image/481989943",
      "Height": 125,
      "Width": 100
    },
    "Animated": false,
    "IDs": [116, 943, 234, 38793, {"p": "30"}]
  }
}
JSON;

if (simdjson_is_valid($json) !== true) {
    fwrite(STDERR, "is_valid valid failed\n");
    exit(12);
}
if (simdjson_is_valid('{"broken":') !== false) {
    fwrite(STDERR, "is_valid invalid failed\n");
    exit(13);
}

$array = simdjson_decode($json, true);
if (!is_array($array) || $array['Image']['Width'] !== 800
    || $array['Image']['Thumbnail']['Url'] !== 'http://www.example.com/image/481989943'
    || $array['Image']['Animated'] !== false
    || $array['Image']['IDs'][4]['p'] !== '30') {
    fwrite(STDERR, 'decode associative mismatch: ' . var_export($array, true) . "\n");
    exit(14);
}

$object = simdjson_decode($json, false);
if (!is_object($object) || !isset($object->Image) || $object->Image->Width !== 800
    || $object->Image->Thumbnail->Height !== 125) {
    fwrite(STDERR, "decode object mismatch\n");
    exit(15);
}

if (simdjson_key_value($json, 'Image/Thumbnail/Url') !== 'http://www.example.com/image/481989943') {
    fwrite(STDERR, "key_value nested failed\n");
    exit(16);
}
if (simdjson_key_value($json, '/Image/Width') !== 800) {
    fwrite(STDERR, "key_value leading slash failed\n");
    exit(17);
}
$last = simdjson_key_value($json, 'Image/IDs/4', true);
if (!is_array($last) || $last['p'] !== '30') {
    fwrite(STDERR, "key_value associative failed\n");
    exit(18);
}
if (simdjson_key_exists($json, 'Image/IDs/1') !== true
    || simdjson_key_exists($json, 'Image/Missing') !== false) {
    fwrite(STDERR, "key_exists failed\n");
    exit(19);
}
if (simdjson_key_count($json, 'Image/IDs') !== 5) {
    fwrite(STDERR, 'key_count failed: ' . var_export(simdjson_key_count($json, 'Image/IDs'), true) . "\n");
    exit(20);
}

try {
    simdjson_decode('{"broken":', true);
    fwrite(STDERR, "invalid json did not throw\n");
    exit(21);
} catch (\SimdJsonException $e) {
    if ($e->getMessage() === '') {
        fwrite(STDERR, "SimdJsonException message missing\n");
        exit(26);
    }
}
try {
    simdjson_decode($json, true, 0);
    fwrite(STDERR, "depth 0 did not throw\n");
    exit(22);
} catch (\SimdJsonValueError $e) {
    // expected
}

if (simdjson_decode('[1, 2.5, "x", null, true, false]', true)
    !== [1, 2.5, 'x', null, true, false]) {
    fwrite(STDERR, "scalar decode mismatch\n");
    exit(23);
}

echo 'simdjson smoke ok (PHP ' . PHP_VERSION . ')' . "\n";
