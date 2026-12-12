pub mod prices;
pub mod pricify;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod storage;
pub use storage::*;

pub enum Origin {
    Unknown,
    Mac(String),
    Windows {
        path: String,
        parent: u32,
        has_window: bool,
    },
}

pub struct Reading {
    pub origin: Origin,
    pub pid: u32,
    pub started: Option<u64>,
    pub name: String,
    pub cpu_time: Option<Duration>,
    pub ram_bytes: Option<u64>,
    pub ram_approximate: bool,
}

const WINDOW: Duration = Duration::from_secs(5);

struct Interval {
    start: Duration,
    end: Duration,
    share: f64,
}

#[derive(Default)]
struct CpuWindow(VecDeque<Interval>);

impl CpuWindow {
    fn push(&mut self, now: Duration, elapsed: Duration, share: f64) -> (f64, f64) {
        self.0.push_back(Interval {
            start: now - elapsed,
            end: now,
            share,
        });
        let cutoff = now.saturating_sub(WINDOW);
        self.0.retain(|sample| sample.end > cutoff);

        // A delayed poll may straddle the cutoff. Count only its overlap.
        let mut used = 0.0;
        let mut total = 0.0;
        for sample in &self.0 {
            let seconds = (sample.end - sample.start.max(cutoff)).as_secs_f64();
            used += sample.share * seconds;
            total += seconds;
        }
        (used / total, total)
    }
}

pub struct Row {
    sampled_seconds: f64,
    pub process: Reading,
    pub usage: Usage,
}

#[derive(Default)]
pub struct Usage {
    pub cpu_share: Option<f64>,
    pub ram_bytes: Option<u64>,
    pub ram_approximate: bool,
    pub cpu_usd: Option<f64>,
    pub ram_usd: Option<f64>,
    pub value: Option<f64>,
    pub partial: bool,
}

impl Usage {
    fn price(&mut self, cpu: Option<f64>, ram: Option<f64>) {
        self.cpu_usd = self.cpu_share.zip(cpu).map(|(share, price)| share * price);
        self.ram_usd = self
            .ram_bytes
            .zip(ram)
            .map(|(bytes, price)| bytes as f64 / 1e9 * price);
        self.value = match (self.cpu_usd, self.ram_usd) {
            (Some(cpu), Some(ram)) => Some(cpu + ram),
            (cpu, ram) => cpu.or(ram),
        };
        self.partial = (cpu.is_some() && self.cpu_share.is_none())
            || (ram.is_some() && self.ram_bytes.is_none());
    }

    pub fn estimate(&self) -> Estimate {
        Estimate {
            value: self.value,
            partial: self.partial,
        }
    }
}

impl Estimate {
    fn incomplete(self) -> bool {
        self.partial || self.value.is_none()
    }

    fn rank(self, other: Self) -> std::cmp::Ordering {
        self.incomplete()
            .cmp(&other.incomplete())
            .then_with(|| other.value.partial_cmp(&self.value).unwrap())
    }
}

pub struct App {
    pub id: String,
    pub name: String,
    pub processes: Vec<Row>,
    pub storage: Storage,
    pub combined: Estimate,
    pub usage: Usage,
}

impl App {
    pub fn estimate(&self, ranking: Ranking) -> Estimate {
        match ranking {
            Ranking::Live => self.usage.estimate(),
            Ranking::Storage => self.storage.estimate,
            Ranking::Combined => self.combined,
        }
    }

    fn aggregate(&mut self) {
        self.processes.sort_by_key(|row| row.process.pid);
        // All valid intervals end at this snapshot. Use the longest observed
        // span so a newly started helper contributes only its time in it.
        let seconds = self
            .processes
            .iter()
            .map(|row| row.sampled_seconds)
            .fold(0.0, f64::max);
        for row in &mut self.processes {
            if let Some(share) = &mut row.usage.cpu_share {
                *share *= row.sampled_seconds / seconds;
                *self.usage.cpu_share.get_or_insert(0.0) += *share;
            }
            if let Some(bytes) = row.usage.ram_bytes {
                *self.usage.ram_bytes.get_or_insert(0) += bytes;
                self.usage.ram_approximate |= row.usage.ram_approximate;
            }
        }
    }
}

fn owners(readings: &[Reading]) -> HashMap<u32, (String, String)> {
    let mut result = HashMap::new();
    let mut windows = HashMap::new();
    let mut visible = HashMap::new();
    for process in readings {
        match &process.origin {
            Origin::Unknown => {}
            Origin::Mac(path) => {
                if let Some((bundle, _)) = path.split_once(".app/Contents/") {
                    let name = bundle.rsplit('/').next().unwrap();
                    result.insert(process.pid, (format!("{bundle}.app"), name.into()));
                }
            }
            Origin::Windows {
                path,
                parent,
                has_window,
            } => {
                let key = path.to_lowercase();
                if *has_window {
                    let file = path.rsplit('\\').next().unwrap();
                    let name = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
                    visible.insert(key.clone(), name.to_owned());
                }
                windows.insert(process.pid, (key, *parent, process.started));
            }
        }
    }
    // Follow only same-directory descendants of a window owner. A newer
    // parent indicates PID reuse. Bound the walk even for cyclic snapshots.
    for (&pid, (path, parent, started)) in &windows {
        let mut current = (path, parent, started);
        for _ in 0..windows.len() {
            let (image, parent, started) = current;
            if let Some(name) = visible.get(image) {
                result.insert(pid, (image.clone(), name.clone()));
                break;
            }
            // A shared directory and parent alone can also describe an
            // unrelated utility launched by the app (especially in System32).
            if !image.ends_with("helper.exe") && !image.ends_with("crashpad_handler.exe") {
                break;
            }
            let Some((ancestor, next, created)) = windows.get(parent) else {
                break;
            };
            if created.zip(*started).is_none_or(|(a, b)| a > b)
                || ancestor.rsplit_once('\\').map(|p| p.0) != image.rsplit_once('\\').map(|p| p.0)
            {
                break;
            }
            current = (ancestor, next, created);
        }
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ranking {
    Live,
    Storage,
    Combined,
}

pub struct Monitor {
    ranking: Ranking,
    installs: HashMap<String, storage::Install>,
    footprints: HashMap<String, Footprint>,
    drive_prices: HashMap<PathBuf, DrivePrice>,
    drive_quotes: HashMap<PathBuf, prices::Offer>,
    filter: String,
    selection: Option<(String, usize)>,
    logical_cpus: usize,
    last_sample: Option<Duration>,
    history: HashMap<(u32, u64), (Duration, CpuWindow)>,
    apps: Vec<App>,
    unmatched: Vec<Row>,
    manual: (Option<f64>, Option<f64>),
    quotes: [Option<prices::Offer>; 2],
}

impl Monitor {
    pub fn new(logical_cpus: usize) -> Self {
        Self {
            ranking: Ranking::Live,
            installs: HashMap::new(),
            footprints: HashMap::new(),
            drive_prices: HashMap::new(),
            drive_quotes: HashMap::new(),
            filter: String::new(),
            selection: None,
            logical_cpus,
            last_sample: None,
            history: HashMap::new(),
            apps: vec![],
            unmatched: vec![],
            manual: (None, None),
            quotes: [None, None],
        }
    }

    pub fn set_prices(&mut self, cpu: &str, ram_per_gb: &str) {
        self.manual = (prices::manual_price(cpu), prices::manual_price(ram_per_gb));
        self.rank();
    }

    pub fn set_ranking(&mut self, ranking: Ranking) {
        self.ranking = ranking;
        self.rank();
        if let Some((id, _)) = self.selection.take() {
            self.selection = self
                .apps
                .iter()
                .filter(|app| self.matches(app))
                .position(|app| app.id == id)
                .map(|index| (id, index));
        }
    }

    pub fn ranking(&self) -> Ranking {
        self.ranking
    }

    pub fn set_footprint(&mut self, id: &str, footprint: Footprint) {
        self.footprints.insert(id.into(), footprint);
        self.rank();
    }

    pub fn drive_price(&self, drive: &Path) -> Option<&DrivePrice> {
        self.drive_prices.get(drive)
    }

    pub fn set_drive_price(&mut self, drive: PathBuf, price: DrivePrice) {
        self.drive_prices.insert(drive, price);
        self.rank();
    }

    pub fn heading(&self) -> &'static str {
        match self.prices() {
            (Some(_), Some(_)) => "Live value",
            (Some(_), None) => "CPU value",
            (None, Some(_)) => "RAM value",
            (None, None) => "Unpriced",
        }
    }

    pub fn sample(&mut self, now: Duration, readings: Vec<Reading>) {
        let elapsed = self
            .last_sample
            .replace(now)
            .and_then(|last| now.checked_sub(last));
        let mut previous = std::mem::take(&mut self.history);
        let mut apps = HashMap::new();
        let mut owners = owners(&readings);
        self.unmatched.clear();
        for process in readings {
            let mut usage = Usage {
                ram_bytes: process.ram_bytes,
                ram_approximate: process.ram_approximate,
                ..Usage::default()
            };
            let mut sampled_seconds = 0.0;
            if let (Some(start), Some(time)) = (process.started, process.cpu_time) {
                let key = (process.pid, start);
                let mut history = CpuWindow::default();
                usage.cpu_share = previous.remove(&key).and_then(|(old, window)| {
                    let interval = elapsed.filter(|dt| !dt.is_zero() && *dt <= WINDOW)?;
                    let used = time.checked_sub(old)?;
                    let share =
                        used.as_secs_f64() / interval.as_secs_f64() / self.logical_cpus as f64;
                    history = window;
                    let (average, seconds) = history.push(now, interval, share.min(1.0));
                    sampled_seconds = seconds;
                    Some(average)
                });
                self.history.insert(key, (time, history));
            }
            let row = Row {
                process,
                usage,
                sampled_seconds,
            };
            if let Some((id, name)) = owners.remove(&row.process.pid) {
                let app = apps.entry(id.clone()).or_insert_with(|| App {
                    id,
                    name,
                    processes: vec![],
                    storage: Storage::default(),
                    combined: Estimate::default(),
                    usage: Usage::default(),
                });
                app.processes.push(row);
            } else {
                self.unmatched.push(row);
            }
        }
        self.apps = apps.into_values().collect();
        self.discover_installs();
        for app in &mut self.apps {
            app.aggregate();
        }
        if self.selected().is_none() {
            self.selection = None;
        }
        self.rank();
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.trim().to_lowercase();
        if self.selected().is_some_and(|app| !self.matches(app)) {
            self.selection = None;
        }
    }

    fn matches(&self, app: &App) -> bool {
        self.filter.is_empty() || app.name.to_lowercase().contains(&self.filter)
    }

    pub fn selected(&self) -> Option<&App> {
        let (id, _) = self.selection.as_ref()?;
        self.apps.iter().find(|app| app.id == *id)
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    pub fn toggle(&mut self, index: usize) {
        let rows = self.visible_apps();
        self.selection = rows
            .get(index)
            .filter(|app| self.selection.as_ref().is_none_or(|(id, _)| *id != app.id))
            .map(|app| (app.id.clone(), index));
    }

    pub fn visible_apps(&self) -> Vec<&App> {
        let mut rows: Vec<_> = self.apps.iter().filter(|app| self.matches(app)).collect();
        if let Some((id, index)) = &self.selection
            && let Some(pos) = rows.iter().position(|app| app.id == *id)
        {
            let selected = rows.remove(pos);
            // Keep the open row stable within its completeness group.
            let boundary = rows.partition_point(|app| !app.estimate(self.ranking).incomplete());
            let target = if selected.estimate(self.ranking).incomplete() {
                (*index).clamp(boundary, rows.len())
            } else {
                (*index).min(boundary)
            };
            rows.insert(target, selected);
        }
        rows
    }

    fn rank(&mut self) {
        let (cpu, ram) = self.prices();
        for row in self
            .unmatched
            .iter_mut()
            .chain(self.apps.iter_mut().flat_map(|app| &mut app.processes))
        {
            row.usage.price(cpu, ram);
        }
        for app in &mut self.apps {
            app.storage = self
                .footprints
                .get(&app.id)
                .map(|f| f.price(&self.drive_prices, &self.drive_quotes))
                .unwrap_or_default();
            app.usage.price(cpu, ram);
            app.usage.partial = app.processes.iter().any(|row| row.usage.partial);
            let live = app.usage.value;
            let storage = app.storage.estimate.value;
            app.combined = Estimate {
                value: live.zip(storage).map(|(a, b)| a + b).or(live).or(storage),
                partial: app.usage.partial
                    || app.storage.estimate.partial
                    || live.is_none()
                    || storage.is_none(),
            };
        }
        self.unmatched.sort_by(|a, b| {
            a.usage
                .estimate()
                .rank(b.usage.estimate())
                .then(a.process.pid.cmp(&b.process.pid))
        });
        self.apps.sort_by(|a, b| {
            a.estimate(self.ranking)
                .rank(b.estimate(self.ranking))
                .then(a.id.cmp(&b.id))
        });
    }

    pub fn running_tab(&self) -> Estimate {
        let mut sum = Estimate::default();
        for app in &self.apps {
            let usage = &app.usage;
            if let Some(value) = usage.value {
                *sum.value.get_or_insert(0.) += value;
            }
            sum.partial |= usage.partial || usage.value.is_none();
        }
        sum
    }

    pub fn apps(&self) -> &[App] {
        &self.apps
    }
    pub fn unmatched(&self) -> &[Row] {
        &self.unmatched
    }
}
