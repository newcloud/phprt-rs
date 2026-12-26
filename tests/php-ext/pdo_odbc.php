<?php
// pdo_odbc 烟测：对每个 ODBC 连接串做建表 / 写入 / 预编译绑定 / 多种取行方式 / 事务 / 异常。
// 用法：php pdo_odbc.php <odbc 后 DSN> [<...> ...]
if ($argc < 2) {
    fwrite(STDERR, "usage: php pdo_odbc.php <dsn>...\n");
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

$check(in_array("odbc", PDO::getAvailableDrivers(), true), "driver registered");
foreach (array_slice($argv, 1) as $dsn) {
    echo "DSN $dsn\n";
    try {
        $pdo = new PDO("odbc:" . $dsn, $user, $pass, [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
        $check(true, "connect");
    } catch (Throwable $e) {
        $check(false, "connect: " . $e->getMessage());
        continue;
    }

    $pdo->exec("DROP TABLE IF EXISTS pdo_odbc_smoke");
    $pdo->exec("CREATE TABLE pdo_odbc_smoke (id INTEGER, name VARCHAR(64), val INTEGER)");
    $check(true, "create table");
    $n = $pdo->exec("INSERT INTO pdo_odbc_smoke VALUES (1, 'alpha', 10)");
    $check($n === 1, "exec insert count");

    $stmt = $pdo->prepare("INSERT INTO pdo_odbc_smoke (id, name, val) VALUES (?, ?, ?)");
    $check($stmt->execute([2, "beta", 20]), "execute params");
    $stmt = $pdo->prepare("UPDATE pdo_odbc_smoke SET val = :val WHERE id = :id");
    $check($stmt->execute(["val" => 15, "id" => 1]), "bind named");

    $rows = $pdo->query("SELECT id, name, val FROM pdo_odbc_smoke ORDER BY id")->fetchAll(PDO::FETCH_ASSOC);
    $check(count($rows) === 2 && (int)$rows[0]["id"] === 1 && $rows[0]["name"] === "alpha" && (int)$rows[0]["val"] === 15, "fetchAll assoc");
    $rows = $pdo->query("SELECT id, name FROM pdo_odbc_smoke ORDER BY id")->fetchAll(PDO::FETCH_OBJ);
    $check(count($rows) === 2 && (int)$rows[1]->id === 2 && $rows[1]->name === "beta", "fetchAll obj");
    $rows = $pdo->query("SELECT id, name FROM pdo_odbc_smoke ORDER BY id")->fetchAll(PDO::FETCH_NUM);
    $check(count($rows) === 2 && (int)$rows[0][0] === 1 && $rows[0][1] === "alpha", "fetchAll num");

    $stmt = $pdo->prepare("SELECT name FROM pdo_odbc_smoke WHERE id = ?");
    $check($stmt->execute([1]) && $stmt->fetchColumn() === "alpha", "prepare select");
    $stmt = $pdo->prepare("DELETE FROM pdo_odbc_smoke WHERE id = ?");
    $check($stmt->execute([2]) && $stmt->rowCount() === 1, "delete row");
    $check((int)$pdo->query("SELECT COUNT(*) FROM pdo_odbc_smoke")->fetchColumn() === 1, "count after delete");

    $pdo->beginTransaction();
    $pdo->exec("INSERT INTO pdo_odbc_smoke VALUES (3, 'rollback', 30)");
    $pdo->rollBack();
    $check((int)$pdo->query("SELECT COUNT(*) FROM pdo_odbc_smoke WHERE id = 3")->fetchColumn() === 0, "rollback");
    $pdo->beginTransaction();
    $pdo->exec("INSERT INTO pdo_odbc_smoke VALUES (4, 'commit', 40)");
    $pdo->commit();
    $check((int)$pdo->query("SELECT COUNT(*) FROM pdo_odbc_smoke WHERE id = 4")->fetchColumn() === 1, "commit");

    try {
        $pdo->query("SELECT * FROM pdo_odbc_missing_table");
        $check(false, "missing table exception");
    } catch (PDOException $e) {
        $check($e->getCode() !== "" && $pdo->errorInfo()[0] !== "00000", "missing table exception");
    }

    $pdo->exec("DROP TABLE IF EXISTS pdo_odbc_smoke");
    $check(true, "drop table");
    $pdo = null;
}
exit($fail ? 1 : 0);
