import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("permanent invitations require explicit opt-in for existing and new teams", async () => {
  using db = new Database(":memory:");
  db.exec("CREATE TABLE teams (id INTEGER PRIMARY KEY); INSERT INTO teams VALUES (1)");
  db.exec(
    await Bun.file(
      new URL(
        "../migrations/20261203154728_cowork_permanent_invites/migration.sql",
        import.meta.url,
      ),
    ).text(),
  );
  db.exec("INSERT INTO teams (id) VALUES (2)");
  const flags = db.query("SELECT allow_permanent_invites FROM teams ORDER BY id");
  expect(flags.values()).toEqual([[0], [0]]);
  db.exec("UPDATE teams SET allow_permanent_invites=1 WHERE id=1");
  expect(flags.values()).toEqual([[1], [0]]);
  expect(() => db.exec("UPDATE teams SET allow_permanent_invites=NULL")).toThrow();
});
