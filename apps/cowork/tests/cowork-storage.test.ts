import { applyD1Migrations } from "@pontia/cloud-db/migrations";
import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import { mkdtempDisposable } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Miniflare } from "miniflare";
import { cleanupCoworkStorage } from "../src/cowork-storage";

const root = await mkdtempDisposable(join(tmpdir(), "pontia-storage-"));
const runtime = new Miniflare({
  resourcePersistencePath: join(root.path, "storage"),
  resourceTmpPath: join(root.path, "tmp"),
  workers: [
    {
      config: {
        name: "cleanup-test",
        compatibilityDate: "2026-08-11",
        manifest: {
          mainModule: "index.js",
          modulesRoot: root.path,
          modules: { "index.js": { type: "esm", contents: "export default {}" } },
        },
        env: {
          DB: { type: "d1", id: "db" },
          COWORK_FILES: { type: "r2", name: "files" },
          PUBLIC_FILES: { type: "r2", name: "public" },
        },
      },
    },
  ],
});
let db: D1Database;
let bucket: R2Bucket;
let avatars: R2Bucket;
const now = new Date("2099-01-01T10:00:00Z");
const old = "2000-01-01T00:00:00.000Z";

beforeAll(async () => {
  db = (await runtime.getD1Database("DB")) as unknown as D1Database;
  bucket = (await runtime.getR2Bucket("COWORK_FILES")) as unknown as R2Bucket;
  avatars = (await runtime.getR2Bucket("PUBLIC_FILES")) as unknown as R2Bucket;
  await applyD1Migrations(db);
});
beforeEach(async () => {
  await db.prepare("DELETE FROM cowork_storage_cleanup_queue").run();
});

afterAll(async () => {
  try {
    await runtime.dispose();
  } finally {
    await root.remove();
  }
});

function enqueue(team: string, name: string, createdAt: string) {
  const path = `teams/${team}/files/${name}`;
  return db
    .prepare(`INSERT INTO cowork_storage_cleanup_queue
    (id, team_id, target_kind, target_path, created_at, next_retry_at) VALUES (?, ?, ?, ?, ?, ?)`)
    .bind(path, team, name ? "key" : "prefix", path, createdAt, createdAt)
    .run();
}

test("key retries remove old objects and retire missing or reuploaded keys", async () => {
  const prefix = "teams/objects/files/";
  await bucket.put(prefix + "old", "old");
  await bucket.put(prefix + "new", "new");
  await enqueue("objects", "old", now.toISOString());
  await enqueue("objects", "missing", old);
  await enqueue("objects", "new", old);
  await cleanupCoworkStorage(now, { DB: db, PUBLIC_FILES: avatars, COWORK_FILES: bucket });
  expect(await bucket.head(prefix + "old")).toBeNull();
  expect(await bucket.head(prefix + "new")).not.toBeNull();
  expect(
    await db
      .prepare("SELECT id FROM cowork_storage_cleanup_queue WHERE team_id = 'objects'")
      .first(),
  ).toBeNull();
});

test("only deleted teams past their one-hour grace period have their prefix cleared", async () => {
  await db.prepare("INSERT INTO users(id) VALUES ('owner')").run();
  await db
    .prepare(`INSERT INTO teams(id, owner_user_id, slug, name, do_object_id, status, sync_seq)
    VALUES ('active','owner','active','Active','object','active',0)`)
    .run();
  for (const team of ["deleted", "recent", "active"]) {
    await bucket.put(`teams/${team}/files/a`, "a");
    await enqueue(team, "", team === "recent" ? "2099-01-01T09:00:00.000Z" : old);
  }
  await cleanupCoworkStorage(now, { DB: db, PUBLIC_FILES: avatars, COWORK_FILES: bucket });
  expect(await bucket.head("teams/deleted/files/a")).toBeNull();
  for (const team of ["recent", "active"])
    expect(await bucket.head(`teams/${team}/files/a`)).not.toBeNull();
  expect(
    (
      await db
        .prepare(
          "SELECT team_id FROM cowork_storage_cleanup_queue WHERE target_kind = 'prefix' ORDER BY team_id",
        )
        .all()
    ).results,
  ).toEqual([{ team_id: "active" }, { team_id: "recent" }]);
});

test("failed deletes back off exponentially and recover on a later run", async () => {
  const path = "teams/retry/files/object";
  await bucket.put(path, "old");
  await enqueue("retry", "object", now.toISOString());
  const failing = {
    list: bucket.list.bind(bucket),
    head: (key: string) => bucket.head(key),
    delete: async () => {
      throw new Error("R2 unavailable");
    },
  };
  const row = db
    .prepare(
      "SELECT attempts, next_retry_at, last_error FROM cowork_storage_cleanup_queue WHERE id = ?",
    )
    .bind(path);
  for (const [offset, attempts, next] of [
    [0, 1, 11],
    [0, 1, 11],
    [1, 2, 13],
  ] as const) {
    await cleanupCoworkStorage(new Date(now.getTime() + offset * 3600000), {
      DB: db,
      PUBLIC_FILES: avatars,
      COWORK_FILES: failing,
    });
    expect(
      await row.first<{ attempts: number; next_retry_at: string; last_error: string }>(),
    ).toEqual({
      attempts,
      next_retry_at: `2099-01-01T${next}:00:00.000Z`,
      last_error: "R2 unavailable",
    });
  }
  await cleanupCoworkStorage(new Date("2099-01-01T13:00:00Z"), {
    DB: db,
    PUBLIC_FILES: avatars,
    COWORK_FILES: bucket,
  });
  expect(await row.first()).toBeNull();
  expect(await bucket.head(path)).toBeNull();
});

test("key and prefix backlogs each receive their own hourly allowance", async () => {
  for (let i = 0; i < 51; i++) await enqueue("keys", String(i).padStart(2, "0"), old);
  for (let i = 0; i < 6; i++) await enqueue("prefix-" + i, "", old);

  await cleanupCoworkStorage(now, { DB: db, PUBLIC_FILES: avatars, COWORK_FILES: bucket });
  const remaining = db.prepare("SELECT id FROM cowork_storage_cleanup_queue ORDER BY id");
  expect((await remaining.all()).results).toEqual([
    { id: "teams/keys/files/50" },
    { id: "teams/prefix-5/files/" },
  ]);
});

test("a partial prefix and untouched prefixes resume after the shared page allowance resets", async () => {
  for (const [team, count] of [
    ["a-pages", 3],
    ["b-pages", 6],
    ["c-pages", 1],
  ] as const) {
    await enqueue(team, "", old);
    for (let i = 0; i < count; i++) await bucket.put(`teams/${team}/files/${i}`, "x");
  }
  const limits: (number | undefined)[] = [];
  const smallPages = {
    head: bucket.head.bind(bucket),
    delete: bucket.delete.bind(bucket),
    list(options?: R2ListOptions) {
      limits.push(options?.limit);
      return bucket.list({ ...options, limit: 1 });
    },
  };
  const remaining = db.prepare(
    "SELECT team_id, attempts FROM cowork_storage_cleanup_queue ORDER BY team_id",
  );
  await cleanupCoworkStorage(now, { DB: db, PUBLIC_FILES: avatars, COWORK_FILES: smallPages });
  expect(limits).toEqual(Array(8).fill(250));
  expect((await remaining.all()).results).toEqual([
    { team_id: "b-pages", attempts: 0 },
    { team_id: "c-pages", attempts: 0 },
  ]);
  expect((await bucket.list({ prefix: "teams/b-pages/files/" })).objects.map((o) => o.key)).toEqual(
    ["teams/b-pages/files/5"],
  );
  await cleanupCoworkStorage(new Date(now.getTime() + 3600000), {
    DB: db,
    PUBLIC_FILES: avatars,
    COWORK_FILES: smallPages,
  });
  expect((await remaining.all()).results).toEqual([]);
  expect(await bucket.head("teams/b-pages/files/5")).toBeNull();
  expect(await bucket.head("teams/c-pages/files/0")).toBeNull();
});

test("avatar keys and deleted team prefixes are cleaned only in PUBLIC_FILES", async () => {
  for (const [kind, path] of [
    ["key", "cowork/team-avatars/old/avatar.png"],
    ["prefix", "cowork/team-avatars/old/"],
  ] as const) {
    const key = kind === "prefix" ? path + "orphan.png" : path;
    await avatars.put(key, "remove");
    await bucket.put(key, "keep");
    await db
      .prepare(
        "INSERT INTO cowork_storage_cleanup_queue(id,team_id,target_kind,target_path,created_at) VALUES(?,'old',?,?,?)",
      )
      .bind(path, kind, path, kind === "key" ? now.toISOString() : old)
      .run();
    await cleanupCoworkStorage(now, { DB: db, COWORK_FILES: bucket, PUBLIC_FILES: avatars });
    expect(await avatars.head(key)).toBeNull();
    expect(await bucket.head(key)).not.toBeNull();
  }
});
