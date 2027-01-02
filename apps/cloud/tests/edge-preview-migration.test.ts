import { readMigrationSql } from "@pontia/cloud-db/migrations";
import { migrateSqlite } from "./sqlite-migrations";
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("removing preview labels disables only label-based previews", () => {
  using db = new Database(":memory:");
  const migration = "20270102121226_remove_edge_preview_label";
  migrateSqlite(db, migration);
  db.exec("INSERT INTO users(id) VALUES ('owner')");
  const insert =
    db.prepare(`INSERT INTO edges (id,user_id,name,tunnel_url,service_credential_hash,preview_label,preview_base_hostname,preview_enabled)
    VALUES (?1,'owner','Edge',?2,'hash',?3,?4,1)`);
  insert.run("1", "wss://one.edge.pontia.dev/tunnel", "one", null);
  insert.run("2", "wss://two.edge.pontia.dev/tunnel", "two", "two.pontia.run");
  insert.run("3", "wss://cf.edge.pontia.dev/tunnel", null, "pontia.run");
  db.exec(readMigrationSql(migration));
  expect(
    db.query("SELECT preview_enabled, preview_base_hostname FROM edges ORDER BY id").all(),
  ).toEqual([
    { preview_enabled: 0, preview_base_hostname: null },
    { preview_enabled: 1, preview_base_hostname: "two.pontia.run" },
    { preview_enabled: 1, preview_base_hostname: "pontia.run" },
  ]);
  expect(
    db.query("SELECT name FROM pragma_table_info('edges') WHERE name='preview_label'").get(),
  ).toBeNull();
  expect(
    db
      .query("SELECT name FROM pragma_index_list('edges') WHERE name='idx_edges_preview_label'")
      .get(),
  ).toBeNull();
});
