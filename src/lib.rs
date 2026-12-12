use std::collections::{HashMap, VecDeque};
use std::time::Duration;

pub struct Reading {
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
    fn push(&mut self, now: Duration, elapsed: Duration, share: f64) -> f64 {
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
        used / total
    }
}

pub struct Row {
    history: CpuWindow,
    pub process: Reading,
    pub cpu_share: Option<f64>,
    pub cpu_usd: Option<f64>,
    pub ram_usd: Option<f64>,
    pub value: Option<f64>,
    pub partial: bool,
}

pub struct Monitor {
    logical_cpus: usize,
    last_sample: Option<Duration>,
    rows: Vec<Row>,
    cpu_price: Option<f64>,
    ram_price: Option<f64>,
}

impl Monitor {
    pub fn new(logical_cpus: usize) -> Self {
        Self {
            logical_cpus,
            last_sample: None,
            rows: vec![],
            cpu_price: None,
            ram_price: None,
        }
    }

    pub fn set_prices(&mut self, cpu: &str, ram_per_gb: &str) {
        let price = |text: &str| {
            text.trim()
                .parse::<f64>()
                .ok()
                .filter(|p| p.is_finite() && *p >= 0.0)
        };
        self.cpu_price = price(cpu);
        self.ram_price = price(ram_per_gb);
        self.rank();
    }

    pub fn heading(&self) -> &'static str {
        match (self.cpu_price, self.ram_price) {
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
        let mut previous: HashMap<_, _> = self
            .rows
            .drain(..)
            .filter_map(|row| Some(((row.process.pid, row.process.started?), row)))
            .collect();
        self.rows = readings
            .into_iter()
            .map(|process| {
                let old = process
                    .started
                    .and_then(|started| previous.remove(&(process.pid, started)));
                let mut history = CpuWindow::default();
                let cpu_share = old.and_then(|old| {
                    let interval = elapsed.filter(|dt| !dt.is_zero() && *dt <= WINDOW)?;
                    let used = process.cpu_time?.checked_sub(old.process.cpu_time?)?;
                    let share =
                        used.as_secs_f64() / interval.as_secs_f64() / self.logical_cpus as f64;
                    history = old.history;
                    Some(history.push(now, interval, share.min(1.0)))
                });
                Row {
                    history,
                    process,
                    cpu_share,
                    cpu_usd: None,
                    ram_usd: None,
                    value: None,
                    partial: false,
                }
            })
            .collect();
        self.rank();
    }

    fn rank(&mut self) {
        for row in &mut self.rows {
            row.ram_usd = row
                .process
                .ram_bytes
                .zip(self.ram_price)
                .map(|(bytes, price)| bytes as f64 / 1e9 * price);
            row.cpu_usd = row
                .cpu_share
                .zip(self.cpu_price)
                .map(|(share, price)| share * price);
            row.value = match (row.cpu_usd, row.ram_usd) {
                (Some(cpu), Some(ram)) => Some(cpu + ram),
                (cpu, ram) => cpu.or(ram),
            };
            row.partial = (self.cpu_price.is_some() && row.cpu_share.is_none())
                || (self.ram_price.is_some() && row.process.ram_bytes.is_none());
        }
        self.rows.sort_by(|a, b| {
            a.partial
                .cmp(&b.partial)
                .then_with(|| b.value.partial_cmp(&a.value).unwrap())
                .then(a.process.pid.cmp(&b.process.pid))
        });
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
}
