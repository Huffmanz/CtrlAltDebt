use ctrl_alt_debt::App;
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

/// How much recent history is kept for trends and sparklines.
pub const SPAN: Duration = Duration::from_secs(60);

type Series = VecDeque<(Duration, f64)>;

/// A rolling minute of live values for each app and for the running tab.
#[derive(Default)]
pub struct History {
    now: Duration,
    apps: HashMap<String, Series>,
    tab: Series,
}

impl History {
    pub fn record(&mut self, now: Duration, apps: &[App], tab: Option<f64>) {
        self.now = now;
        self.apps.retain(|id, _| apps.iter().any(|a| &a.id == id));
        for app in apps {
            push(
                self.apps.entry(app.id.clone()).or_default(),
                now,
                app.usage.value,
            );
        }
        push(&mut self.tab, now, tab);
    }

    pub fn now(&self) -> Duration {
        self.now
    }

    /// Each sample as seconds before the latest one, oldest first.
    pub fn trend(&self, id: &str) -> Vec<(f32, f64)> {
        self.apps.get(id).map_or_else(Vec::new, |series| {
            series
                .iter()
                .map(|(t, v)| ((self.now - *t).as_secs_f32(), *v))
                .collect()
        })
    }

    /// The latest value and the change from the newest sample at least
    /// `window` old.
    pub fn rise(&self, id: &str, window: Duration) -> Option<(f64, f64)> {
        rise(self.apps.get(id)?, self.now, window)
    }

    pub fn tab_rise(&self, window: Duration) -> Option<(f64, f64)> {
        rise(&self.tab, self.now, window)
    }
}

fn push(series: &mut Series, now: Duration, value: Option<f64>) {
    while series
        .front()
        .is_some_and(|(t, _)| now.saturating_sub(*t) > SPAN)
    {
        series.pop_front();
    }
    if let Some(value) = value {
        series.push_back((now, value));
    }
}

fn rise(series: &Series, now: Duration, window: Duration) -> Option<(f64, f64)> {
    let (_, latest) = *series.back()?;
    let (_, before) = *series
        .iter()
        .rev()
        .find(|(t, _)| now.saturating_sub(*t) >= window)?;
    Some((latest, latest - before))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn rise_compares_with_the_newest_sample_old_enough() {
        let mut series = Series::new();
        for (t, v) in [(0, 1.), (3, 2.), (4, 3.), (8, 10.)] {
            push(&mut series, s(t), Some(v));
        }
        assert_eq!(rise(&series, s(8), s(5)), Some((10., 8.)));
        assert_eq!(rise(&series, s(8), s(9)), None);
    }

    #[test]
    fn samples_older_than_the_span_are_dropped() {
        let mut series = Series::new();
        push(&mut series, s(0), Some(1.));
        push(&mut series, s(30), Some(2.));
        push(&mut series, s(61), Some(3.));
        assert_eq!(series.len(), 2);
        assert_eq!(series.front(), Some(&(s(30), 2.)));
    }
}
