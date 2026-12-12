use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Footprint {
    pub drives: BTreeMap<PathBuf, u64>,
    pub incomplete: bool,
}

#[derive(Default, Clone, Copy)]
pub struct Estimate {
    pub value: Option<f64>,
    pub partial: bool,
}

#[derive(Default)]
pub struct Storage {
    pub bytes: Option<u64>,
    pub scan_incomplete: bool,
    pub estimate: Estimate,
    pub drives: Vec<Contribution>,
}

pub struct Contribution {
    pub drive: PathBuf,
    pub bytes: u64,
    pub value: Option<f64>,
}

#[derive(Default, Clone)]
pub struct DrivePrice {
    pub usd: String,
    pub capacity_gb: String,
}

impl DrivePrice {
    pub fn has_override(&self) -> bool {
        !self.usd.trim().is_empty() || !self.capacity_gb.trim().is_empty()
    }

    fn value_for_bytes(&self, bytes: u64) -> Option<f64> {
        let gb = crate::prices::manual_price(&self.capacity_gb).filter(|gb| *gb > 0.)?;
        let value = bytes as f64 / 1e9 / gb * crate::prices::manual_price(&self.usd)?;
        value.is_finite().then_some(value)
    }
}

impl Footprint {
    pub(crate) fn price(
        &self,
        prices: &HashMap<PathBuf, DrivePrice>,
        quotes: &HashMap<PathBuf, crate::prices::Offer>,
    ) -> Storage {
        let mut storage = Storage {
            scan_incomplete: self.incomplete,
            ..Storage::default()
        };
        storage.estimate.partial = self.incomplete;
        for (drive, &bytes) in &self.drives {
            let value = match prices.get(drive) {
                Some(price) if price.has_override() => price.value_for_bytes(bytes),
                _ => quotes
                    .get(drive)
                    .and_then(|q| q.drive_rate())
                    .map(|rate| rate * (bytes as f64 / 1e9)),
            };
            *storage.bytes.get_or_insert(0) += bytes;
            if let Some(amount) = value {
                *storage.estimate.value.get_or_insert(0.) += amount;
            } else {
                storage.estimate.partial = true;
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
        // A manually entered descendant must obey the same exclusions as a walk.
        let mut pending = Vec::new();
        for root in roots {
            if root
                .ancestors()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .any(|p| {
                    !p.as_os_str().is_empty()
                        && (excluded(p) || p.symlink_metadata().map_or(true, |m| link(&m)))
                })
            {
                result.incomplete = true;
            } else {
                pending.push(root.clone());
            }
        }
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
                let drive = volume(&path)?;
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

#[derive(Default)]
pub(crate) struct Install {
    discovered: Option<PathBuf>,
    assigned: Vec<PathBuf>,
    dirty: bool,
}

// Parse the image with Windows separators even for snapshots replayed on macOS.
fn windows_folder(image: &str) -> Option<PathBuf> {
    let (dir, exe) = image.rsplit_once('\\')?;
    let dir = match dir.rsplit_once('\\') {
        Some((parent, leaf)) if leaf.eq_ignore_ascii_case("bin") => parent,
        _ => dir,
    };
    let lower = dir.to_lowercase();
    let (drive, path) = lower.split_once(r":\")?;
    if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() || path.contains(['/', ':']) {
        return None;
    }
    let parts: Vec<_> = path.split('\\').collect();
    let product = match parts.as_slice() {
        ["program files" | "program files (x86)", rest @ ..] => rest,
        ["users", _, "appdata", "local", "programs", rest @ ..] => rest,
        _ => return None,
    };
    if parts
        .iter()
        .any(|s| matches!(*s, "" | "." | ".." | "common files" | "windowsapps"))
        || product.last().copied()? != exe.to_lowercase().strip_suffix(".exe")?
    {
        return None;
    }
    Some(dir.into())
}

fn discovery(app: &crate::App, installs: &HashMap<String, Install>) -> Option<PathBuf> {
    match &app.processes.first()?.process.origin {
        crate::Origin::Mac(_) => {
            let path = Path::new(&app.id);
            (app.id.starts_with('/')
                && app.id.ends_with(".app")
                && !path.ancestors().any(excluded)
                && !app.id.contains("/AppTranslocation/")
                && !app.id.split('/').any(|s| matches!(s, "." | "..")))
            .then(|| path.to_owned())
        }
        crate::Origin::Windows { .. } => {
            app.processes
                .iter()
                .find_map(|row| match &row.process.origin {
                    crate::Origin::Windows {
                        path,
                        has_window: true,
                        ..
                    } => windows_folder(path).filter(|root| {
                        let prefix = format!("{}\\", root.to_string_lossy().to_lowercase());
                        !installs
                            .keys()
                            .any(|other| other != &app.id && other.starts_with(&prefix))
                    }),
                    _ => None,
                })
        }
        crate::Origin::Unknown => None,
    }
}

impl crate::Monitor {
    pub(crate) fn discover_installs(&mut self) {
        for app in &self.apps {
            // Closing an app doesn't make its files belong to another app.
            self.installs.entry(app.id.clone()).or_default();
        }
        for app in &self.apps {
            let folder = discovery(app, &self.installs);
            let install = self.installs.get_mut(&app.id).unwrap();
            if install.discovered != folder {
                install.discovered = folder;
                install.dirty = true;
                self.footprints.remove(&app.id);
            }
        }
    }

    pub fn discovered_folder(&self, id: &str) -> Option<&Path> {
        self.installs.get(id)?.discovered.as_deref()
    }

    pub fn assign_install_folders(&mut self, id: &str, roots: Vec<PathBuf>) {
        let install = self.installs.entry(id.into()).or_default();
        install.assigned = roots;
        install.dirty = true;
        self.footprints.remove(id);
        self.rank();
    }

    /// An empty root list cancels an obsolete scan without starting another.
    pub fn take_install_scans(&mut self) -> Vec<(String, Vec<PathBuf>)> {
        self.installs
            .iter_mut()
            .filter(|(_, install)| install.dirty)
            .map(|(id, install)| {
                install.dirty = false;
                (
                    id.clone(),
                    install
                        .discovered
                        .iter()
                        .chain(&install.assigned)
                        .cloned()
                        .collect(),
                )
            })
            .collect()
    }
}
