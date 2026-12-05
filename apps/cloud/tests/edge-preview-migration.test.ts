import { readMigrationSql } from "@pontia/cloud-db/migrations";
import { migrateSqlite } from "./sqlite-migrations";
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("migration assigns managed preview ownership and reserves it across tunnel changes", () => {
  using db = new Database(":memory:");
  const migration = "20261202161649_edge_preview_label";
  migrateSqlite(db, migration);
  db.exec("INSERT INTO users(id) VALUES ('owner')");
  const insert = db.prepare(`INSERT INTO edges (id,user_id,name,tunnel_url,service_credential_hash)
    VALUES (?1,'owner','Edge',?2,'hash')`);
  let id = 0;
  for (const host of [
    "heady-cross.edge.pontia.dev:18443",
    "lone.edge.pontia.dev",
    "a.b.edge.pontia.dev",
    "outside.example.com",
    "n.edge.pontia.dev.example.com",
  ]) {
    insert.run(String(++id), `wss://${host}/tunnel`);
  }
  db.exec(readMigrationSql(migration));
  const labels = db
    .query<{ preview_label: string | null }, []>("SELECT preview_label FROM edges ORDER BY id")
    .all();
  expect(labels.map((row) => row.preview_label)).toEqual(["heady-cross", "lone", null, null, null]);
  db.exec("UPDATE edges SET tunnel_url = 'wss://cn-north-2.pontia.cn:18443/tunnel' WHERE id = 1");
  expect(db.query("SELECT preview_label FROM edges WHERE id = 1").get()).toEqual({
    preview_label: "heady-cross",
  });
  expect(() =>
    db.exec(
      "INSERT INTO edges (id,user_id,name,tunnel_url,service_credential_hash,preview_label) VALUES ('other','owner','Edge','wss://other.example.com/tunnel','hash','heady-cross')",
    ),
  ).toThrow("UNIQUE");
});
