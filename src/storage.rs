use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub struct Footprint {
    pub drives: BTreeMap<String, u64>,
    pub incomplete: bool,
}

#[derive(Default)]
pub struct Estimate {
    pub value: Option<f64>,
    pub partial: bool,
}

#[derive(Default)]
pub struct Storage {
    pub bytes: Option<u64>,
    pub value: Option<f64>,
    pub partial: bool,
    pub drives: Vec<Contribution>,
}

pub struct Contribution {
    pub drive: String,
    pub bytes: u64,
    pub value: Option<f64>,
}

#[derive(Default, Clone)]
pub struct DrivePrice {
    pub usd: String,
    pub capacity_gb: String,
}

impl Footprint {
    pub(crate) fn price(&self, prices: &HashMap<String, DrivePrice>) -> Storage {
        let mut storage = Storage {
            partial: self.incomplete,
            ..Default::default()
        };
        for (drive, &bytes) in &self.drives {
            let value = prices
                .get(drive)
                .and_then(|price| {
                    let gb = super::price(&price.capacity_gb).filter(|gb| *gb > 0.)?;
                    Some(bytes as f64 / 1e9 / gb * super::price(&price.usd)?)
                })
                .filter(|v| v.is_finite());
            *storage.bytes.get_or_insert(0) += bytes;
            if let Some(amount) = value {
                *storage.value.get_or_insert(0.) += amount;
            } else {
                storage.partial = true;
            }
            storage.drives.push(Contribution {
                drive: drive.clone(),
                bytes,
                value,
            });
        }
        storage
    }
}

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

fn excluded(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "cache"
            | "caches"
            | ".cache"
            | "code cache"
            | "gpucache"
            | "shadercache"
            | "save"
            | "saves"
            | "saved"
            | "saved games"
            | "savegames"
            | "mods"
            | "workshop"
            | "documents"
            | "downloads"
            | "desktop"
            | "music"
            | "pictures"
            | "videos"
            | "movies"
            | "screenshots"
            | "user data"
            | "userdata"
            | "profiles"
            | ".ds_store"
    ) || name.ends_with(".sav")
        || name.ends_with(".save")
        || name.ends_with(".cache")
}

fn link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(unix)]
    metadata.is_symlink()
}

#[cfg(unix)]
fn directory_id(_: &Path, metadata: &fs::Metadata) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn directory_id(path: &Path, _: &fs::Metadata) -> io::Result<PathBuf> {
    path.canonicalize()
}

#[cfg(unix)]
fn volume(path: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mut mount = path.canonicalize()?;
    let device = mount.metadata()?.dev();
    while let Some(parent) = mount.parent() {
        if parent.metadata()?.dev() != device {
            break;
        }
        mount.pop();
    }
    Ok(mount)
}

#[cfg(windows)]
fn volume(path: &Path) -> io::Result<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW;
    let input: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut output = vec![0; 32768];
    // Both buffers live through the call and the output length is in WCHARs.
    if unsafe { GetVolumePathNameW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let end = output.iter().position(|&c| c == 0).unwrap_or(output.len());
    Ok(std::ffi::OsString::from_wide(&output[..end]).into())
}

impl Footprint {
    pub fn scan(roots: &[PathBuf]) -> Self {
        let mut result = Self::default();
        let mut seen = HashSet::new();
        let mut pending = roots.to_vec();
        while let Some(path) = pending.pop() {
            let mut visit = || -> io::Result<()> {
                let metadata = path.symlink_metadata()?;
                if link(&metadata) || excluded(&path) {
                    return Ok(());
                }
                if !metadata.is_dir() {
                    return Err(io::ErrorKind::NotADirectory.into());
                }
                if !seen.insert(directory_id(&path, &metadata)?) {
                    return Ok(());
                }
                let entries = fs::read_dir(&path)?;
                let drive = volume(&path)?.to_string_lossy().into_owned();
                let bytes = result.drives.entry(drive).or_default();
                for entry in entries {
                    let Ok((child, metadata)) = entry.and_then(|e| Ok((e.path(), e.metadata()?)))
                    else {
                        result.incomplete = true;
                        continue;
                    };
                    if link(&metadata) || excluded(&child) {
                        continue;
                    }
                    if metadata.is_dir() {
                        pending.push(child);
                    } else if metadata.is_file() {
                        *bytes += metadata.len();
                    }
                }
                Ok(())
            };
            if visit().is_err() {
                result.incomplete = true;
            }
        }
        result
    }
}
