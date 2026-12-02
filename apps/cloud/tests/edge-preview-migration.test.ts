import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

test("migration assigns managed preview ownership and reserves it across tunnel changes", async () => {
  using db = new Database(":memory:");
  db.exec("CREATE TABLE edges (id INTEGER PRIMARY KEY, tunnel_url TEXT NOT NULL)");
  const insert = db.prepare("INSERT INTO edges (tunnel_url) VALUES (?)");
  for (const host of [
    "heady-cross.edge.pontia.dev:18443",
    "lone.edge.pontia.dev",
    "a.b.edge.pontia.dev",
    "outside.example.com",
    "n.edge.pontia.dev.example.com",
  ]) {
    insert.run(`wss://${host}/tunnel`);
  }
  const migration = new URL(
    "../migrations/20261202161649_edge_preview_label/migration.sql",
    import.meta.url,
  );
  db.exec(await Bun.file(migration).text());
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
      "INSERT INTO edges (tunnel_url, preview_label) VALUES ('wss://other.example.com/tunnel', 'heady-cross')",
    ),
  ).toThrow("UNIQUE");
});
