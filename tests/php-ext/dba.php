<?php
// dba 烟测：逐个 handler 写入 / 读取 / 遍历 / 删除。参数是要测的 handler 列表。
$want = array_slice($argv, 1);
$have = dba_handlers();
echo "handlers: ", implode(",", $have), "\n";
$dir = sys_get_temp_dir() . "/dba-smoke-" . getmypid();
@mkdir($dir);
$fail = 0;
foreach ($want as $h) {
    if (!in_array($h, $have, true)) {
        echo "FAIL $h: 未编入\n";
        $fail++;
        continue;
    }
    $file = "$dir/$h.db";
    if ($h === "cdb") {
        // cdb 只读：用 cdb_make 写，再用 cdb 读。
        $w = dba_open($file, "n", "cdb_make");
        dba_insert("k1", "v1", $w);
        dba_insert("k2", str_repeat("x", 1000), $w);
        dba_close($w);
        $r = dba_open($file, "r", "cdb");
        $ok = dba_fetch("k1", $r) === "v1" && strlen(dba_fetch("k2", $r)) === 1000;
        $keys = [];
        for ($k = dba_firstkey($r); $k !== false; $k = dba_nextkey($r)) $keys[] = $k;
        $ok = $ok && $keys === ["k1", "k2"];
        dba_close($r);
    } else {
        $db = dba_open($file, "n", $h);
        if ($db === false) { echo "FAIL $h: open\n"; $fail++; continue; }
        dba_insert("k1", "v1", $db);
        dba_insert("k2", "v2", $db);
        dba_replace("k1", "v1b", $db);
        dba_delete("k2", $db);
        $ok = dba_fetch("k1", $db) === "v1b" && !dba_exists("k2", $db);
        // inifile 是文本格式，值里的 NUL 会截断，只测文本值。
        $v3 = $h === "inifile" ? "text v3" : "\0bin\xff";
        dba_insert("k3", $v3, $db);
        $ok = $ok && dba_fetch("k3", $db) === $v3;
        $n = 0;
        for ($k = dba_firstkey($db); $k !== false; $k = dba_nextkey($db)) $n++;
        $ok = $ok && $n === 2;
        dba_sync($db);
        dba_close($db);
        $db = dba_open($file, "r", $h);
        $ok = $ok && dba_fetch("k1", $db) === "v1b";
        dba_close($db);
    }
    echo ($ok ? "PASS" : "FAIL"), " $h\n";
    if (!$ok) $fail++;
}
exec("rm -rf " . escapeshellarg($dir));
exit($fail ? 1 : 0);
