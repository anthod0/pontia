#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

SQLX_PREPARE_DIR="$(mktemp -d /tmp/pontia-sqlx-prepare.XXXXXX)"
SQLX_PREPARE_DB="$SQLX_PREPARE_DIR/prepare.db"

cleanup() {
  rm -f "$SQLX_PREPARE_DB" "$SQLX_PREPARE_DB-shm" "$SQLX_PREPARE_DB-wal"
  rmdir "$SQLX_PREPARE_DIR"
}
trap cleanup EXIT

for migration_file in crates/pontia-storage-sqlite/migrations/*.sql; do
  commands=(-cmd ".dbconfig defensive off")
  if [[ "$migration_file" == */0142_bot_message_threads.sql ]]; then
    # The Rust migration hook creates this table. The prepare database has no messages to backfill.
    commands+=(-cmd "CREATE TEMP TABLE _thread_backfill(id TEXT PRIMARY KEY NOT NULL, thread_id TEXT NOT NULL);")
  fi
  sqlite3 "${commands[@]}" "$SQLX_PREPARE_DB" < "$migration_file"
done

DATABASE_URL="sqlite://$SQLX_PREPARE_DB" \
  cargo sqlx prepare --workspace "$@" -- --all-targets --all-features
