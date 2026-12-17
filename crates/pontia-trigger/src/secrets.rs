use crate::TriggerSecretStore;
use base64::{Engine, engine::general_purpose::STANDARD};
use pontia_core::{Error, Result};
use rustix::{
    fs::{self, AtFlags, Mode, OFlags},
    io::Errno,
};
use std::{
    fs::{DirBuilder, File},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

pub struct FileSecrets {
    root: PathBuf,
    managed: bool,
}

fn validate(name: &str) -> Result<()> {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', '\0'])
        || name.starts_with(".tmp-")
    {
        return Err(Error::Domain("invalid trigger secret name".into()));
    }
    Ok(())
}

fn private(file: &File, dir: bool) -> io::Result<()> {
    let m = file.metadata()?;
    if m.uid() != rustix::process::geteuid().as_raw()
        || if dir {
            !m.is_dir() || m.mode() & 0o7777 != 0o700
        } else {
            !m.is_file() || m.mode() & 0o7777 != 0o600 || m.nlink() != 1
        }
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

impl FileSecrets {
    pub fn new(home: &Path) -> Self {
        Self {
            root: home.join("trigger-secrets"),
            managed: false,
        }
    }
    pub fn github_apps(home: &Path) -> Self {
        Self {
            managed: true,
            ..Self::new(home)
        }
    }
    fn directory(&self) -> io::Result<File> {
        if let Err(e) = DirBuilder::new().mode(0o700).create(&self.root)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        let dir = File::from(fs::open(
            &self.root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        private(&dir, true)?;
        if !self.managed {
            return Ok(dir);
        }
        let name = "github-apps";
        match fs::mkdirat(&dir, name, Mode::from_raw_mode(0o700)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Err(e.into()),
        }
        let child = File::from(fs::openat(
            &dir,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        private(&child, true)?;
        Ok(child)
    }
    fn open(&self, name: &str) -> Result<File> {
        validate(name)?;
        let dir = self.directory()?;
        let file = File::from(
            fs::openat(
                &dir,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)?,
        );
        private(&file, false)?;
        Ok(file)
    }
    pub fn names(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::Dir::new(self.directory()?).map_err(io::Error::from)? {
            let entry = entry.map_err(io::Error::from)?;
            if entry.file_type() != fs::FileType::Directory
                && let Ok(name) = entry.file_name().to_str()
                && validate(name).is_ok()
                && self.exists(name)?
            {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }
    pub fn generate(&self, name: &str) -> Result<()> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes)
            .map_err(|_| Error::Unavailable("random generator unavailable".into()))?;
        self.import(name, STANDARD.encode(bytes).as_bytes())
    }
    pub fn import(&self, name: &str, value: &[u8]) -> Result<()> {
        self.write(name, value, fs::RenameFlags::NOREPLACE)
    }
    pub fn replace(&self, name: &str, value: &[u8]) -> Result<()> {
        self.write(name, value, fs::RenameFlags::empty())
    }
    pub fn remove(&self, name: &str) -> Result<()> {
        validate(name)?;
        let dir = self.directory()?;
        match fs::unlinkat(&dir, name, AtFlags::empty()) {
            Ok(()) => dir.sync_all()?,
            Err(Errno::NOENT) => {}
            Err(e) => return Err(io::Error::from(e).into()),
        }
        Ok(())
    }
    fn write(&self, name: &str, value: &[u8], flags: fs::RenameFlags) -> Result<()> {
        validate(name)?;
        if value.is_empty() || value.len() > 65536 {
            return Err(Error::Domain("invalid trigger secret size".into()));
        }
        let dir = self.directory()?;
        let tmp = format!(".tmp-{}", uuid::Uuid::now_v7());
        let mut file = File::from(
            fs::openat(
                &dir,
                tmp.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_raw_mode(0o600),
            )
            .map_err(io::Error::from)?,
        );
        let result = (|| -> Result<()> {
            private(&file, false)?;
            file.write_all(value)?;
            file.sync_all()?;
            match fs::renameat_with(&dir, tmp.as_str(), &dir, name, flags) {
                Err(Errno::EXIST) => Err(Error::Conflict {
                    code: "secret_exists",
                    message: "trigger secret already exists".into(),
                }),
                Ok(()) => Ok(()),
                Err(e) => Err(io::Error::from(e).into()),
            }
        })();
        if let Err(e) = result {
            fs::unlinkat(&dir, tmp.as_str(), AtFlags::empty()).map_err(io::Error::from)?;
            return Err(e);
        }
        dir.sync_all()?;
        Ok(())
    }
}
impl TriggerSecretStore for FileSecrets {
    fn github_store(&self) -> Option<Self> {
        Some(Self {
            root: self.root.clone(),
            managed: true,
        })
    }
    fn read_secret(&self, name: &str) -> Result<Vec<u8>> {
        let mut value = Vec::new();
        self.open(name)?.take(65537).read_to_end(&mut value)?;
        if value.is_empty() || value.len() > 65536 {
            return Err(Error::Domain("invalid trigger secret size".into()));
        }
        Ok(value)
    }
    fn exists(&self, name: &str) -> Result<bool> {
        match self.open(name) {
            Ok(_) => Ok(true),
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
}
