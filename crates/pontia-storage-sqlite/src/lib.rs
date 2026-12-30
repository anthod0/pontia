mod bot_message_threads;
pub mod models;
pub mod repositories;

use std::time::Duration;

use pontia_core::{Error, Result};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
};

pub async fn connect_sqlite(database_url: &str) -> Result<SqlitePool> {
    if sqlite_url_uses_tilde(database_url) {
        return Err(Error::InvalidConfig {
            key: "database_url",
            message: "tilde-prefixed SQLite paths are not supported".to_string(),
        });
    }

    let options = database_url
        .parse::<SqliteConnectOptions>()?
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(10));

    prepare_database_file(&options)?;
    Ok(SqlitePool::connect_with(options.create_if_missing(true)).await?)
}

pub async fn run_migrations(pool: &SqlitePool) -> Result<()> {
    use sqlx::migrate::Migrate;
    let mut conn = pool.acquire().await?;
    let all = sqlx::migrate!("./migrations");
    conn.ensure_migrations_table().await?;
    const MEMORY_CONTENT: i64 = 136;
    const MESSAGE_FTS: i64 = 138;
    const MESSAGE_THREADS: i64 = 142;
    const CUSTOM_MIGRATIONS: &[i64] =
        &[129, 130, 135, MEMORY_CONTENT, MESSAGE_FTS, MESSAGE_THREADS];
    let applied = conn.list_applied_migrations().await?;
    for migration in all
        .iter()
        .filter(|m| CUSTOM_MIGRATIONS.contains(&m.version))
    {
        if applied.iter().any(|m| m.version == migration.version) {
            continue;
        }
        let mut through = sqlx::migrate!("./migrations");
        through
            .migrations
            .to_mut()
            .retain(|m| m.version < migration.version);
        through.run(&mut *conn).await?;
        if matches!(migration.version, MEMORY_CONTENT | MESSAGE_FTS) {
            use sqlx::Acquire;
            let mut tx = conn.begin().await?;
            tx.apply(migration).await?;
            if migration.version == MEMORY_CONTENT {
                pontia_memory::fts::backfill(&mut tx).await?;
            } else {
                pontia_memory::fts::index_pending_messages(&mut tx).await?;
            }
            tx.commit().await?;
            continue;
        }
        // A cancelled migration must never return an unchecked connection to the pool.
        struct Restore<'a>(&'a mut sqlx::pool::PoolConnection<sqlx::Sqlite>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.close_on_drop()
            }
        }
        let guard = Restore(&mut conn);
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut **guard.0)
            .await?;
        let result = if migration.version == MESSAGE_THREADS {
            use sqlx::Acquire;
            let mut tx = guard.0.begin().await?;
            bot_message_threads::backfill(&mut tx).await?;
            tx.apply(migration).await?;
            tx.commit().await?;
            Ok(())
        } else {
            guard.0.apply(migration).await.map(|_| ())
        };
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut **guard.0)
            .await?;
        std::mem::forget(guard);
        result?;
    }
    all.run(&mut *conn).await?;
    Ok(())
}

fn sqlite_url_uses_tilde(database_url: &str) -> bool {
    database_url
        .strip_prefix("sqlite://")
        .is_some_and(|path| path == "~" || path.starts_with("~/"))
}

fn prepare_database_file(options: &SqliteConnectOptions) -> Result<()> {
    use sqlx::ConnectOptions;
    let path = options.get_filename();
    if path.as_os_str().is_empty() || path.as_os_str().as_encoded_bytes().starts_with(b"file:") {
        return Ok(());
    }
    // SQLx exposes the open mode through the URL. A relative filename is not necessarily a valid URL host.
    let url = options.clone().filename("/db").to_url_lossy();
    let mode = url
        .query_pairs()
        .find(|(key, _)| key == "mode")
        .map(|(_, value)| value);
    if mode.as_deref() == Some("memory") || (mode.as_deref() == Some("ro") && !path.exists()) {
        return Ok(());
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::{
            fs,
            io::ErrorKind,
            os::unix::fs::{OpenOptionsExt, PermissionsExt},
        };
        fn restrict_existing(path: &std::path::Path) -> std::io::Result<()> {
            if !fs::metadata(path)?.is_file() {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidInput,
                    "expected a SQLite file",
                ));
            }
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        }

        // Closing an extra descriptor to an open SQLite database can release its POSIX locks.
        // Create exclusively or change an existing file's mode without opening it.
        match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
        {
            Ok(file) => file.set_permissions(fs::Permissions::from_mode(0o600))?,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => restrict_existing(path)?,
            Err(error) => return Err(error.into()),
        }
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_owned();
            sidecar.push(suffix);
            if let Err(error) = restrict_existing(std::path::Path::new(&sidecar))
                && error.kind() != ErrorKind::NotFound
            {
                return Err(error.into());
            }
        }
    }
    Ok(())
}
