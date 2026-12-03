import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("existing and new teams inherit the default until their limit is set", async () => {
  using db = new Database(":memory:");
  db.exec("CREATE TABLE teams (id INTEGER PRIMARY KEY); INSERT INTO teams VALUES (1)");
  db.exec(
    await Bun.file(
      new URL("../migrations/20261203152507_cowork_member_limit/migration.sql", import.meta.url),
    ).text(),
  );
  db.exec("INSERT INTO teams (id) VALUES (2)");
  const limits = db.query<{ max_members: number | null }, []>(
    "SELECT max_members FROM teams ORDER BY id",
  );
  expect(limits.all().map((row) => row.max_members)).toEqual([null, null]);
  db.exec("UPDATE teams SET max_members=30 WHERE id=1");
  expect(limits.all().map((row) => row.max_members)).toEqual([30, null]);
});
