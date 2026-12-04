import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("existing teams and inbox entries inherit empty storage settings", async () => {
  using db = new Database(":memory:");
  db.exec("CREATE TABLE teams (id TEXT PRIMARY KEY); INSERT INTO teams VALUES ('team')");
  db.exec(
    "CREATE TABLE cowork_inbox_index (id TEXT PRIMARY KEY); INSERT INTO cowork_inbox_index VALUES ('request')",
  );
  db.exec(
    await Bun.file(
      new URL("../migrations/20261204093853_cowork_file_storage/migration.sql", import.meta.url),
    ).text(),
  );
  expect(db.query("SELECT storage_quota_bytes FROM teams").get()).toEqual({
    storage_quota_bytes: null,
  });
  expect(
    db.query("SELECT attachment_count, attachments_json FROM cowork_inbox_index").get(),
  ).toEqual({ attachment_count: 0, attachments_json: "[]" });
  expect(() => db.exec("UPDATE cowork_inbox_index SET attachments_json = 'invalid'")).toThrow();
});
