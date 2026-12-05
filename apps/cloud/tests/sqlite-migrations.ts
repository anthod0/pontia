import type { Database } from "bun:sqlite";
import { readdirSync } from "node:fs";
import { migrationsDir, readMigrationSql } from "@pontia/cloud-db/migrations";

export function migrateSqlite(db: Database, before?: string) {
  for (const name of readdirSync(migrationsDir).sort()) {
    if (name === before) return;
    db.exec(readMigrationSql(name));
  }
  if (before) throw new Error(`Unknown migration ${before}`);
}

export function insertTeam(db: Database, id: string) {
  db.run(
    `INSERT INTO teams(id, owner_user_id, slug, name, do_object_id, status, sync_seq)
     VALUES (?1, 'owner', 'team-' || ?1, 'Team', ?1, 'active', 0)`,
    [id],
  );
}
