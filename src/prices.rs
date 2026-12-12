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
    ComparableCpu {
        model: String,
        usd: f64,
    },
    Upgrade {
        lower_gb: u32,
        upper_gb: u32,
        lower_usd: f64,
        upper_usd: f64,
    },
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
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Cpu { vendor, model },
                Self::Cpu {
                    vendor: v,
                    model: m,
                },
            ) => vendor == v && crate::pricify::cpu_name(model) == crate::pricify::cpu_name(m),
            (
                Self::Drive {
                    model,
                    media,
                    interface,
                    capacity_gb,
                    ..
                },
                Self::Drive {
                    model: part,
                    media: kind,
                    interface: bus,
                    capacity_gb: gb,
                    ..
                },
            ) => {
                media == kind
                    && interface == bus
                    // Device sizes include a small surplus over the rated decimal capacity.
                    && capacity_gb.abs_diff(*gb) <= gb / 200
                    && (model.eq_ignore_ascii_case(part)
                        || (part.starts_with("ST")
                            && model.split_once('-').is_some_and(|(base, _)| base == part)))
            }
            _ => self == other,
        }
    }
}

impl Offer {
    fn rate(&self) -> Option<(Resource, f64)> {
        let (resource, amount) = match (&self.hardware, &self.price) {
            (Hardware::Drive { capacity_gb, .. }, Price::Replacement { usd }) => {
                (Resource::Drive, usd / *capacity_gb as f64)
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
        let kind = match &self.price {
            Price::Replacement { .. } => "Replacement".into(),
            Price::ComparableCpu { model, .. } => format!("Comparable · {model}"),
            Price::Upgrade { .. } => "Upgrade".into(),
        };
        let date = time::OffsetDateTime::from_unix_timestamp(self.retrieved)
            .unwrap()
            .date();
        format!(
            "${:.2} · {kind} · {} · {date}",
            self.rate().unwrap().1,
            self.source
        )
    }
}

impl Monitor {
    pub fn apply_quotes(&mut self, hardware: &[Hardware], offers: Vec<Offer>, now: i64) -> bool {
        let mut matched = false;
        let mut best: [Option<Offer>; 2] = [None, None];
        for offer in offers {
            if !hardware.iter().any(|h| h.matches(&offer.hardware))
                || offer.source.trim().is_empty()
                || !(1..=now).contains(&offer.retrieved)
            {
                continue;
            }
            let Some((resource, _)) = offer.rate() else {
                continue;
            };
            if matches!(resource, Resource::Drive) {
                for device in hardware {
                    if let Hardware::Drive { mount, .. } = device
                        && device.matches(&offer.hardware)
                        && self
                            .drive_quotes
                            .get(mount)
                            .is_none_or(|old| old.retrieved <= offer.retrieved)
                    {
                        self.drive_quotes.insert(mount.clone(), offer.clone());
                        matched = true;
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
            let priority = |o: &Offer| {
                (
                    now - o.retrieved <= DAY,
                    !matches!(o.price, Price::ComparableCpu { .. }),
                    o.retrieved,
                )
            };
            if best[slot]
                .as_ref()
                .is_none_or(|old| priority(&offer) > priority(old))
            {
                best[slot] = Some(offer);
            }
        }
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
        let Hardware::Drive {
            model, capacity_gb, ..
        } = &quote.hardware
        else {
            return None;
        };
        let Price::Replacement { usd } = &quote.price else {
            return None;
        };
        Some(format!(
            "Replacement · {model} · ${usd:.2} / {capacity_gb} GB = ${:.5}/GB · {} · {}",
            quote.drive_rate()?,
            quote.source,
            time::OffsetDateTime::from_unix_timestamp(quote.retrieved)
                .ok()?
                .date()
        ))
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
        self.refresh_due(now,manual) || hardware.iter().any(|device| {
            matches!(device, Hardware::Drive {mount,..} if self.drive_quotes.get(mount)
                .is_none_or(|quote| !device.matches(&quote.hardware) || now - quote.retrieved > DAY))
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
        self.apply_quotes(hardware, offers, now);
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
