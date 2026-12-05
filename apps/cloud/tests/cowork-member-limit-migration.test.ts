import { readMigrationSql } from "@pontia/cloud-db/migrations";
import { insertTeam, migrateSqlite } from "./sqlite-migrations";
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("existing and new teams inherit the default until their limit is set", () => {
  using db = new Database(":memory:");
  const migration = "20261203152507_cowork_member_limit";
  migrateSqlite(db, migration);
  db.exec("INSERT INTO users(id) VALUES ('owner')");
  insertTeam(db, "1");
  db.exec(readMigrationSql(migration));
  insertTeam(db, "2");
  const limits = db.query<{ max_members: number | null }, []>(
    "SELECT max_members FROM teams ORDER BY id",
  );
  expect(limits.all().map((row) => row.max_members)).toEqual([null, null]);
  db.exec("UPDATE teams SET max_members=30 WHERE id=1");
  expect(limits.all().map((row) => row.max_members)).toEqual([30, null]);
});
