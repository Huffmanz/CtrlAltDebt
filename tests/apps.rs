use ctrl_alt_debt::{Monitor, Origin, Reading};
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
