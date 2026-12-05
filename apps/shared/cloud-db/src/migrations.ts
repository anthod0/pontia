import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const migrationsDir = fileURLToPath(new URL("../migrations/", import.meta.url));

export function readMigrationSql(name: string) {
  return readFileSync(join(migrationsDir, name, "migration.sql"), "utf8");
}

export async function applyD1Migrations(db: D1Database) {
  for (const name of readdirSync(migrationsDir).sort()) {
    const statements = readMigrationSql(name).split("--> statement-breakpoint");
    await db.batch(statements.map((sql) => db.prepare(sql.trim())));
  }
}
