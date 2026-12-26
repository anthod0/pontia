use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use pontia_core::{Error, Result};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use uuid::Uuid;

use super::BotService;

const FILE: &str = "AGENTS.md";
const OPEN: OFlags = OFlags::NOFOLLOW.union(OFlags::CLOEXEC);
const DIRECTORY: OFlags = OPEN.union(OFlags::DIRECTORY).union(OFlags::RDONLY);

impl BotService {
    pub async fn instructions(&self, bot_id: &str) -> Result<String> {
        let id = self.get(bot_id).await?.bot_id;
        let home = self.home.clone();
        tokio::task::spawn_blocking(move || match read(&home, &id) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(error.into()),
        })
        .await
        .map_err(|error| Error::Domain(error.to_string()))?
    }

    pub async fn write_instructions(&self, bot_id: &str, content: String) -> Result<()> {
        let guard = self.initialization_gate.clone().lock_owned().await;
        let id = self.active(bot_id).await?.bot_id;
        let home = self.home.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            write(&home, &id, content.as_bytes())
        })
        .await
        .map_err(|error| Error::Domain(error.to_string()))??;
        Ok(())
    }
}

fn directory(home: &Path, id: &str, create: bool) -> io::Result<File> {
    if Path::new(id).file_name() != Some(id.as_ref()) {
        return Err(io::Error::other("Invalid Bot directory name"));
    }
    let mut dir = fs::open(home, DIRECTORY, Mode::empty())?;
    for name in ["bot", id] {
        if create {
            match fs::mkdirat(&dir, name, Mode::RWXU) {
                Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                Err(error) => return Err(error.into()),
            }
        }
        dir = fs::openat(&dir, name, DIRECTORY, Mode::empty())?;
    }
    Ok(dir.into())
}

fn read(home: &Path, id: &str) -> io::Result<String> {
    let dir = directory(home, id, false)?;
    let mut file = File::from(fs::openat(
        &dir,
        FILE,
        OPEN | OFlags::RDONLY | OFlags::NONBLOCK,
        Mode::empty(),
    )?);
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Expected a regular instructions file"));
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(text)
}

fn write(home: &Path, id: &str, content: &[u8]) -> io::Result<()> {
    let dir = directory(home, id, true)?;
    match fs::statat(&dir, FILE, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile => {
            return Err(io::Error::other("Expected a regular instructions file"));
        }
        Ok(_) | Err(rustix::io::Errno::NOENT) => {}
        Err(error) => return Err(error.into()),
    }
    let name = format!(".AGENTS-{}", Uuid::new_v4());
    let mut temp = File::from(fs::openat(
        &dir,
        &name,
        OPEN | OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY,
        Mode::RUSR | Mode::WUSR,
    )?);
    let result = (|| -> io::Result<()> {
        temp.write_all(content)?;
        temp.sync_all()?;
        fs::renameat(&dir, &name, &dir, FILE)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::unlinkat(&dir, &name, AtFlags::empty());
    }
    result?;
    dir.sync_all()
}
