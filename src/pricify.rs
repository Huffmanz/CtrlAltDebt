//! Convert the CC BY weekly releases only. No tracker pages or private APIs.
use crate::prices::{Hardware, Offer, Price};
use regex_lite::Regex;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Release {
    site: String,
    currency: String,
    license: String,
    to: String,
    products: Vec<Product>,
}

#[derive(Deserialize)]
struct Product {
    category: String,
    name: Option<String>,
    part_number: Option<String>,
    maker: String,
    model: Option<String>,
    typical_price_end: Option<f64>,
    retailers_in_stock_end: u32,
}

fn week_end(date: &str) -> Option<i64> {
    let mut fields = date.split('-');
    let year = fields.next()?.parse().ok()?;
    let month = fields.next()?.parse::<u8>().ok()?.try_into().ok()?;
    let day = fields.next()?.parse().ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;
    fields
        .next()
        .is_none()
        .then(|| date.midnight().assume_utc().unix_timestamp())
}

pub fn convert(site: &str, bytes: &[u8]) -> Result<Vec<Offer>, &'static str> {
    let release: Release = serde_json::from_slice(bytes).map_err(|_| "Invalid Pricify release")?;
    if release.site != site || release.currency != "USD" || release.license != "CC BY 4.0" {
        return Err("Unexpected Pricify feed");
    }
    let retrieved = week_end(&release.to).ok_or("Invalid week ending date")?;
    let mut offers = Vec::new();
    for p in release.products {
        let Some(usd) = p.typical_price_end.filter(|v| *v > 0.) else {
            continue;
        };
        if p.retailers_in_stock_end == 0 {
            continue;
        }
        let hardware = match (site, p.category.as_str()) {
            ("cpu.live", "cpu") => {
                let vendor = match p.maker.as_str() {
                    "AMD" => "AuthenticAMD",
                    "Intel" => "GenuineIntel",
                    _ => continue,
                };
                let Some(model) = p.model.filter(|m| !m.trim().is_empty()) else {
                    continue;
                };
                Hardware::Cpu {
                    vendor: vendor.into(),
                    model,
                }
            }
            ("ssd.live", "ssd") | ("hdd.live", "hdd") => {
                let Some(drive) = p.drive() else { continue };
                drive
            }
            ("rams.live", "ram") => {
                let Some(kit) = p.kit() else { continue };
                kit
            }
            _ => continue,
        };
        offers.push(Offer {
            hardware,
            price: Price::Replacement { usd },
            retrieved,
            source: "Pricify weekly".into(),
        });
    }
    if site == "cpu.live" {
        add_macs(&mut offers);
    }
    Ok(offers)
}

// Windows exposes decorated processor brand strings. Strip branding and
// clock/core annotations only, never SKU suffixes like K, F or X3D.
pub(crate) fn cpu_name(name: &str) -> String {
    static DECORATIONS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\(r\)|\(tm\)|^(?:\d+th gen )?(?:amd|intel)|\s+\d+-core processor$|\s+cpu( @ .*)?$|\s+@ .*"
        ).unwrap()
    });
    DECORATIONS
        .replace_all(name.trim(), "")
        .split_whitespace()
        .collect::<String>()
        .to_ascii_lowercase()
}

impl Product {
    fn kit(&self) -> Option<Hardware> {
        static KIT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)\b(\d+)GB \((\d+)x(\d+)GB\) DDR([45])-(\d+)\b").unwrap()
        });
        let name = self.name.as_ref()?.to_ascii_uppercase();
        let caps = KIT.captures(&name)?;
        let modules: u32 = caps[2].parse().ok()?;
        let module_gb: u32 = caps[3].parse().ok()?;
        if modules.checked_mul(module_gb)? != caps[1].parse::<u32>().ok()? || name.contains("RDIMM")
        {
            return None;
        }
        Some(Hardware::Kit {
            part: self.part_number.clone().filter(|s| !s.trim().is_empty())?,
            modules,
            module_gb,
            memory_type: if &caps[4] == "4" { 26 } else { 34 },
            speed: caps[5].parse().ok()?,
            form: if name.contains("SO-DIMM") || name.contains("SODIMM") {
                12
            } else {
                8
            },
        })
    }
}

#[derive(Deserialize)]
struct MacPair {
    model: String,
    chip: String,
    cpu_cores: u32,
    gpu_cores: u32,
    ssd: String,
    comparable_cpu: String,
    source: String,
    date: String,
    lower_gb: u32,
    upper_gb: u32,
    lower_usd: f64,
    upper_usd: f64,
    storage: crate::prices::StorageUpgrade,
    variants: Vec<(String, u32)>,
}

pub(crate) fn add_macs(offers: &mut Vec<Offer>) {
    let pairs: Vec<MacPair> =
        serde_json::from_str(include_str!("../catalog/mac.json")).expect("reviewed Mac pairs");
    for pair in pairs {
        let cpu = Hardware::Cpu {
            vendor: "AuthenticAMD".into(),
            model: pair.comparable_cpu.clone(),
        };
        let proxy = offers.iter().find(|o| o.hardware == cpu).cloned();
        for (variant, ram_gb) in pair.variants {
            let hardware = Hardware::Mac {
                model: pair.model.clone(),
                chip: pair.chip.clone(),
                cpu_cores: pair.cpu_cores,
                gpu_cores: pair.gpu_cores,
                ssd: pair.ssd.clone(),
                variant,
                ram_gb,
            };
            if let Some(Offer {
                price: Price::Replacement { usd },
                source,
                retrieved,
                ..
            }) = &proxy
            {
                offers.push(Offer {
                    hardware: hardware.clone(),
                    price: Price::ComparableCpu {
                        model: pair.comparable_cpu.clone(),
                        usd: *usd,
                    },
                    source: source.clone(),
                    retrieved: *retrieved,
                });
            }
            offers.push(Offer {
                hardware: hardware.clone(),
                price: Price::StorageUpgrade(pair.storage.clone()),
                source: pair.source.clone(),
                retrieved: week_end(&pair.date).expect("reviewed list date"),
            });
            offers.push(Offer {
                hardware,
                price: Price::Upgrade {
                    lower_gb: pair.lower_gb,
                    upper_gb: pair.upper_gb,
                    lower_usd: pair.lower_usd,
                    upper_usd: pair.upper_usd,
                },
                source: pair.source.clone(),
                retrieved: week_end(&pair.date).expect("reviewed list date"),
            });
        }
    }
}

impl Product {
    fn drive(&self) -> Option<Hardware> {
        static SIZE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\b(\d+(?:\.\d+)?)(TB|GB)\b").unwrap());
        let name = self.name.as_ref()?.to_ascii_uppercase();
        let size = SIZE.captures(&name)?;
        let gb = size[1].parse::<f64>().ok()? * if &size[2] == "TB" { 1000. } else { 1. };
        let interface = if name.contains("NVME") {
            "NVME"
        } else if name.contains("SATA") {
            "SATA"
        } else {
            return None;
        };
        let mut model = self.part_number.clone().filter(|s| !s.trim().is_empty())?;
        if self.maker == "Samsung" && interface == "NVME" && !name.contains("HEATSINK") {
            model = format!(
                "Samsung SSD {} {}{}",
                self.model.as_ref()?,
                &size[1],
                &size[2]
            );
        }
        Some(Hardware::Drive {
            model,
            media: self.category.to_ascii_uppercase(),
            interface: interface.into(),
            capacity_gb: gb as u64,
            mount: Default::default(),
        })
    }
}

pub const SITES: [&str; 4] = ["cpu.live", "rams.live", "ssd.live", "hdd.live"];

pub fn url(site: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/pricify-ai/pc-hardware-prices/main/latest/json/{site}.json"
    )
}
