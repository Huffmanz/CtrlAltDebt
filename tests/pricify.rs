use ctrl_alt_debt::{Monitor, prices::*, pricify};
use serde_json::json;

const NOW: i64 = 1_800_000_000;
fn weekly(site: &str, products: serde_json::Value) -> Vec<Offer> {
    let data = json!({"site":site,"currency":"USD","license":"CC BY 4.0","to":"2026-12-06","products":products});
    pricify::convert(site, &data.to_string().into_bytes()).unwrap()
}

#[test]
fn weekly_cpu_matches_windows_brand_but_preserves_suffix_stock_and_date() {
    let offers = weekly(
        "cpu.live",
        json!([
            {"maker":"AMD","model":"Ryzen 7 9700X3D","category":"cpu","typical_price_end":500,"retailers_in_stock_end":1},
            {"maker":"AMD","model":"Ryzen 7 9700X","category":"cpu","typical_price_end":20,"retailers_in_stock_end":0},
            {"maker":"AMD","model":"Ryzen 7 9700X","category":"cpu","typical_price_end":284,"retailers_in_stock_end":6}
        ]),
    );
    let mut m = Monitor::new(1);
    m.apply_quotes(
        &[Hardware::Cpu {
            vendor: "AuthenticAMD".into(),
            model: "AMD Ryzen 7 9700X 8-Core Processor".into(),
        }],
        offers,
        NOW,
    );
    assert_eq!(m.prices(), (Some(284.), None));
    assert!(m.quote_labels()[0].contains("2026-12-06"));
    assert!(m.quote_labels()[0].contains("Pricify"));
}

#[test]
fn only_an_identified_kit_prices_ram() {
    let offers = weekly(
        "rams.live",
        json!([{
            "maker":"PNY","name":"PNY 32GB (2x16GB) DDR4-3200 CL22 SO-DIMM","category":"ram",
            "part_number":"MN32GK2","retailers_in_stock_end":2,"typical_price_end":160.0
        }]),
    );
    let mut m = Monitor::new(1);
    let kit = |modules| Hardware::Kit {
        part: "MN32GK2".into(),
        modules,
        module_gb: 16,
        memory_type: 26,
        speed: 3200,
        form: 12,
    };
    assert!(!m.apply_quotes(&[kit(1)], offers.clone(), NOW));
    m.apply_quotes(&[kit(2)], offers, NOW);
    assert_eq!(m.prices().1, Some(5.));
}

#[test]
fn reviewed_mac_uses_weekly_proxy_and_separately_dated_upgrade() {
    let mut m = Monitor::new(1);
    let hardware = [Hardware::Mac {
        model: "Mac16,7".into(),
        chip: "Apple M4 Pro".into(),
        cpu_cores: 14,
        gpu_cores: 20,
        variant: "MX2X3LL/A".into(),
        ssd: "APPLE SSD AP0512Z".into(),
        ram_gb: 24,
    }];
    let temp = tempfile::tempdir().unwrap();
    m.load_quotes(&hardware, &temp.path().join("empty.json"), NOW);
    assert_eq!(m.prices(), (None, Some(400. / 24.)));
    let offers = weekly(
        "cpu.live",
        json!([{"maker":"AMD","model":"Ryzen 9 9950X","category":"cpu","typical_price_end":520,"retailers_in_stock_end":2}]),
    );
    m.apply_quotes(&hardware, offers, NOW);
    assert_eq!(m.prices(), (Some(520.), Some(400. / 24.)));
    assert!(m.quote_labels()[0].contains("Comparable"));
    assert!(m.quote_labels()[1].contains("2026-02-06"));
}

#[test]
fn weekly_drive_quote_is_local_to_matching_mount_and_survives_offline() {
    use ctrl_alt_debt::{DrivePrice, Footprint};
    use std::path::PathBuf;
    let offers = weekly(
        "hdd.live",
        json!([{
            "maker":"Seagate","name":"Seagate IronWolf 8TB 7200 RPM SATA","category":"hdd",
            "part_number":"ST8000VN004","retailers_in_stock_end":4,"typical_price_end":320.
        }]),
    );
    let drive = PathBuf::from("D:/");
    let hardware = [Hardware::Drive {
        model: "ST8000VN004-2M2101".into(),
        media: "HDD".into(),
        interface: "SATA".into(),
        capacity_gb: 8002,
        mount: drive.clone(),
    }];
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("quotes.json");
    Monitor::new(1)
        .refresh(&hardware, &path, Ok(offers), NOW)
        .unwrap();
    let mut m = Monitor::new(1);
    m.load_quotes(&hardware, &path, NOW + 86400);
    m.sample(
        std::time::Duration::ZERO,
        vec![ctrl_alt_debt::Reading {
            origin: ctrl_alt_debt::Origin::Mac("/A.app/Contents/A".into()),
            pid: 1,
            started: Some(1),
            name: "A".into(),
            cpu_time: None,
            ram_bytes: None,
            ram_approximate: false,
        }],
    );
    m.set_footprint(
        "/A.app",
        Footprint {
            drives: [(drive.clone(), 100_000_000_000), ("E:/".into(), 1000)].into(),
            incomplete: false,
        },
    );
    assert_eq!(m.apps()[0].storage.estimate.value, Some(4.));
    assert!(m.apps()[0].storage.estimate.partial);
    m.set_drive_price(
        drive.clone(),
        DrivePrice {
            usd: "80".into(),
            capacity_gb: "8000".into(),
        },
    );
    assert_eq!(m.apps()[0].storage.estimate.value, Some(1.));
    m.set_drive_price(drive, DrivePrice::default());
    assert_eq!(m.apps()[0].storage.estimate.value, Some(4.));
}

#[test]
fn intel_generation_prefix_and_trademarks_do_not_hide_the_sku() {
    let offers = weekly(
        "cpu.live",
        json!([{"maker":"Intel","model":"Core i7-14700KF","category":"cpu","typical_price_end":350,"retailers_in_stock_end":3}]),
    );
    let mut m = Monitor::new(1);
    m.apply_quotes(
        &[Hardware::Cpu {
            vendor: "GenuineIntel".into(),
            model: "14th Gen Intel(R) Core(TM) i7-14700KF".into(),
        }],
        offers,
        NOW,
    );
    assert_eq!(m.prices().0, Some(350.));
}

#[test]
fn fresh_live_prices_do_not_prevent_a_missing_or_stale_drive_refresh() {
    let mut m = Monitor::new(1);
    let cpu = Hardware::Cpu {
        vendor: "AMD".into(),
        model: "Test".into(),
    };
    let ram = Hardware::Kit {
        part: "Test".into(),
        modules: 2,
        module_gb: 16,
        memory_type: 34,
        speed: 6000,
        form: 8,
    };
    let drive = Hardware::Drive {
        model: "Test".into(),
        media: "SSD".into(),
        interface: "NVME".into(),
        capacity_gb: 1000,
        mount: "D:/".into(),
    };
    let parts = [cpu, ram, drive];
    let quote = |index: usize, retrieved| Offer {
        hardware: parts[index].clone(),
        retrieved,
        source: "Test".into(),
        price: Price::Replacement { usd: 100. },
    };
    m.apply_quotes(&parts, vec![quote(0, NOW), quote(1, NOW)], NOW);
    assert!(!m.refresh_due_for(&parts[..2], NOW, false));
    assert!(m.refresh_due_for(&parts, NOW, false));
    m.apply_quotes(&parts, vec![quote(2, NOW - 86401)], NOW);
    assert!(m.refresh_due_for(&parts, NOW, false));
    m.apply_quotes(&parts, vec![quote(2, NOW)], NOW);
    assert!(!m.refresh_due_for(&parts, NOW, false));
}
