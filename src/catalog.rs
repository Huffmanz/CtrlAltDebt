use ctrl_alt_debt::{
    Monitor,
    prices::{Catalog, Hardware, Offer},
    pricify,
};
use eframe::egui;
use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
};

const URL: Option<&str> = option_env!("CTRL_ALT_DEBT_CATALOG_URL");
type Response = Result<Vec<Offer>, &'static str>;

fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

#[cfg(windows)]
fn system_tool(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join("System32")
            .join(name),
    );
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
}

#[cfg(target_os = "macos")]
fn hardware() -> Option<Vec<Hardware>> {
    let output = Command::new("/usr/sbin/system_profiler")
        .args([
            "SPHardwareDataType",
            "SPDisplaysDataType",
            "SPNVMeDataType",
            "SPStorageDataType",
            "-json",
        ])
        .output()
        .ok()?;
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let mac = &data["SPHardwareDataType"][0];
    let chip = mac["chip_type"].as_str()?;
    let gpu = data["SPDisplaysDataType"]
        .as_array()?
        .iter()
        .find(|g| g["sppci_model"] == chip)?;
    let disk = data["SPNVMeDataType"]
        .as_array()?
        .iter()
        .flat_map(|bus| bus["_items"].as_array().into_iter().flatten())
        .find(|d| {
            d["device_model"]
                .as_str()
                .is_some_and(|s| s.starts_with("APPLE SSD"))
        })?;
    let ssd = disk["device_model"].as_str()?;
    let mut parts = vec![Hardware::Mac {
        model: mac["machine_model"].as_str()?.into(),
        variant: mac["model_number"].as_str()?.into(),
        chip: chip.into(),
        cpu_cores: mac["number_processors"]
            .as_str()?
            .strip_prefix("proc ")?
            .split(':')
            .next()?
            .parse()
            .ok()?,
        gpu_cores: gpu["sppci_cores"].as_str()?.parse().ok()?,
        ram_gb: mac["physical_memory"]
            .as_str()?
            .strip_suffix(" GB")?
            .parse()
            .ok()?,
        ssd: ssd.into(),
    }];
    // An external startup volume can also be mounted at /.
    for volume in data["SPStorageDataType"].as_array().into_iter().flatten() {
        let drive = &volume["physical_drive"];
        if drive["is_internal_disk"] == "yes"
            && drive["device_name"] == ssd
            && let Some(mount) = volume["mount_point"]
                .as_str()
                .filter(|s| s.starts_with('/'))
        {
            parts.push(Hardware::BuiltInStorage {
                ssd: ssd.into(),
                mount: mount.into(),
            });
        }
    }
    Some(parts)
}

#[cfg(windows)]
fn hardware() -> Option<Vec<Hardware>> {
    let output = system_tool(r"WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoProfile","-NonInteractive","-Command",r#"
        $parts = @()
        $cpu = @(Get-CimInstance Win32_Processor)
        if ($cpu.Count -eq 1 -and $cpu[0].Name -and $cpu[0].Manufacturer) {
            $parts += @{Cpu=@{vendor=$cpu[0].Manufacturer.Trim(); model=$cpu[0].Name.Trim()}}
        }
        $ram = @(Get-CimInstance Win32_PhysicalMemory)
        $groups = @($ram | Group-Object PartNumber,Capacity,SMBIOSMemoryType,Speed,FormFactor)
        if ($groups.Count -eq 1) {
            $m = $ram[0]
            if ($m.PartNumber -and $m.Capacity -and ($m.Capacity % 1GB -eq 0) -and $m.SMBIOSMemoryType -gt 2 -and $m.Speed -and $m.FormFactor) {
                $parts += @{Kit=@{part=$m.PartNumber.Trim(); modules=$ram.Count; module_gb=[int]($m.Capacity/1GB); memory_type=$m.SMBIOSMemoryType; speed=$m.Speed; form=$m.FormFactor}}
            }
        }
        $physical = @(Get-PhysicalDisk -ErrorAction SilentlyContinue)
        foreach ($disk in Get-Disk -ErrorAction SilentlyContinue) {
            if (!$disk.UniqueId -or [string]$disk.BusType -notin @('SATA','NVMe')) { continue }
            $matchesById = @($physical | Where-Object { $_.UniqueId -eq $disk.UniqueId })
            if ($matchesById.Count -ne 1) { continue }
            $device = $matchesById[0]
            if (!$device.Model -or [string]$device.MediaType -notin @('HDD','SSD')) { continue }
            foreach ($partition in Get-Partition -DiskNumber $disk.Number -ErrorAction SilentlyContinue) {
                if ($partition.DriveLetter -match '^[A-Za-z]$') {
                    $parts += @{Drive=@{model=$device.Model.Trim(); media=[string]$device.MediaType; interface=([string]$disk.BusType).ToUpperInvariant(); capacity_gb=[uint64][math]::Round($device.Size/1e9); mount=($partition.DriveLetter.ToString()+':\')}}
                }
            }
        }
        ConvertTo-Json -InputObject $parts -Depth 4 -Compress
        "#]).output().ok()?;
    serde_json::from_slice(&output.stdout).ok()
}

fn download(url: &str) -> Result<Vec<u8>, &'static str> {
    #[cfg(windows)]
    let mut curl = system_tool("curl.exe");
    #[cfg(target_os = "macos")]
    let mut curl = Command::new("/usr/bin/curl");
    let output = curl
        .args([
            "--disable",
            "--globoff",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "15",
            "--max-filesize",
            "8388608",
            "--url",
            url,
        ])
        .output()
        .map_err(|_| "Price lookup unavailable")?;
    if !output.status.success() {
        return Err("Refresh failed");
    }
    Ok(output.stdout)
}

fn fetch() -> Response {
    if let Some(url) = URL {
        let Catalog::UsUsd(offers) =
            serde_json::from_slice(&download(url)?).map_err(|_| "Invalid price catalog")?;
        return Ok(offers);
    }
    let mut offers = Vec::new();
    for site in pricify::SITES {
        // Apple configurations use only the reviewed CPU proxy and upgrade pairs.
        if cfg!(target_os = "macos") && site != "cpu.live" {
            continue;
        }
        if let Ok(bytes) = download(&pricify::url(site))
            && let Ok(batch) = pricify::convert(site, &bytes)
        {
            offers.extend(batch);
        }
    }
    if offers.is_empty() {
        Err("Pricify unavailable")
    } else {
        Ok(offers)
    }
}

enum Event {
    Detected(Vec<Hardware>),
    Fetched(Response),
}

/// Where the app keeps its price cache and settings.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let root = std::env::home_dir().map(|home| home.join("Library/Application Support"));
    root.map(|p| p.join("CtrlAltDebt"))
}

pub struct Lookup {
    hardware: Vec<Hardware>,
    path: PathBuf,
    pending: Option<Receiver<Event>>,
    status: &'static str,
}

impl Lookup {
    pub fn new(ctx: &egui::Context) -> Self {
        let path = data_dir()
            .map(|p| p.join("us-prices.json"))
            .unwrap_or_default();
        let mut lookup = Self {
            hardware: vec![],
            path,
            pending: None,
            status: "Detecting hardware…",
        };
        lookup.start(ctx, "Detecting hardware…", || {
            Event::Detected(hardware().unwrap_or_default())
        });
        lookup
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        status: &'static str,
        work: impl FnOnce() -> Event + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.pending = Some(rx);
        self.status = status;
    }

    fn request(&mut self, monitor: &Monitor, ctx: &egui::Context, manual: bool) {
        if !monitor.refresh_due_for(&self.hardware, now(), manual) {
            return;
        }
        if self.hardware.is_empty() {
            self.status = "Hardware unavailable";
            return;
        }
        self.start(ctx, "Checking prices…", move || Event::Fetched(fetch()));
    }

    pub fn poll(&mut self, ctx: &egui::Context, monitor: &mut Monitor) {
        if let Some(rx) = &self.pending
            && let Ok(result) = rx.try_recv()
        {
            self.pending = None;
            match result {
                Event::Detected(parts) => {
                    self.hardware = parts;
                    monitor.load_quotes(&self.hardware, &self.path, now());
                    self.status = "Local prices";
                    self.request(monitor, ctx, false);
                }
                Event::Fetched(response) => {
                    self.status = monitor
                        .refresh(&self.hardware, &self.path, response, now())
                        .err()
                        .unwrap_or("Up to date");
                }
            }
        }
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, monitor: &mut Monitor) {
        if ui
            .add_enabled(
                self.pending.is_none(),
                egui::Button::new(egui::RichText::new("Refresh Prices").strong()),
            )
            .clicked()
        {
            self.request(monitor, ui.ctx(), true);
        }
        if self.pending.is_some() {
            ui.spinner();
        }
        ui.weak(self.status);
    }
}
