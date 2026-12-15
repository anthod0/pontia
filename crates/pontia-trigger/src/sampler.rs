use crate::stamp;
use jiff::Timestamp;
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    ffi::CString,
    future::Future,
    pin::Pin,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use sysinfo::System;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemLoadSample {
    pub hostname: String,
    pub sampled_at: String,
    pub cpu_percent: f64,
    pub cpu_cores: usize,
    pub load_avg: [f64; 3],
    pub memory_percent: f64,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub disk: Option<DiskSample>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskSample {
    pub path: String,
    pub used_percent: f64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Serialize)]
pub struct SystemLoadSnapshot {
    #[serde(flatten)]
    pub sample: SystemLoadSample,
    pub disks: Vec<DiskSample>,
}

pub type Task<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
pub trait LoadSampler: Send + Sync {
    fn sample<'a>(&'a self, path: Option<&'a str>) -> Task<'a, SystemLoadSample>;
}

pub struct HostLoadSampler;
struct CachedSystem {
    system: System,
    last: Option<(Instant, SystemLoadSample)>,
}
static SYSTEM: LazyLock<Mutex<CachedSystem>> = LazyLock::new(|| {
    Mutex::new(CachedSystem {
        system: System::new(),
        last: None,
    })
});

fn host() -> Result<SystemLoadSample> {
    let mut cache = SYSTEM.lock().unwrap();
    if let Some((at, s)) = &cache.last
        && at.elapsed() < Duration::from_secs(2)
    {
        return Ok(s.clone());
    }
    if cache.last.is_none() {
        cache.system.refresh_cpu_usage();
        std::thread::sleep(Duration::from_millis(250));
    }
    let sys = &mut cache.system;
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    let load = System::load_average();
    let sample = SystemLoadSample {
        hostname: hostname::get()?.to_string_lossy().into_owned(),
        sampled_at: stamp(Timestamp::now()),
        cpu_percent: sys.global_cpu_usage() as f64,
        cpu_cores: sys.cpus().len(),
        load_avg: [load.one, load.five, load.fifteen],
        memory_percent: percent(sys.used_memory(), sys.total_memory())?,
        memory_used_bytes: sys.used_memory(),
        memory_total_bytes: sys.total_memory(),
        disk: None,
    };
    cache.last = Some((Instant::now(), sample.clone()));
    Ok(sample)
}

fn percent(used: u64, total: u64) -> Result<f64> {
    if total == 0 {
        return Err(Error::Unavailable("zero capacity".into()));
    }
    Ok(used as f64 / total as f64 * 100.)
}

fn disk(path: String) -> Result<DiskSample> {
    let c = CString::new(path.as_str()).map_err(|_| Error::Domain("invalid disk path".into()))?;
    let mut out = std::mem::MaybeUninit::uninit();
    // SAFETY: c is NUL terminated and statvfs initializes out on success.
    let v = unsafe {
        if libc::statvfs(c.as_ptr(), out.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        out.assume_init()
    };
    let bytes = |blocks: libc::fsblkcnt_t| {
        #[cfg(target_os = "macos")]
        let blocks = u64::from(blocks);
        blocks * v.f_frsize
    };
    let used_bytes = bytes(v.f_blocks - v.f_bfree);
    let available_bytes = bytes(v.f_bavail);
    Ok(DiskSample {
        path,
        used_percent: percent(used_bytes, used_bytes + available_bytes)?,
        used_bytes,
        available_bytes,
        total_bytes: bytes(v.f_blocks),
    })
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(3), tokio::task::spawn_blocking(f))
        .await
        .map_err(|_| Error::Unavailable("host sampling timed out".into()))?
        .map_err(|e| Error::Unavailable(e.to_string()))?
}
pub(crate) async fn read_disk(path: &str) -> Result<DiskSample> {
    if !std::path::Path::new(path).is_absolute() {
        return Err(Error::Domain("disk_path must be absolute".into()));
    }
    let path = path.to_owned();
    blocking(move || disk(path)).await
}

impl LoadSampler for HostLoadSampler {
    fn sample<'a>(&'a self, path: Option<&'a str>) -> Task<'a, SystemLoadSample> {
        Box::pin(async move {
            let mut sample = blocking(host).await?;
            if let Some(path) = path {
                sample.disk = Some(read_disk(path).await?)
            }
            Ok(sample)
        })
    }
}

pub async fn snapshot(path: Option<&str>) -> Result<SystemLoadSnapshot> {
    let path = path.unwrap_or("/");
    let sample = HostLoadSampler.sample(Some(path)).await?;
    let mut mounts = blocking(local_mounts).await?;
    mounts.insert("/".into());
    mounts.insert(path.into());
    let mut disks = vec![];
    for mount in mounts {
        if mount == path {
            disks.push(sample.disk.clone().unwrap())
        } else if let Ok(d) = read_disk(&mount).await {
            disks.push(d)
        }
    }
    Ok(SystemLoadSnapshot { sample, disks })
}

#[cfg(target_os = "linux")]
fn local_mounts() -> Result<BTreeSet<String>> {
    Ok(std::fs::read_to_string("/proc/mounts")?
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let path = fields.nth(1)?;
            matches!(
                fields.next()?,
                "ext2"
                    | "ext3"
                    | "ext4"
                    | "xfs"
                    | "btrfs"
                    | "zfs"
                    | "f2fs"
                    | "ntfs"
                    | "vfat"
                    | "exfat"
            )
            .then(|| {
                path.replace("\\040", " ")
                    .replace("\\011", "\t")
                    .replace("\\012", "\n")
                    .replace("\\134", "\\")
            })
        })
        .collect())
}

#[cfg(target_os = "macos")]
fn local_mounts() -> Result<BTreeSet<String>> {
    // SAFETY: first request the count, then expose only initialized entries.
    unsafe {
        let n = libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT);
        if n < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut entries = Vec::<libc::statfs>::with_capacity(n as usize);
        let count = libc::getfsstat(
            entries.as_mut_ptr(),
            n * size_of::<libc::statfs>() as i32,
            libc::MNT_NOWAIT,
        );
        if count < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        entries.set_len(count.min(n) as usize);
        Ok(entries
            .iter()
            .filter(|m| m.f_flags & libc::MNT_LOCAL as u32 != 0)
            .map(|m| {
                std::ffi::CStr::from_ptr(m.f_mntonname.as_ptr())
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|p| p == "/" || p.starts_with("/Volumes/"))
            .collect())
    }
}
