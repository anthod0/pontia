import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { sha256Base64url } from "@pontia/cloud-auth";
import { provisionRelay } from "../../../scripts/provision-relay";
import { parseEdgeCredential } from "../src/lib/server/remote-access/resources";
import { migrateSqlite } from "./sqlite-migrations";

const owner = Bun.randomUUIDv7();

function client(db: Database) {
  return {
    async execute(sql: string) {
      return { success: true as const, results: db.query(sql).all() };
    },
  };
}

test("provision a private relay once and preserve its credential and later promotion", async () => {
  using db = new Database(":memory:");
  migrateSqlite(db);
  db.run("INSERT INTO users(id) VALUES (?)", [owner]);
  db.run("INSERT INTO accounts(id,user_id,provider,provider_subject) VALUES ('a',?,'github','1')", [
    owner,
  ]);
  const d1 = client(db);
  const { id, credential } = await provisionRelay(owner, "", d1);
  const parsed = parseEdgeCredential(credential!);
  expect(parsed?.edgeId).toBe(id);
  const edge = {
    id,
    user_id: owner,
    access_scope: "private",
    tunnel_url: "wss://cf.edge.pontia.dev/tunnel",
    service_credential_hash: await sha256Base64url(parsed!.secret),
    preview_enabled: 1,
    preview_label: null,
    preview_base_hostname: "pontia.run",
  };
  const rows = db.query(`SELECT ${Object.keys(edge).join(",")} FROM edges`);
  expect(rows.all()).toEqual([edge]);
  db.exec("UPDATE edges SET access_scope = 'public'");
  expect(await provisionRelay(owner, "", d1)).toEqual({ id, credential: null });
  expect(rows.all()).toEqual([{ ...edge, access_scope: "public" }]);
  await expect(provisionRelay(Bun.randomUUIDv7(), "", d1)).rejects.toThrow("registration");
});

test("require a login account outside the legacy DNS owners", async () => {
  using db = new Database(":memory:");
  migrateSqlite(db);
  db.run("INSERT INTO users(id) VALUES (?)", [owner]);
  const d1 = client(db);
  await expect(provisionRelay(owner, `other, ${owner}`, d1)).rejects.toThrow("LEGACY");
  await expect(provisionRelay(owner, "", d1)).rejects.toThrow("login");
  expect(db.query("SELECT * FROM edges").all()).toEqual([]);
});
