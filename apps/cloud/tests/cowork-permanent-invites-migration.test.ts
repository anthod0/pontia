import { readMigrationSql } from "@pontia/cloud-db/migrations";
import { insertTeam, migrateSqlite } from "./sqlite-migrations";
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("permanent invitations require explicit opt-in for existing and new teams", () => {
  using db = new Database(":memory:");
  const migration = "20261203154728_cowork_permanent_invites";
  migrateSqlite(db, migration);
  db.exec("INSERT INTO users(id) VALUES ('owner')");
  insertTeam(db, "1");
  db.exec(readMigrationSql(migration));
  insertTeam(db, "2");
  const flags = db.query("SELECT allow_permanent_invites FROM teams ORDER BY id");
  expect(flags.values()).toEqual([[0], [0]]);
  db.exec("UPDATE teams SET allow_permanent_invites=1 WHERE id=1");
  expect(flags.values()).toEqual([[1], [0]]);
  expect(() => db.exec("UPDATE teams SET allow_permanent_invites=NULL")).toThrow();
});
