import { readMigrationSql } from "@pontia/cloud-db/migrations";
import { insertTeam, migrateSqlite } from "./sqlite-migrations";
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("existing teams and inbox entries inherit empty storage settings", () => {
  using db = new Database(":memory:");
  const migration = "20261204093853_cowork_file_storage";
  migrateSqlite(db, migration);
  db.exec("INSERT INTO users(id) VALUES ('owner')");
  insertTeam(db, "1");
  db.exec(`INSERT INTO cowork_inbox_index (
    request_id,owner_user_id,team_id,status,channel_id,channel_name,source_message_id,sender_user_id,
    sender_display_name,sender_role,target_team_bot_id,target_device_id,target_local_bot_id,target_bot_name,
    snapshot_body,latest_body,latest_message_version,is_self_trigger,source_edited,expires_at,created_at,updated_at,sync_seq
  ) VALUES ('request','owner','1','pending','ch','General','msg','owner','Owner','owner','bot','device','local','Bot',
    'Body','Body',1,0,0,'2027-01-01','2026-01-01','2026-01-01',1)`);
  db.exec(readMigrationSql(migration));
  expect(db.query("SELECT storage_quota_bytes FROM teams").get()).toEqual({
    storage_quota_bytes: null,
  });
  expect(
    db.query("SELECT attachment_count, attachments_json FROM cowork_inbox_index").get(),
  ).toEqual({ attachment_count: 0, attachments_json: "[]" });
  expect(() => db.exec("UPDATE cowork_inbox_index SET attachments_json = 'invalid'")).toThrow();
});
