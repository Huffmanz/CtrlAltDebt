use crate::Monitor;
use std::{fs, path::Path};

pub fn manual_price(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
}
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Hardware {
    Cpu {
        vendor: String,
        model: String,
    },
    Kit {
        part: String,
        modules: u32,
        module_gb: u32,
        memory_type: u32,
        speed: u32,
        form: u32,
    },
    Drive {
        model: String,
        media: String,
        interface: String,
        capacity_gb: u64,
        #[serde(default, skip_serializing)]
        mount: std::path::PathBuf,
    },
    // Local association only. Prices are keyed by the full Mac configuration.
    BuiltInStorage {
        ssd: String,
        #[serde(skip)]
        mount: std::path::PathBuf,
    },
    Mac {
        model: String,
        chip: String,
        cpu_cores: u32,
        gpu_cores: u32,
        variant: String,
        ssd: String,
        ram_gb: u32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Price {
    Replacement {
        usd: f64,
    },
    ComparableDrive {
        model: String,
        usd: f64,
        capacity_gb: u64,
    },
    ComparableCpu {
        model: String,
        usd: f64,
    },
    StorageUpgrade(StorageUpgrade),
    Upgrade {
        lower_gb: u32,
        upper_gb: u32,
        lower_usd: f64,
        upper_usd: f64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StorageUpgrade {
    pub ram_gb: u32,
    pub lower_gb: u32,
    pub upper_gb: u32,
    pub lower_usd: f64,
    pub upper_usd: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub hardware: Hardware,
    pub source: String,
    pub retrieved: i64,
    pub price: Price,
}

enum Resource {
    Cpu,
    Ram,
    Drive,
}

const DAY: i64 = 86_400;

impl Hardware {
    fn mount(&self) -> Option<&Path> {
        match self {
            Self::Drive { mount, .. } | Self::BuiltInStorage { mount, .. } => Some(mount),
            _ => None,
        }
    }

    fn holds(&self, quote: &Hardware) -> bool {
        match (self, quote) {
            (Self::BuiltInStorage { ssd, .. }, Self::Mac { ssd: model, .. }) => ssd == model,
            _ => self.matches(quote),
        }
    }

    fn same_drive_class(&self, other: &Self) -> bool {
        matches!((self, other),
            (Self::Drive { media, interface, capacity_gb, .. },
             Self::Drive { media: kind, interface: bus, capacity_gb: gb, .. })
            // Device sizes include a small surplus over the rated decimal capacity.
            if media == kind && interface == bus && capacity_gb.abs_diff(*gb) <= gb / 200)
    }

    fn comparable_drive(&self, offers: &[Offer]) -> Option<Offer> {
        if !matches!(self, Self::Drive { .. }) {
            return None;
        }
        let mut candidates = Vec::new();
        for offer in offers {
            let (
                Self::Drive {
                    capacity_gb: gb,
                    model,
                    ..
                },
                Price::Replacement { usd },
            ) = (&offer.hardware, &offer.price)
            else {
                continue;
            };
            if self.same_drive_class(&offer.hardware)
                && !model.trim().is_empty()
                && offer.drive_rate().is_some()
            {
                candidates.push((offer, model, *usd, *gb));
            }
        }
        // Use an actual middle-priced listing from the newest release.
        let newest = candidates.iter().map(|c| c.0.retrieved).max()?;
        candidates.retain(|c| c.0.retrieved == newest);
        candidates.sort_by(|a, b| a.2.total_cmp(&b.2));
        let (offer, model, usd, capacity_gb) = candidates[candidates.len() / 2];
        Some(Offer {
            hardware: self.clone(),
            price: Price::ComparableDrive {
                model: model.clone(),
                usd,
                capacity_gb,
            },
            source: offer.source.clone(),
            retrieved: newest,
        })
    }

    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Cpu { vendor, model },
                Self::Cpu {
                    vendor: v,
                    model: m,
                },
            ) => vendor == v && crate::pricify::cpu_name(model) == crate::pricify::cpu_name(m),
            (Self::Drive { model, .. }, Self::Drive { model: part, .. }) => {
                self.same_drive_class(other)
                    && (model.eq_ignore_ascii_case(part)
                        || (part.starts_with("ST")
                            && model.split_once('-').is_some_and(|(base, _)| base == part)))
            }
            _ => self == other,
        }
    }
}

impl Offer {
    fn valid_at(&self, now: i64) -> bool {
        !self.source.trim().is_empty() && (1..=now).contains(&self.retrieved)
    }

    fn is_comparable(&self) -> bool {
        match (&self.hardware, &self.price) {
            (_, Price::ComparableDrive { .. } | Price::ComparableCpu { .. }) => true,
            (Hardware::Mac { ram_gb, .. }, Price::StorageUpgrade(pair)) => *ram_gb != pair.ram_gb,
            _ => false,
        }
    }

    fn drive_priority(&self, now: i64) -> (bool, i64, bool) {
        let exact = !self.is_comparable();
        (now - self.retrieved <= DAY && exact, self.retrieved, exact)
    }

    fn rate(&self) -> Option<(Resource, f64)> {
        let (resource, amount) = match (&self.hardware, &self.price) {
            (Hardware::Drive { capacity_gb, .. }, Price::Replacement { usd }) => {
                (Resource::Drive, usd / *capacity_gb as f64)
            }
            (
                Hardware::Drive {
                    capacity_gb: installed,
                    ..
                },
                Price::ComparableDrive {
                    model,
                    usd,
                    capacity_gb,
                },
            ) if !model.trim().is_empty()
                && installed.abs_diff(*capacity_gb) <= capacity_gb / 200 =>
            {
                (Resource::Drive, usd / *capacity_gb as f64)
            }
            (Hardware::Mac { .. }, Price::StorageUpgrade(pair))
                if pair.upper_gb > pair.lower_gb
                    && pair.lower_gb > 0
                    && pair.lower_usd > 0.
                    && pair.ram_gb > 0 =>
            {
                (
                    Resource::Drive,
                    (pair.upper_usd - pair.lower_usd) / f64::from(pair.upper_gb - pair.lower_gb),
                )
            }
            (Hardware::Cpu { .. }, Price::Replacement { usd }) => (Resource::Cpu, *usd),
            (
                Hardware::Kit {
                    modules, module_gb, ..
                },
                Price::Replacement { usd },
            ) => (
                Resource::Ram,
                usd / (f64::from(*modules) * f64::from(*module_gb)),
            ),
            (Hardware::Cpu { .. } | Hardware::Mac { .. }, Price::ComparableCpu { model, usd })
                if !model.trim().is_empty() =>
            {
                (Resource::Cpu, *usd)
            }
            (
                Hardware::Mac { ram_gb, .. },
                Price::Upgrade {
                    lower_gb,
                    upper_gb,
                    lower_usd,
                    upper_usd,
                },
            ) if lower_gb < upper_gb
                && *lower_gb > 0
                && *lower_usd > 0.
                && (ram_gb == lower_gb || ram_gb == upper_gb) =>
            {
                (
                    Resource::Ram,
                    (upper_usd - lower_usd) / f64::from(upper_gb - lower_gb),
                )
            }
            _ => return None,
        };
        (amount.is_finite() && amount > 0.).then_some((resource, amount))
    }

    pub(crate) fn drive_rate(&self) -> Option<f64> {
        match self.rate()? {
            (Resource::Drive, rate) => Some(rate),
            _ => None,
        }
    }

    fn label(&self) -> String {
        format!("${:.2} · {}", self.rate().unwrap().1, self.basis())
    }

    fn basis(&self) -> String {
        let kind = match &self.price {
            Price::Replacement { .. } => "Replacement".into(),
            Price::ComparableDrive { model, .. } | Price::ComparableCpu { model, .. } => {
                format!("Comparable · {model}")
            }
            Price::StorageUpgrade(_) | Price::Upgrade { .. } => "Upgrade".into(),
        };
        let date = time::OffsetDateTime::from_unix_timestamp(self.retrieved)
            .unwrap()
            .date();
        format!("{kind} · {} · {date}", self.source)
    }
}

impl Monitor {
    pub fn apply_quotes(
        &mut self,
        hardware: &[Hardware],
        mut offers: Vec<Offer>,
        now: i64,
    ) -> bool {
        offers.retain(|o| o.valid_at(now));
        let proxies: Vec<_> = hardware
            .iter()
            .filter_map(|device| device.comparable_drive(&offers))
            .collect();
        offers.extend(proxies);
        self.apply_matches(hardware, offers, now)
    }

    fn apply_matches(&mut self, hardware: &[Hardware], offers: Vec<Offer>, now: i64) -> bool {
        let mut best: [Option<Offer>; 2] = [None, None];
        let mut drives = std::collections::HashMap::new();
        let priority = |o: &Offer| (now - o.retrieved <= DAY, !o.is_comparable(), o.retrieved);
        for offer in offers {
            if !hardware.iter().any(|h| h.matches(&offer.hardware)) {
                continue;
            }
            let Some((resource, _)) = offer.rate() else {
                continue;
            };
            if matches!(resource, Resource::Drive) {
                for device in hardware {
                    if let Some(mount) = device.mount()
                        && device.holds(&offer.hardware)
                        && self.drive_quotes.get(mount).is_none_or(|old| {
                            old.retrieved <= offer.retrieved
                                && old.drive_priority(now) <= offer.drive_priority(now)
                        })
                        && drives.get(mount).is_none_or(|old: &Offer| {
                            old.drive_priority(now) < offer.drive_priority(now)
                        })
                    {
                        drives.insert(mount.to_owned(), offer.clone());
                    }
                }
                continue;
            }
            let slot = resource as usize;
            if self.quotes[slot]
                .as_ref()
                .is_some_and(|old| old.retrieved > offer.retrieved)
            {
                continue;
            }
            if best[slot]
                .as_ref()
                .is_none_or(|old| priority(&offer) > priority(old))
            {
                best[slot] = Some(offer);
            }
        }
        let mut matched = !drives.is_empty();
        self.drive_quotes.extend(drives);
        for (slot, candidate) in best.into_iter().enumerate() {
            let Some(offer) = candidate else { continue };
            self.quotes[slot] = Some(offer);
            matched = true;
        }
        self.rank();
        matched
    }

    pub fn prices(&self) -> (Option<f64>, Option<f64>) {
        let [cpu, ram] = self
            .quotes
            .each_ref()
            .map(|q| q.as_ref().and_then(Offer::rate).map(|(_, amount)| amount));
        (self.manual.0.or(cpu), self.manual.1.or(ram))
    }

    pub fn drive_label(&self, mount: &Path) -> Option<String> {
        let quote = self.drive_quotes.get(mount)?;
        let basis = match (&quote.hardware, &quote.price) {
            (
                Hardware::Drive {
                    model, capacity_gb, ..
                },
                Price::Replacement { usd },
            ) => format!("Replacement · {model} · ${usd:.2} / {capacity_gb} GB"),
            (
                _,
                Price::ComparableDrive {
                    model,
                    usd,
                    capacity_gb,
                },
            ) => format!("Comparable · {model} · ${usd:.2} / {capacity_gb} GB"),
            (Hardware::Mac { .. }, Price::StorageUpgrade(pair)) => {
                let kind = if quote.is_comparable() {
                    "Comparable upgrade"
                } else {
                    "Upgrade"
                };
                format!(
                    "{kind} · {} GB RAM · (${:.2} − ${:.2}) / ({} − {}) GB",
                    pair.ram_gb, pair.upper_usd, pair.lower_usd, pair.upper_gb, pair.lower_gb
                )
            }
            _ => return None,
        };
        Some(format!(
            "{basis} = ${:.5}/GB · {} · {}",
            quote.drive_rate()?,
            quote.source,
            time::OffsetDateTime::from_unix_timestamp(quote.retrieved)
                .ok()?
                .date()
        ))
    }

    /// The quoted CPU and RAM rates with their basis, ignoring overrides.
    pub fn quotes(&self) -> [Option<(f64, String)>; 2] {
        self.quotes.each_ref().map(|q| {
            let q = q.as_ref()?;
            Some((q.rate()?.1, q.basis()))
        })
    }

    pub fn quote_labels(&self) -> [String; 2] {
        self.quotes.each_ref().map(|q| {
            q.as_ref()
                .map_or_else(|| "Unavailable".into(), Offer::label)
        })
    }
}

// The shared catalog contains only reviewed, in-stock US offers. The same
// envelope on disk prevents another market or currency being read as USD.
#[derive(Serialize, Deserialize)]
pub enum Catalog {
    #[serde(rename = "US-USD")]
    UsUsd(Vec<Offer>),
}

impl Monitor {
    pub fn refresh_due(&self, now: i64, manual: bool) -> bool {
        manual
            || self
                .quotes
                .iter()
                .any(|q| q.as_ref().is_none_or(|o| now - o.retrieved > DAY))
    }

    pub fn refresh_due_for(&self, hardware: &[Hardware], now: i64, manual: bool) -> bool {
        self.refresh_due(now, manual)
            || hardware.iter().any(|device| {
                device.mount().is_some_and(|mount| {
                    self.drive_quotes.get(mount).is_none_or(|quote| {
                        !device.holds(&quote.hardware) || now - quote.retrieved > DAY
                    })
                })
            })
    }

    pub fn load_quotes(&mut self, hardware: &[Hardware], path: &Path, now: i64) {
        let mut offers = Vec::new();
        if hardware.iter().any(|h| matches!(h, Hardware::Mac { .. })) {
            crate::pricify::add_macs(&mut offers);
        }
        if let Ok(bytes) = fs::read(path)
            && let Ok(Catalog::UsUsd(cached)) = serde_json::from_slice(&bytes)
        {
            offers.extend(cached);
        }
        // Saved matches are not a representative market sample.
        offers.retain(|o| o.valid_at(now));
        self.apply_matches(hardware, offers, now);
    }

    pub fn refresh(
        &mut self,
        hardware: &[Hardware],
        path: &Path,
        response: Result<Vec<Offer>, &'static str>,
        now: i64,
    ) -> Result<(), &'static str> {
        let offers = response?;
        if !self.apply_quotes(hardware, offers, now) {
            return Err("No matching updates");
        }
        let save = || -> std::io::Result<()> {
            let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
            fs::create_dir_all(parent)?;
            let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
            let saved = self
                .quotes
                .iter()
                .flatten()
                .chain(self.drive_quotes.values())
                .cloned()
                .collect();
            serde_json::to_writer(&mut tmp, &Catalog::UsUsd(saved))?;
            tmp.persist(path)?;
            Ok(())
        };
        save().map_err(|_| "Could not save prices")
    }
}
