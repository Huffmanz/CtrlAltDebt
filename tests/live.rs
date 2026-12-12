use ctrl_alt_debt::{Monitor, Reading};
use std::time::Duration;

fn process(pid: u32, cpu_ms: u64, mb: u64) -> Reading {
    Reading {
        origin: ctrl_alt_debt::Origin::Unknown,
        pid,
        started: Some(1),
        name: format!("Process {pid}"),
        cpu_time: Some(Duration::from_millis(cpu_ms)),
        ram_bytes: Some(mb * 1_000_000),
        ram_approximate: false,
    }
}

#[test]
fn first_snapshot_prices_only_the_latest_ram_until_cpu_has_a_baseline() {
    let mut monitor = Monitor::new(4);
    monitor.set_prices("400", "10");
    monitor.sample(Duration::ZERO, vec![process(1, 8000, 1500)]);
    let row = &monitor.unmatched()[0];
    assert_eq!(row.usage.cpu_share, None);
    assert_eq!(row.usage.ram_usd, Some(15.0));
    assert_eq!(row.usage.value, Some(15.0));
    assert!(row.usage.partial);
}

#[test]
fn live_value_uses_total_capacity_latest_memory_and_unrounded_components() {
    let mut monitor = Monitor::new(4);
    monitor.set_prices("400", "10");
    monitor.sample(
        Duration::ZERO,
        vec![process(1, 8000, 1500), process(2, 0, 0)],
    );
    monitor.sample(
        Duration::from_secs(1),
        vec![process(1, 8500, 100), process(2, 1000, 0)],
    );
    assert_eq!(monitor.heading(), "Live value");
    assert_eq!(monitor.unmatched()[0].process.pid, 2);
    let row = &monitor.unmatched()[1];
    assert_eq!(row.usage.cpu_share, Some(0.125));
    assert_eq!(row.usage.cpu_usd, Some(50.0));
    assert_eq!(row.usage.value, Some(51.0));
    assert!(!row.usage.partial);

    monitor.set_prices("0.024", "0.04");
    assert_eq!(monitor.unmatched()[0].process.pid, 1);
    assert_eq!(monitor.unmatched()[0].usage.value, Some(0.007));
}

#[test]
fn window_fills_then_drops_the_oldest_second_and_resets_on_pid_reuse() {
    let mut monitor = Monitor::new(2);
    for second in 0..=6 {
        monitor.sample(
            Duration::from_secs(second),
            vec![process(7, if second == 0 { 0 } else { 1000 }, 100)],
        );
        let share = monitor.unmatched()[0].usage.cpu_share;
        match second {
            2 => assert_eq!(share, Some(0.25)),
            5 => assert_eq!(share, Some(0.1)),
            6 => assert_eq!(share, Some(0.0)),
            _ => {}
        }
    }
    monitor.sample(
        Duration::from_secs(7),
        vec![Reading {
            started: Some(2),
            ..process(7, 2000, 0)
        }],
    );
    assert_eq!(monitor.unmatched()[0].usage.cpu_share, None);
}

#[test]
fn only_missing_active_measurements_make_a_row_partial() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("100", "10");
    monitor.sample(Duration::ZERO, vec![process(1, 0, 0)]);
    monitor.sample(
        Duration::from_secs(1),
        vec![process(2, 0, 9000), process(1, 100, 100)],
    );
    assert_eq!(monitor.unmatched()[0].process.pid, 1);
    assert!(monitor.unmatched()[1].usage.partial);
    assert_eq!(monitor.unmatched()[1].usage.value, Some(90.0));

    monitor.set_prices("", "10");
    assert_eq!(monitor.heading(), "RAM value");
    assert_eq!(monitor.unmatched()[0].process.pid, 2);
    assert!(!monitor.unmatched()[0].usage.partial);
    assert_eq!(monitor.unmatched()[1].usage.cpu_share, Some(0.1));

    monitor.set_prices("100", "");
    assert_eq!(monitor.heading(), "CPU value");
    assert_eq!(monitor.unmatched()[0].usage.value, Some(10.0));
    assert_eq!(monitor.unmatched()[1].usage.value, None);
    assert_eq!(
        monitor.unmatched()[1].process.ram_bytes,
        Some(9_000_000_000)
    );

    monitor.set_prices("NaN", "-1");
    assert_eq!(monitor.heading(), "Unpriced");
    assert!(
        monitor
            .unmatched()
            .iter()
            .all(|row| row.usage.value.is_none() && !row.usage.partial)
    );
}

#[test]
fn loss_of_access_does_not_leave_a_stale_complete_estimate() {
    let mut monitor = Monitor::new(1);
    monitor.set_prices("100", "10");
    monitor.sample(Duration::ZERO, vec![process(1, 0, 0)]);
    monitor.sample(Duration::from_secs(1), vec![process(1, 500, 0)]);
    monitor.sample(
        Duration::from_secs(2),
        vec![Reading {
            cpu_time: None,
            ..process(1, 0, 200)
        }],
    );
    let row = &monitor.unmatched()[0];
    assert_eq!(row.usage.cpu_share, None);
    assert_eq!(row.usage.value, Some(2.0));
    assert!(row.usage.partial);
    monitor.sample(Duration::from_secs(3), vec![process(1, 1000, 0)]);
    assert_eq!(monitor.unmatched()[0].usage.cpu_share, None);
    monitor.sample(
        Duration::from_secs(4),
        vec![Reading {
            ram_bytes: None,
            ..process(1, 1250, 0)
        }],
    );
    let row = &monitor.unmatched()[0];
    assert_eq!(row.usage.value, Some(25.0));
    assert!(row.usage.partial);
}

#[test]
fn delayed_samples_contribute_only_their_time_inside_the_window() {
    let mut monitor = Monitor::new(1);
    monitor.sample(Duration::ZERO, vec![process(1, 0, 0)]);
    monitor.sample(Duration::from_secs(4), vec![process(1, 4000, 0)]);
    monitor.sample(Duration::from_secs(5), vec![process(1, 4000, 0)]);
    assert_eq!(monitor.unmatched()[0].usage.cpu_share, Some(0.8));
    monitor.sample(Duration::from_secs(6), vec![process(1, 4000, 0)]);
    assert_eq!(monitor.unmatched()[0].usage.cpu_share, Some(0.6));
}

#[test]
fn restricted_process_stays_visible_without_borrowing_previous_measurements() {
    let mut monitor = Monitor::new(8);
    monitor.set_prices("400", "10");
    monitor.sample(Duration::ZERO, vec![process(4, 1000, 800)]);
    monitor.sample(
        Duration::from_secs(1),
        vec![
            Reading {
                origin: ctrl_alt_debt::Origin::Unknown,
                pid: 4,
                name: "System".into(),
                started: None,
                cpu_time: None,
                ram_bytes: None,
                ram_approximate: false,
            },
            process(10, 0, 200),
        ],
    );
    let row = &monitor.unmatched()[1];
    assert_eq!(row.process.name, "System");
    assert_eq!(row.usage.cpu_share, None);
    assert_eq!(row.usage.value, None);
    assert!(row.usage.partial);

    let mut restored = process(4, 2500, 500);
    restored.ram_approximate = true;
    monitor.sample(Duration::from_secs(2), vec![restored]);
    let row = &monitor.unmatched()[0];
    assert!(row.process.ram_approximate);
    assert_eq!(row.usage.ram_usd, Some(5.0));
    assert_eq!(row.usage.cpu_share, None);
    assert!(row.usage.partial);
}
