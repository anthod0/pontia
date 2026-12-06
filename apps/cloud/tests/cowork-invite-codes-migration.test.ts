import { readMigrationSql } from "@pontia/cloud-db/migrations";
import { insertTeam, migrateSqlite } from "./sqlite-migrations";
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("the invite route migration retires hashed routes and accepts plaintext codes", () => {
  using db = new Database(":memory:");
  const migration = "20261206000000_cowork_invite_codes";
  migrateSqlite(db, migration);
  db.exec("INSERT INTO users(id) VALUES ('owner')");
  insertTeam(db, "1");
  db.exec(
    "INSERT INTO team_invite_routes(code_hash,team_id,invite_id) VALUES('old-hash','1','link')",
  );
  db.exec(readMigrationSql(migration));
  expect(db.query("SELECT code FROM team_invite_routes").all()).toEqual([]);
  db.exec("INSERT INTO team_invite_routes(code,team_id,invite_id) VALUES('Ab_cd12345','1','link')");
  expect(db.query("SELECT code FROM team_invite_routes WHERE invite_id='link'").values()).toEqual([
    ["Ab_cd12345"],
  ]);
});
