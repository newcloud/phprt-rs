<?php
$dir = $argv[1] ?? sys_get_temp_dir();
$name = 'xlswriter-smoke.xlsx';
$config = ['path' => $dir];

if (!extension_loaded('xlswriter')) {
    fwrite(STDERR, "xlswriter not loaded\n");
    exit(10);
}
if (!class_exists('Vtiful\\Kernel\\Excel')) {
    fwrite(STDERR, "Vtiful\\Kernel\\Excel missing\n");
    exit(11);
}

$excel = new \Vtiful\Kernel\Excel($config);
$file = $excel->fileName($name, 'Sheet1')
    ->computeFormula(true)
    ->header(['Name', 'Score'])
    ->data([
        ['Alice', 92.5],
        ['Bob', 78],
    ])
    ->insertText(3, 0, 'Total')
    ->insertFormula(3, 1, '=SUM(B2:B3)')
    ->addSheet('Second')
    ->header(['Item', 'Count'])
    ->data([
        ['foo', 7],
        ['bar', 8],
    ]);
$path = $file->output();
if (!is_file($path)) {
    fwrite(STDERR, "output missing: $path\n");
    exit(12);
}

$reader = new \Vtiful\Kernel\Excel($config);
$reader->openFile($name);
$sheets = $reader->sheetList();
if ($sheets !== ['Sheet1', 'Second']) {
    fwrite(STDERR, 'sheetList mismatch: ' . var_export($sheets, true) . "\n");
    exit(13);
}

$one = $reader->openSheet('Sheet1')->getSheetData();
$expectOne = [
    ['Name', 'Score'],
    ['Alice', 92.5],
    ['Bob', 78],
    ['Total', 170.5],
];
if (count($one) !== count($expectOne)) {
    fwrite(STDERR, 'Sheet1 row count: ' . var_export($one, true) . "\n");
    exit(14);
}
foreach ($expectOne as $r => $row) {
    foreach ($row as $c => $want) {
        $got = $one[$r][$c] ?? null;
        if (is_float($want) || is_int($want)) {
            if (!is_numeric($got) || abs((float) $got - (float) $want) > 1e-9) {
                fwrite(STDERR, "Sheet1[$r][$c] = " . var_export($got, true) . ", want $want\n");
                exit(15);
            }
        } elseif ($got !== $want) {
            fwrite(STDERR, "Sheet1[$r][$c] = " . var_export($got, true) . ", want " . var_export($want, true) . "\n");
            exit(16);
        }
    }
}

$two = $reader->openSheet('Second')->getSheetData();
$expectTwo = [
    ['Item', 'Count'],
    ['foo', 7],
    ['bar', 8],
];
if (count($two) !== count($expectTwo)) {
    fwrite(STDERR, 'Second row count: ' . var_export($two, true) . "\n");
    exit(17);
}
foreach ($expectTwo as $r => $row) {
    foreach ($row as $c => $want) {
        $got = $two[$r][$c] ?? null;
        if (is_int($want)) {
            if (!is_numeric($got) || (int) $got !== $want) {
                fwrite(STDERR, "Second[$r][$c] = " . var_export($got, true) . ", want $want\n");
                exit(18);
            }
        } elseif ($got !== $want) {
            fwrite(STDERR, "Second[$r][$c] = " . var_export($got, true) . ", want " . var_export($want, true) . "\n");
            exit(19);
        }
    }
}

@unlink($path);
echo "xlswriter smoke ok (version " . xlswriter_get_version() . ")\n";
