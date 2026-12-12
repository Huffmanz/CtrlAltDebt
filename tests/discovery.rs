use ctrl_alt_debt::{Monitor, Origin, Reading};
use std::{path::PathBuf, time::Duration};

fn mac(pid: u32, path: &str) -> Reading {
    Reading {
        pid,
        started: Some(1),
        name: "App".into(),
        origin: Origin::Mac(path.into()),
        cpu_time: None,
        ram_bytes: None,
        ram_approximate: false,
    }
}

#[test]
fn outer_mac_bundle_is_scanned_once_even_with_nested_helpers() {
    let mut monitor = Monitor::new(1);
    let sample = || {
        vec![
            mac(1, "/Applications/Writer.app/Contents/MacOS/Writer"),
            mac(
                2,
                "/Applications/Writer.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper",
            ),
            mac(3, "/usr/bin/tool"),
            mac(4, "/Users/me/Downloads/Unknown.app/Contents/MacOS/Unknown"),
        ]
    };
    monitor.sample(Duration::ZERO, sample());
    let scans = monitor.take_install_scans();
    assert_eq!(
        scans,
        vec![(
            "/Applications/Writer.app".into(),
            vec![PathBuf::from("/Applications/Writer.app")]
        )]
    );
    assert_eq!(monitor.unmatched().len(), 1);
    monitor.sample(Duration::from_secs(1), sample());
    assert!(monitor.take_install_scans().is_empty());
}

fn windows(pid: u32, path: &str) -> Reading {
    Reading {
        origin: Origin::Windows {
            path: path.into(),
            parent: 0,
            has_window: true,
        },
        ..mac(pid, path)
    }
}

#[test]
fn windows_only_scans_dedicated_product_folders() {
    let mut monitor = Monitor::new(1);
    monitor.sample(
        Duration::ZERO,
        vec![
            windows(1, r"D:\Program Files\Acme\Writer\bin\Writer.exe"),
            windows(2, r"C:\Windows\System32\Taskmgr.exe"),
            windows(3, r"C:\Program Files\Common Files\Tool\Tool.exe"),
            windows(4, r"C:\Program Files\Office\Word.exe"),
            windows(5, r"C:\Users\Me\AppData\Local\Programs\Chat\Chat.exe"),
            windows(6, r"C:\Temp\Other\Other.exe"),
        ],
    );
    let mut folders: Vec<_> = monitor
        .take_install_scans()
        .into_iter()
        .flat_map(|(_, roots)| roots)
        .collect();
    folders.sort();
    assert_eq!(
        folders,
        vec![
            PathBuf::from(r"C:\Users\Me\AppData\Local\Programs\Chat"),
            PathBuf::from(r"D:\Program Files\Acme\Writer")
        ]
    );
}

#[test]
fn another_window_owner_in_the_same_tree_invalidates_the_cached_install() {
    let mut monitor = Monitor::new(1);
    let studio = || windows(1, r"C:\Program Files\Studio\Studio.exe");
    monitor.sample(Duration::ZERO, vec![studio()]);
    let (id, _) = monitor.take_install_scans().pop().unwrap();
    monitor.set_footprint(
        &id,
        ctrl_alt_debt::Footprint {
            drives: [("SSD".into(), 123)].into(),
            incomplete: false,
        },
    );
    monitor.sample(
        Duration::from_secs(1),
        vec![
            studio(),
            windows(2, r"c:\PROGRAM FILES\studio\bin\Player.exe"),
        ],
    );
    assert!(monitor.apps().iter().all(|a| a.storage.bytes.is_none()));
    assert_eq!(monitor.take_install_scans(), vec![(id, vec![])]);
    monitor.sample(Duration::from_secs(2), vec![studio()]);
    assert!(monitor.take_install_scans().is_empty());
    assert!(monitor.apps()[0].storage.bytes.is_none());
}

#[test]
#[cfg(unix)]
fn assigned_and_discovered_folders_share_one_walk_and_clear_keeps_discovery() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let bundle = base.join("Studio.app");
    let bin = bundle.join("Contents/MacOS");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("Studio"), b"abc").unwrap();
    let extras = base.join("Extras");
    std::fs::create_dir(&extras).unwrap();
    std::fs::write(extras.join("asset"), b"12345").unwrap();
    let mut monitor = Monitor::new(1);
    let image = bin.join("Studio");
    monitor.sample(Duration::ZERO, vec![mac(1, image.to_str().unwrap())]);
    let (id, roots) = monitor.take_install_scans().pop().unwrap();
    assert_eq!(roots, vec![bundle.clone()]);
    monitor.assign_install_folders(&id, vec![bin, bundle.clone(), extras]);
    let (_, roots) = monitor.take_install_scans().pop().unwrap();
    let footprint = ctrl_alt_debt::Footprint::scan(&roots);
    let drive = footprint.drives.keys().next().unwrap().clone();
    monitor.set_footprint(&id, footprint);
    monitor.set_drive_price(
        drive,
        ctrl_alt_debt::DrivePrice {
            usd: "100".into(),
            capacity_gb: "100".into(),
        },
    );
    let storage = &monitor.apps()[0].storage;
    assert_eq!(storage.bytes, Some(8));
    assert_eq!(storage.drives[0].value, Some(8e-9));
    monitor.assign_install_folders(&id, vec![]);
    assert_eq!(monitor.take_install_scans(), vec![(id, vec![bundle])]);
}

#[test]
fn windows_manual_folder_adds_another_drive_and_unrecognized_apps_stay_assignable() {
    use ctrl_alt_debt::{DrivePrice, Footprint};
    let mut monitor = Monitor::new(1);
    monitor.sample(
        Duration::ZERO,
        vec![
            windows(1, r"C:\Program Files (x86)\Game\Game.exe"),
            windows(2, r"D:\Shared\Other.exe"),
        ],
    );
    let (id, _) = monitor.take_install_scans().pop().unwrap();
    monitor.assign_install_folders(&id, vec![r"D:\GameAssets".into()]);
    assert_eq!(
        monitor.take_install_scans(),
        vec![(
            id.clone(),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Game"),
                r"D:\GameAssets".into()
            ]
        )]
    );
    monitor.set_footprint(
        &id,
        Footprint {
            drives: [
                (r"C:\".into(), 2_000_000_000),
                (r"D:\".into(), 3_000_000_000),
            ]
            .into(),
            incomplete: false,
        },
    );
    for (drive, price) in [(r"C:\", "200"), (r"D:\", "100")] {
        monitor.set_drive_price(
            drive.into(),
            DrivePrice {
                usd: price.into(),
                capacity_gb: "100".into(),
            },
        );
    }
    let game = monitor.apps().iter().find(|app| app.id == id).unwrap();
    assert_eq!(
        game.storage
            .drives
            .iter()
            .map(|d| d.value)
            .collect::<Vec<_>>(),
        [Some(4.), Some(3.)]
    );
    assert_eq!(game.storage.estimate.value, Some(7.));
    let other = monitor.apps().iter().find(|app| app.id != id).unwrap();
    assert!(other.storage.bytes.is_none());
    let id = other.id.clone();
    monitor.assign_install_folders(&id, vec![r"D:\OtherData".into()]);
    assert_eq!(
        monitor.take_install_scans(),
        vec![(id, vec![PathBuf::from(r"D:\OtherData")])]
    );
}

#[test]
fn unpriced_bytes_are_only_incomplete_when_the_scan_missed_files() {
    let mut monitor = Monitor::new(1);
    monitor.sample(
        Duration::ZERO,
        vec![mac(1, "/Applications/Writer.app/Contents/MacOS/Writer")],
    );
    let (id, _) = monitor.take_install_scans().pop().unwrap();
    for incomplete in [false, true] {
        monitor.set_footprint(
            &id,
            ctrl_alt_debt::Footprint {
                drives: [("SSD".into(), 123)].into(),
                incomplete,
            },
        );
        let storage = &monitor.apps()[0].storage;
        assert_eq!(storage.bytes, Some(123));
        assert_eq!(storage.scan_incomplete, incomplete);
        assert!(storage.estimate.value.is_none());
    }
}
