<?php
// timezonedb 烟测：扩展加载、版本确实替换到 2026.6、DateTimeZone / date 行为正常。

declare(strict_types=1);

function tzdb_check(bool $ok, string $message): void
{
    if (!$ok) {
        fwrite(STDERR, "FAIL: {$message}\n");
        exit(1);
    }
}

tzdb_check(extension_loaded('timezonedb'), 'timezonedb extension not loaded');
tzdb_check(phpversion('timezonedb') === '2026.6', 'extension version is 2026.6');
tzdb_check(function_exists('timezone_version_get'), 'timezone_version_get exists');
tzdb_check(timezone_version_get() === '2026.6', 'active timezone database version is 2026.6');

$ids = DateTimeZone::listIdentifiers(DateTimeZone::ALL);
tzdb_check(is_array($ids) && count($ids) >= 400, 'timezone identifiers list');
tzdb_check(in_array('UTC', $ids, true) && in_array('Asia/Shanghai', $ids, true), 'known zones present');
tzdb_check(in_array('Europe/Kyiv', $ids, true), 'renamed zone Europe/Kyiv present');

$utc = new DateTimeZone('UTC');
tzdb_check($utc->getOffset(new DateTime('2020-01-01 00:00:00 UTC')) === 0, 'UTC offset');
$shanghai = new DateTimeZone('Asia/Shanghai');
$winter = new DateTime('2020-01-01 00:00:00', $shanghai);
tzdb_check($winter->getOffset() === 28800 && $winter->format('P') === '+08:00', 'Asia/Shanghai +08:00');

tzdb_check(strtotime('2020-01-01 00:00:00 UTC') === 1577836800, 'strtotime UTC');
tzdb_check(date_default_timezone_set('UTC'), 'set default timezone UTC');
tzdb_check(date('Y-m-d', 1577836800) === '2020-01-01', 'date UTC');
tzdb_check(is_array(timezone_abbreviations_list()) && timezone_abbreviations_list() !== [], 'abbreviations list');

echo "timezonedb smoke ok\n";
