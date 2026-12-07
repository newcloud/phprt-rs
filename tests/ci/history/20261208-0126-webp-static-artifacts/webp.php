<?php
// webp 功能测试：写 → 读 → 像素/透明度校验 → 有损/无损 → 字符串读取
$dir = '/tmp/opencode/webp-test';
@mkdir($dir, 0777, true);

function fail(string $msg): never {
    fwrite(STDERR, "FAIL: $msg\n");
    exit(1);
}
function ok(string $msg): void {
    echo "ok  $msg\n";
}

// 1. 画一张带 alpha 的图
$w = 64;
$h = 48;
$im = imagecreatetruecolor($w, $h);
imagealphablending($im, false);
imagesavealpha($im, true);
$transparent = imagecolorallocatealpha($im, 0, 0, 0, 127);
imagefilledrectangle($im, 0, 0, $w - 1, $h - 1, $transparent);
$red = imagecolorallocatealpha($im, 255, 0, 0, 0);
imagefilledrectangle($im, 8, 8, 31, 39, $red);
$blue = imagecolorallocate($im, 0, 0, 255);
imagefilledrectangle($im, 32, 8, 55, 39, $blue);
ok("画图 {$w}x{$h}");

// 2. 无损写盘
$lossless = "$dir/test-lossless.webp";
if (!imagewebp($im, $lossless, IMG_WEBP_LOSSLESS)) {
    fail("imagewebp 无损写失败");
}
$size = filesize($lossless);
if ($size < 20) {
    fail("无损 webp 太小: $size");
}
ok("无损写入 " . basename($lossless) . " ({$size} 字节)");

// 3. 读回并校验尺寸 / 像素 / alpha
$back = imagecreatefromwebp($lossless);
if ($back === false) {
    fail("imagecreatefromwebp 读不了无损文件");
}
if (imagesx($back) !== $w || imagesy($back) !== $h) {
    fail("读回尺寸不对: " . imagesx($back) . "x" . imagesy($back));
}
$c = imagecolorat($back, 16, 16);
if ((($c >> 16) & 0xFF) !== 255 || (($c >> 8) & 0xFF) !== 0 || ($c & 0xFF) !== 0) {
    fail("红色块像素不对: " . dechex($c));
}
if ((($c >> 24) & 0x7F) !== 0) {
    fail("红色块不该透明");
}
$c = imagecolorat($back, 48, 16);
if ((($c >> 16) & 0xFF) !== 0 || ($c & 0xFF) !== 255) {
    fail("蓝色块像素不对: " . dechex($c));
}
$c = imagecolorat($back, 2, 2);
if ((($c >> 24) & 0x7F) !== 127) {
    fail("透明区域 alpha 不对: " . dechex($c));
}
ok("读回尺寸、RGB、alpha 都对");

// 4. 有损写 + 读
$lossy = "$dir/test-lossy.webp";
if (!imagewebp($im, $lossy, 80)) {
    fail("imagewebp 有损写失败");
}
$back2 = imagecreatefromwebp($lossy);
if ($back2 === false) {
    fail("imagecreatefromwebp 读不了有损文件");
}
$c = imagecolorat($back2, 16, 16);
$r = ($c >> 16) & 0xFF;
$g = ($c >> 8) & 0xFF;
$b = $c & 0xFF;
if (abs($r - 255) > 24 || $g > 24 || $b > 24) {
    fail("有损读回红色偏差过大: $r,$g,$b");
}
ok("有损 q=80 写入并读回，红色 {$r},{$g},{$b}，大小 " . filesize($lossy) . " 字节");

// 5. 从内存字符串读
$raw = file_get_contents($lossless);
$fromString = imagecreatefromstring($raw);
if ($fromString === false || imagesx($fromString) !== $w) {
    fail("imagecreatefromstring 读 webp 失败");
}
ok("imagecreatefromstring 读 webp");

// 6. 格式识别
$info = getimagesizefromstring($raw);
if ($info === false || $info[2] !== IMAGETYPE_WEBP) {
    fail("getimagesize 识别格式不对: " . var_export($info[2] ?? null, true));
}
ok("getimagesizefromstring 识别为 IMAGETYPE_WEBP (" . $info[2] . ")，{$info[0]}x{$info[1]}");

// 7. 与其他格式互转（webp → png → webp）
$png = "$dir/roundtrip.png";
imagepng($back, $png);
$fromPng = imagecreatefrompng($png);
$webp2 = "$dir/roundtrip.webp";
if (!imagewebp($fromPng, $webp2, 90)) {
    fail("png 转 webp 失败");
}
$back3 = imagecreatefromwebp($webp2);
if ($back3 === false || imagesx($back3) !== $w) {
    fail("png→webp→gd 失败");
}
ok("webp → png → webp 往返");

// 8. 缩略图（imagecopyresampled）+ webp
$thumb = imagecreatetruecolor(32, 24);
imagealphablending($thumb, false);
imagesavealpha($thumb, true);
imagefilledrectangle($thumb, 0, 0, 31, 23, $transparent);
imagecopyresampled($thumb, $back, 0, 0, 0, 0, 32, 24, $w, $h);
$tfile = "$dir/thumb.webp";
if (!imagewebp($thumb, $tfile, IMG_WEBP_LOSSLESS)) {
    fail("缩略图写 webp 失败");
}
$tback = imagecreatefromwebp($tfile);
if ($tback === false || imagesx($tback) !== 32) {
    fail("缩略图读回失败");
}
ok("缩放 32x24 后写读 webp");

echo "ALL OK\n";
echo "文件: ";
echo implode(' ', array_map(fn($f) => basename($f) . '(' . filesize($f) . ')', [$lossless, $lossy, $png, $webp2, $tfile]));
echo "\n";
