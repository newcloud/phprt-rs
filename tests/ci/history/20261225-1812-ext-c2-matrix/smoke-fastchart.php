<?php
if (!extension_loaded('fastchart')) {
    fwrite(STDERR, "fastchart missing\n");
    exit(1);
}

$mode = isset($argv[1]) ? $argv[1] : 'default';
$chart = (new FastChart\LineChart(320, 180))
    ->setTitle('matrix')
    ->setSeries([['data' => [1, 2, 3, 4]]])
    ->setCategoryLabels(['a', 'b', 'c', 'd']);
$svg = $chart->renderSvg();
if (!is_string($svg) || strpos($svg, '<svg') === false) {
    fwrite(STDERR, "fastchart svg failed\n");
    exit(2);
}

if ($mode === 'default') {
    foreach (['renderPng', 'renderJpeg', 'renderWebp'] as $fn) {
        try {
            $chart->$fn();
            fwrite(STDERR, "$fn unexpectedly succeeded\n");
            exit(3);
        } catch (\Error $e) {
            // 默认关闭 PNG/JPEG/WebP feature 时，上游应报未编译进编码器。
        }
    }
    echo "fastchart smoke ok (svg only)\n";
} elseif ($mode === 'features') {
    $png = $chart->renderPng();
    if (substr(bin2hex($png), 0, 8) !== '89504e47') {
        fwrite(STDERR, "png signature failed\n");
        exit(4);
    }
    $jpg = $chart->renderJpeg();
    if (substr(bin2hex($jpg), 0, 4) !== 'ffd8') {
        fwrite(STDERR, "jpeg signature failed\n");
        exit(5);
    }
    $webp = $chart->renderWebp();
    if (substr($webp, 0, 4) !== 'RIFF' || substr($webp, 8, 4) !== 'WEBP') {
        fwrite(STDERR, "webp signature failed\n");
        exit(6);
    }
    echo "fastchart smoke ok (png jpeg webp)\n";
} else {
    fwrite(STDERR, "unknown mode: $mode\n");
    exit(7);
}
