use ctrl_alt_debt::{Monitor, Origin, Reading, prices::*};
use std::time::Duration;

const NOW: i64 = 1_800_000_000;
fn mac() -> Hardware {
    Hardware::Mac {
        model: "MacTest,1".into(),
        chip: "Test Pro".into(),
        cpu_cores: 12,
        gpu_cores: 18,
        variant: "Test/A".into(),
        ssd: "SSD512".into(),
        ram_gb: 16,
    }
}

fn offer(price: Price) -> Offer {
    Offer {
        hardware: mac(),
        source: "Test retailer".into(),
        retrieved: NOW,
        price,
    }
}

#[test]
fn upgrade_and_reviewed_comparable_reprice_an_existing_app_under_overrides() {
    let mut m = Monitor::new(1);
    for second in 0..=1 {
        m.sample(
            Duration::from_secs(second),
            vec![Reading {
                origin: Origin::Mac("/Editor.app/Contents/Editor".into()),
                name: "Editor".into(),
                pid: 1,
                started: Some(1),
                cpu_time: Some(Duration::from_millis(second * 500)),
                ram_bytes: Some(2_000_000_000),
                ram_approximate: false,
            }],
        );
    }
    m.set_prices("100", "");
    m.apply_quotes(
        &[mac()],
        vec![
            offer(Price::ComparableCpu {
                model: "Proxy".into(),
                usd: 300.,
            }),
            offer(Price::Upgrade {
                lower_gb: 16,
                upper_gb: 32,
                lower_usd: 900.,
                upper_usd: 1060.,
            }),
        ],
        NOW,
    );
    assert_eq!(m.heading(), "Live value");
    assert_eq!(m.apps()[0].usage.value, Some(70.));
    m.set_prices("", "5");
    assert_eq!(m.apps()[0].usage.value, Some(160.));
    m.set_prices("", "");
    assert_eq!(m.apps()[0].usage.value, Some(170.));
    let [cpu, ram] = m.quote_labels();
    assert!(cpu.contains("Comparable") && cpu.contains("Proxy"));
    assert!(ram.contains("Upgrade") && ram.contains("Test retailer") && ram.contains("2027-01-15"));
}

#[test]
fn replacement_beats_comparable_and_kit_price_uses_rated_capacity() {
    let cpu = Hardware::Cpu {
        vendor: "Test".into(),
        model: "Fast 5X".into(),
    };
    let kit = Hardware::Kit {
        part: "A1".into(),
        modules: 2,
        module_gb: 16,
        memory_type: 34,
        speed: 6000,
        form: 8,
    };
    let mut m = Monitor::new(1);
    m.apply_quotes(
        &[cpu.clone(), kit.clone()],
        vec![
            Offer {
                hardware: cpu.clone(),
                ..offer(Price::Replacement { usd: 250. })
            },
            Offer {
                hardware: cpu,
                ..offer(Price::ComparableCpu {
                    model: "Other".into(),
                    usd: 200.,
                })
            },
            Offer {
                hardware: kit,
                ..offer(Price::Replacement { usd: 128. })
            },
        ],
        NOW,
    );
    assert_eq!(m.prices(), (Some(250.), Some(4.)));
    assert!(m.quote_labels()[1].contains("Replacement"));
}

#[test]
fn reject_wrong_configuration_nonpositive_delta_and_whole_mac_prices() {
    let mut m = Monitor::new(1);
    m.apply_quotes(
        &[mac()],
        vec![
            offer(Price::Replacement { usd: 2000. }),
            offer(Price::Upgrade {
                lower_gb: 8,
                upper_gb: 32,
                lower_usd: 800.,
                upper_usd: 1100.,
            }),
            offer(Price::Upgrade {
                lower_gb: 16,
                upper_gb: 32,
                lower_usd: 900.,
                upper_usd: 800.,
            }),
        ],
        NOW,
    );
    assert_eq!(m.heading(), "Unpriced");
}

#[test]
fn cached_quotes_survive_offline_relaunch_and_partial_refresh_without_resetting_age() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prices.json");
    let hardware = [mac()];
    let mut m = Monitor::new(1);
    assert!(m.refresh_due(NOW, false));
    m.refresh(
        &hardware,
        &path,
        Ok(vec![offer(Price::ComparableCpu {
            model: "Proxy".into(),
            usd: 300.,
        })]),
        NOW,
    )
    .unwrap();
    assert_eq!(m.heading(), "CPU value");
    assert!(m.refresh_due(NOW, false));
    m.refresh(
        &hardware,
        &path,
        Ok(vec![offer(Price::Upgrade {
            lower_gb: 16,
            upper_gb: 32,
            lower_usd: 700.,
            upper_usd: 860.,
        })]),
        NOW,
    )
    .unwrap();
    assert!(!m.refresh_due(NOW + 86400, false));
    assert!(m.refresh_due(NOW + 86400, true));
    assert!(m.refresh_due(NOW + 86401, false));
    let labels = m.quote_labels();
    assert!(
        m.refresh(&hardware, &path, Err("Offline"), NOW + 86401)
            .is_err()
    );
    let mut reopened = Monitor::new(1);
    reopened.load_quotes(&hardware, &path, NOW + 900000);
    assert_eq!(reopened.quote_labels(), labels);
    assert_eq!(reopened.prices(), (Some(300.), Some(10.)));
    assert!(reopened.refresh_due(NOW + 900000, false));
    let mut other = Monitor::new(1);
    other.load_quotes(&[], &path, NOW + 900000);
    assert_eq!(other.heading(), "Unpriced");
}

#[test]
fn an_obsolete_replacement_cannot_hide_a_newer_comparable() {
    let hardware = [Hardware::Cpu {
        vendor: "Test".into(),
        model: "Fast 5X".into(),
    }];
    let cpu = |price, retrieved| Offer {
        hardware: hardware[0].clone(),
        retrieved,
        ..offer(price)
    };
    let proxy = |usd| Price::ComparableCpu {
        model: "Proxy".into(),
        usd,
    };
    let mut m = Monitor::new(1);
    m.apply_quotes(&hardware, vec![cpu(proxy(100.), NOW)], NOW);
    m.apply_quotes(
        &hardware,
        vec![
            cpu(Price::Replacement { usd: 150. }, NOW - 100),
            cpu(proxy(120.), NOW + 100),
        ],
        NOW + 100,
    );
    assert_eq!(m.prices(), (Some(120.), None));
}
