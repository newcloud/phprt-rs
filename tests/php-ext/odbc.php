<?php
// odbc 烟测：对每个 DSN 做建表 / 写入 / 查询 / 预编译参数 / 取行方式 / 元数据 / 事务 / 错误路径。
// 用法：php odbc.php <dsn> [<dsn> ...]
if ($argc < 2) {
    fwrite(STDERR, "usage: php odbc.php <dsn>...\n");
    exit(2);
}
$fail = 0;
$check = function (bool $cond, string $name) use (&$fail) {
    echo ($cond ? "PASS" : "FAIL") . " $name\n";
    if (!$cond) {
        $fail++;
    }
};

$user = getenv("ODBC_SMOKE_USER");
if ($user === false || $user === "") {
    $user = "root";
}
$pass = getenv("ODBC_SMOKE_PASS");
if ($pass === false) {
    $pass = "";
}

foreach (array_slice($argv, 1) as $dsn) {
    echo "DSN $dsn\n";
    $conn = @odbc_connect($dsn, $user, $pass);
    if (!$conn) {
        $check(false, "connect: " . odbc_error() . " " . odbc_errormsg());
        continue;
    }
    $check(true, "connect");

    @odbc_exec($conn, "DROP TABLE IF EXISTS odbc_smoke");
    $res = odbc_exec($conn, "CREATE TABLE odbc_smoke (id INTEGER, name VARCHAR(64), val INTEGER)");
    $check($res !== false, "create table");

    $check(odbc_exec($conn, "INSERT INTO odbc_smoke VALUES (1, 'alpha', 10)") !== false, "insert literal");
    $stmt = odbc_prepare($conn, "INSERT INTO odbc_smoke (id, name, val) VALUES (?, ?, ?)");
    $check($stmt !== false, "prepare insert");
    $check($stmt !== false && odbc_execute($stmt, [2, "beta", 20]), "execute params");
    $check(odbc_exec($conn, "UPDATE odbc_smoke SET val = 15 WHERE id = 1") !== false, "update");
    $check(odbc_exec($conn, "DELETE FROM odbc_smoke WHERE id = 2") !== false, "delete");

    $res = odbc_exec($conn, "SELECT id, name, val FROM odbc_smoke ORDER BY id");
    $check($res !== false, "select");
    $check(odbc_num_fields($res) === 3, "num_fields");
    $check(strtolower(odbc_field_name($res, 1)) === "id", "field_name");
    $check(odbc_field_type($res, 2) !== "", "field_type");
    $row = odbc_fetch_array($res);
    $check(is_array($row) && (int)$row["id"] === 1 && $row["name"] === "alpha" && (int)$row["val"] === 15, "fetch_array");
    $check(odbc_fetch_row($res) === false, "fetch_row end");

    $res = odbc_exec($conn, "SELECT id, name, val FROM odbc_smoke");
    $obj = odbc_fetch_object($res);
    $check(is_object($obj) && (int)$obj->id === 1 && $obj->name === "alpha", "fetch_object");

    $res = odbc_exec($conn, "SELECT id, name FROM odbc_smoke");
    $into = [];
    $check(odbc_fetch_into($res, $into) === 2 && count($into) === 2 && (int)$into[0] === 1 && $into[1] === "alpha", "fetch_into");

    $stmt = odbc_prepare($conn, "SELECT name FROM odbc_smoke WHERE id = ?");
    $check($stmt !== false && odbc_execute($stmt, [1]), "prepare select");
    $check($stmt !== false && odbc_result($stmt, 1) === "alpha", "result");

    $check(odbc_autocommit($conn, false), "autocommit off");
    $check(odbc_exec($conn, "INSERT INTO odbc_smoke VALUES (3, 'rollback', 30)") !== false, "insert rollback row");
    $check(odbc_rollback($conn), "rollback");
    $res = odbc_exec($conn, "SELECT COUNT(*) AS n FROM odbc_smoke WHERE id = 3");
    $row = odbc_fetch_array($res);
    $check((int)$row["n"] === 0, "rollback removed row");
    $check(odbc_exec($conn, "INSERT INTO odbc_smoke VALUES (4, 'commit', 40)") !== false, "insert commit row");
    $check(odbc_commit($conn), "commit");
    $check(odbc_autocommit($conn, true), "autocommit on");
    $res = odbc_exec($conn, "SELECT COUNT(*) AS n FROM odbc_smoke WHERE id = 4");
    $row = odbc_fetch_array($res);
    $check((int)$row["n"] === 1, "commit kept row");

    $bad = @odbc_exec($conn, "SELECT * FROM odbc_smoke_missing_table");
    $check($bad === false && odbc_error($conn) !== "", "missing table error");
    $check(odbc_errormsg($conn) !== "", "error message");

    $check(odbc_exec($conn, "DROP TABLE odbc_smoke") !== false, "drop table");
    odbc_close($conn);
}
exit($fail ? 1 : 0);
