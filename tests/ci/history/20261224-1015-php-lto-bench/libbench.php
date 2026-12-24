<?php
function bench($name, $iters, $fn) {
    for ($i = 0; $i < max(1, intdiv($iters, 10)); $i++) { $fn(); }
    $t = hrtime(true);
    for ($i = 0; $i < $iters; $i++) { $fn(); }
    $ms = (hrtime(true) - $t) / 1e6;
    printf("%-18s %10.2f\n", $name, $ms);
}

$rows = [];
for ($i = 0; $i < 1500; $i++) {
    $rows[] = [
        "id" => $i,
        "name" => "user-$i-ünïcode",
        "tags" => ["alpha", "beta", "tag-$i"],
        "score" => $i * 0.125,
        "nested" => ["a" => $i % 7, "b" => ($i % 2) === 0, "c" => str_repeat("x", $i % 11)],
    ];
}
$tree = ["items" => $rows, "total" => count($rows), "meta" => ["ok" => true, "version" => 1]];
$encoded = json_encode($tree);
bench("json_encode", 1500, function () use ($tree) { json_encode($tree); });
bench("json_decode", 800, function () use ($encoded) { json_decode($encoded, true); });

$mb = str_repeat("ÄÖÜäöüßStraße Ελληνικά 日本語テスト 🙂 ", 400);
bench("mb_strtolower", 16000, function () use ($mb) { mb_strtolower($mb); });
bench("mb_strtoupper", 12000, function () use ($mb) { mb_strtoupper($mb); });
bench("mb_substr", 1500, function () use ($mb) {
    for ($i = 0; $i < 500; $i++) { mb_substr($mb, $i * 3, 64); }
});

$text = str_repeat("The quick brown fox jumps over the lazy dog 12345.\n", 120);
bench("preg_match_all", 60000, function () use ($text) {
    preg_match_all('/(?P<word>[a-z]+)\s+(?P<num>\d+)/', $text, $m);
});
bench("preg_replace", 60000, function () use ($text) {
    preg_replace('/([a-z]+)\s+(\d+)/', '$2:$1', $text);
});

$blob = str_repeat("compress me please 0123456789 abcdefghij ", 2000);
bench("gzcompress", 30000, function () use ($blob) { gzcompress($blob, 6); });
$packed = gzcompress($blob, 6);
bench("gzuncompress", 50000, function () use ($packed) { gzuncompress($packed); });
