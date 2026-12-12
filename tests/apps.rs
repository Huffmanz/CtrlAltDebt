use ctrl_alt_debt::{Footprint, Monitor, Origin, Reading};
use std::time::Duration;

fn process(pid: u32, path: &str, cpu_ms: u64, mb: u64) -> Reading {
    Reading {
        pid,
        started: Some(1),
        name: path.rsplit('/').next().unwrap().into(),
        origin: Origin::Mac(path.into()),
        cpu_time: Some(Duration::from_millis(cpu_ms)),
        ram_bytes: Some(mb * 1_000_000),
        ram_approximate: false,
    }
}

#[test]
fn nested_helpers_count_once_and_unmatched_processes_stay_separate() {
    let mut monitor = Monitor::new(2);
    monitor.set_prices("400", "10");
    for second in 0..=1 {
        monitor.sample(Duration::from_secs(second), vec![
            process(2, "/Applications/Browser.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper", second * 250, 500),
            process(1, "/Applications/Browser.app/Contents/MacOS/Browser", second * 500, 1000),
            process(3, "/usr/bin/Helper", 0, 3000),
        ]);
    }
    assert_eq!(monitor.apps().len(), 1);
    let app = &monitor.apps()[0];
    assert_eq!(app.name, "Browser");
    assert_eq!(app.processes.len(), 2);
    assert_eq!(app.usage.cpu_share, Some(0.375));
    assert_eq!(app.usage.ram_bytes, Some(1_500_000_000));
    assert_eq!(app.usage.value, Some(165.0));
    assert_eq!(monitor.unmatched().len(), 1);
    assert_eq!(monitor.unmatched()[0].process.pid, 3);
}

#[test]
fn windows_groups_by_window_owner_path_and_related_helpers() {
    let mut monitor = Monitor::new(2);
    let windows = |pid, path: &str, parent, has_window| Reading {
        origin: Origin::Windows {
            path: path.into(),
            parent,
            has_window,
        },
        ..process(pid, path, 0, 100)
    };
    monitor.sample(
        Duration::ZERO,
        vec![
            windows(1, r"C:\Editor\Editor.exe", 0, true),
            windows(2, r"C:\Editor\Helper.exe", 1, false),
            windows(3, r"c:\editor\editor.exe", 1, false),
            windows(4, r"C:\Tools\Editor.exe", 1, false),
            windows(6, r"C:\Editor\Utility.exe", 1, false),
            windows(5, r"C:\Windows\System32\service.exe", 0, false),
        ],
    );
    assert_eq!(monitor.apps().len(), 1);
    assert_eq!(monitor.apps()[0].name, "Editor");
    assert_eq!(monitor.apps()[0].usage.ram_bytes, Some(300_000_000));
    assert_eq!(monitor.unmatched().len(), 3);
}

#[test]
fn new_resident_memory_helper_keeps_known_usage_and_marks_partial_until_sampled() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("100", "10");
    let main = |ms| process(1, "/A.app/Contents/A", ms, 100);
    let helper = || Reading {
        ram_approximate: true,
        ..process(2, "/A.app/Contents/Worker", 0, 900)
    };
    monitor.sample(Duration::ZERO, vec![main(0)]);
    monitor.sample(Duration::from_secs(1), vec![main(500), helper()]);
    let usage = &monitor.apps()[0].usage;
    assert!(usage.ram_approximate);
    assert_eq!(usage.value, Some(60.0));
    assert!(usage.partial);
    monitor.set_prices("", "10");
    assert!(!monitor.apps()[0].usage.partial);
    assert_eq!(monitor.apps()[0].usage.value, Some(10.0));
}

#[test]
fn filtered_selection_stays_in_place_with_fresh_details_while_others_reorder() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("", "10");
    let snapshot = |a, b, c| {
        vec![
            process(1, "/Alpha.app/Contents/A", 0, a),
            process(2, "/Beta.app/Contents/B", 0, b),
            process(3, "/Gamma.app/Contents/C", 0, c),
            process(4, "/Other.app/Contents/D", 0, 5000),
        ]
    };
    monitor.sample(Duration::ZERO, snapshot(300, 200, 100));
    monitor.set_filter("A");
    monitor.toggle(1);
    monitor.sample(Duration::from_secs(1), snapshot(100, 400, 300));
    let rows = monitor.visible_apps();
    assert_eq!(
        rows.iter().map(|app| app.name.as_str()).collect::<Vec<_>>(),
        ["Gamma", "Beta", "Alpha"]
    );
    assert_eq!(monitor.selected().unwrap().usage.value, Some(4.0));
    monitor.toggle(1);
    assert_eq!(monitor.visible_apps()[0].name, "Beta");
    assert!(monitor.selected().is_none());
    monitor.toggle(0);
    monitor.sample(Duration::from_secs(2), vec![]);
    assert!(monitor.selected().is_none());
}

#[test]
fn staggered_helpers_share_one_cpu_window() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("400", "");
    let main = |ms| process(1, "/A.app/Contents/A", ms, 0);
    let helper = |ms| process(2, "/A.app/Contents/Helper", ms, 0);
    monitor.sample(Duration::ZERO, vec![main(0)]);
    monitor.sample(Duration::from_secs(4), vec![main(4000), helper(0)]);
    monitor.sample(Duration::from_secs(5), vec![main(4000), helper(1000)]);
    let app = &monitor.apps()[0];
    assert_eq!(app.usage.cpu_usd, Some(400.0));
    assert_eq!(app.processes[1].usage.cpu_usd, Some(80.0));
}

#[test]
fn cached_install_bytes_are_repriced_per_drive_before_rounding() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("", "1");
    let sample = || vec![process(1, "/A.app/Contents/A", 0, 4)];
    monitor.sample(Duration::ZERO, sample());
    assert_eq!(monitor.apps()[0].storage.estimate.value, None);
    monitor.set_footprint(
        "/A.app",
        Footprint {
            drives: [("SSD".into(), 20_000_000), ("HDD".into(), 80_000_000)].into(),
            incomplete: false,
        },
    );
    monitor.set_drive_price(
        "SSD".into(),
        ctrl_alt_debt::DrivePrice {
            usd: "100".into(),
            capacity_gb: "500".into(),
        },
    );
    monitor.set_drive_price(
        "HDD".into(),
        ctrl_alt_debt::DrivePrice {
            usd: "50".into(),
            capacity_gb: "1000".into(),
        },
    );
    monitor.sample(Duration::from_secs(1), sample());
    let app = &monitor.apps()[0];
    assert_eq!(app.storage.bytes, Some(100_000_000));
    assert_eq!(
        format!("{:.3}", app.storage.estimate.value.unwrap()),
        "0.008"
    );
    assert_eq!(format!("{:.3}", app.combined.value.unwrap()), "0.012");
    monitor.set_drive_price(
        "HDD".into(),
        ctrl_alt_debt::DrivePrice {
            usd: "50".into(),
            capacity_gb: "0".into(),
        },
    );
    assert!(monitor.apps()[0].storage.estimate.partial);
    assert_eq!(monitor.apps()[0].storage.estimate.value, Some(0.004));
}

#[test]
fn completeness_depends_on_the_active_sort() {
    use ctrl_alt_debt::Ranking;
    let mut monitor = Monitor::new(1);
    monitor.set_prices("", "10");
    monitor.sample(
        Duration::ZERO,
        vec![
            process(1, "/A.app/Contents/A", 0, 9000),
            process(2, "/B.app/Contents/B", 0, 50),
            process(3, "/C.app/Contents/C", 0, 500),
        ],
    );
    monitor.set_drive_price(
        "SSD".into(),
        ctrl_alt_debt::DrivePrice {
            usd: "100".into(),
            capacity_gb: "100".into(),
        },
    );
    for (id, bytes, incomplete) in [("/A.app", 50_000_000_000, true), ("/B.app", 0, false)] {
        monitor.set_footprint(
            id,
            Footprint {
                drives: [("SSD".into(), bytes)].into(),
                incomplete,
            },
        );
    }
    let order = |m: &Monitor| m.apps().iter().map(|a| a.name.as_str()).collect::<String>();
    assert_eq!(order(&monitor), "ACB");
    monitor.set_ranking(Ranking::Storage);
    assert_eq!(order(&monitor), "BAC");
    monitor.set_ranking(Ranking::Combined);
    assert_eq!(order(&monitor), "BAC");
    assert!(monitor.apps()[2].combined.partial);
    assert_eq!(monitor.apps()[2].combined.value, Some(5.));
}

#[test]
fn assigned_folders_only_count_install_files_once() {
    use std::fs;
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ctrl-alt-debt-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for dir in ["bin", "Saves", "Mods", "Cache", "Documents", "User Data"] {
        fs::create_dir(root.join(dir)).unwrap();
        fs::write(root.join(dir).join("file"), b"abc").unwrap();
    }
    fs::create_dir_all(root.join("Mods/Pack")).unwrap();
    fs::write(root.join("Mods/Pack/extra"), b"ignored").unwrap();
    fs::write(root.join("game.sav"), b"ignored").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("bin/file"), root.join("link")).unwrap();
        std::os::unix::fs::symlink(root.join("Mods"), root.join("alias")).unwrap();
    }
    let mut monitor = Monitor::new(1);
    monitor.sample(Duration::ZERO, vec![process(1, "/A.app/Contents/A", 0, 1)]);
    monitor.set_footprint(
        "/A.app",
        Footprint::scan(&[
            root.join("bin"),
            root.clone(),
            root.join("Mods/Pack"),
            #[cfg(unix)]
            root.join("alias/Pack"),
            root.join("missing"),
        ]),
    );
    fs::remove_dir_all(root).unwrap();
    let drive = monitor.apps()[0].storage.drives[0].drive.clone();
    monitor.set_drive_price(
        drive,
        ctrl_alt_debt::DrivePrice {
            usd: "100".into(),
            capacity_gb: "500".into(),
        },
    );
    let storage = &monitor.apps()[0].storage;
    assert_eq!(storage.bytes, Some(3));
    assert_eq!(storage.drives.len(), 1);
    assert!(storage.estimate.partial);
}

#[test]
fn clearing_the_selected_install_keeps_details_below_complete_rows() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("", "1");
    monitor.sample(
        Duration::ZERO,
        vec![
            process(1, "/A.app/Contents/A", 0, 500),
            process(2, "/B.app/Contents/B", 0, 100),
        ],
    );
    monitor.set_drive_price(
        "SSD".into(),
        ctrl_alt_debt::DrivePrice {
            usd: "100".into(),
            capacity_gb: "100".into(),
        },
    );
    for id in ["/A.app", "/B.app"] {
        monitor.set_footprint(
            id,
            Footprint {
                drives: [("SSD".into(), 100)].into(),
                incomplete: false,
            },
        );
    }
    monitor.set_ranking(ctrl_alt_debt::Ranking::Combined);
    monitor.toggle(0);
    monitor.set_footprint("/A.app", Footprint::default());
    assert_eq!(monitor.selected().unwrap().name, "A");
    assert_eq!(monitor.visible_apps()[0].name, "B");
}

#[test]
fn running_tab_counts_all_apps_and_distinguishes_missing_prices_from_zero() {
    let mut monitor = Monitor::new(1);
    let reading = |pid, name: &str, ram_bytes| Reading {
        origin: Origin::Mac(format!("/Applications/{name}.app/Contents/MacOS/{name}")),
        pid,
        started: Some(1),
        name: name.into(),
        cpu_time: None,
        ram_bytes,
        ram_approximate: false,
    };
    monitor.sample(
        Duration::ZERO,
        vec![
            reading(1, "One", Some(1_000_000_000)),
            reading(2, "Two", Some(2_000_000_000)),
            reading(3, "Three", None),
        ],
    );
    assert_eq!(monitor.running_tab().value, None);
    monitor.set_prices("", "10");
    monitor.set_filter("One");
    let sum = monitor.running_tab();
    assert_eq!(sum.value, Some(30.));
    assert!(sum.partial);
}
