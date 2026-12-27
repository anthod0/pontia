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
