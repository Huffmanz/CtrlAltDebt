use crate::history::History;
use ctrl_alt_debt::App;
use std::{collections::HashMap, time::Duration};

/// How far back a surge is measured.
pub const SURGE_WINDOW: Duration = Duration::from_secs(5);
/// How long an app must stay in the top three to become a regular.
const REGULAR_AFTER: Duration = Duration::from_secs(60);
/// CPU share below which an app counts as idle.
const IDLE_CPU: f64 = 0.0001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    BigSpender,
    Surge,
    Hoarder,
    Regular,
    Freeloader,
}

impl Badge {
    pub fn label(self) -> &'static str {
        match self {
            Badge::BigSpender => "BIG SPENDER",
            Badge::Surge => "SURGE",
            Badge::Hoarder => "HOARDER",
            Badge::Regular => "REGULAR",
            Badge::Freeloader => "FREELOADER",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Badge::BigSpender => "Highest complete live value",
            Badge::Surge => "Biggest jump in live value over the last 5 s",
            Badge::Hoarder => "Highest storage value",
            Badge::Regular => "In the top three by live value for the longest stretch",
            Badge::Freeloader => "Holds the most RAM value while its CPU sits idle",
        }
    }
}

/// Hands each badge to at most one app and each app at most one badge,
/// in priority order, from samples of the running apps.
#[derive(Default)]
pub struct Badges {
    now: Duration,
    top_since: HashMap<String, Duration>,
    assigned: HashMap<String, Badge>,
}

impl Badges {
    pub fn get(&self, id: &str) -> Option<Badge> {
        self.assigned.get(id).copied()
    }

    /// Every badge holder, in priority order.
    pub fn holders(&self) -> Vec<(&str, Badge)> {
        let mut holders: Vec<_> = self
            .assigned
            .iter()
            .map(|(id, badge)| (id.as_str(), *badge))
            .collect();
        holders.sort_by_key(|(_, badge)| *badge as u8);
        holders
    }

    /// How long a regular has been in the top three.
    pub fn regular_for(&self, id: &str) -> Option<Duration> {
        Some(self.now.saturating_sub(*self.top_since.get(id)?))
    }

    pub fn observe(&mut self, history: &History, apps: &[App]) {
        let now = history.now();
        self.now = now;
        let mut live: Vec<_> = apps
            .iter()
            .filter_map(|a| Some((a, a.usage.value.filter(|v| *v > 0.)?)))
            .collect();
        live.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top: Vec<_> = live.iter().take(3).map(|(a, _)| &a.id).collect();
        self.top_since.retain(|id, _| top.contains(&id));
        for id in top {
            self.top_since.entry(id.clone()).or_insert(now);
        }

        self.assigned.clear();
        let mut award = |badge, candidates: Vec<(&App, f64)>| {
            if let Some((app, _)) = candidates
                .into_iter()
                .filter(|(a, _)| !self.assigned.contains_key(&a.id))
                .max_by(|a, b| a.1.total_cmp(&b.1))
            {
                self.assigned.insert(app.id.clone(), badge);
            }
        };
        award(
            Badge::BigSpender,
            live.iter()
                .filter(|(a, _)| !a.usage.partial)
                .copied()
                .collect(),
        );
        award(
            Badge::Surge,
            apps.iter()
                .filter_map(|a| {
                    let (latest, rise) = history.rise(&a.id, SURGE_WINDOW)?;
                    (rise >= 0.25_f64.max((latest - rise) * 0.1)).then_some((a, rise))
                })
                .collect(),
        );
        award(
            Badge::Hoarder,
            apps.iter()
                .filter_map(|a| Some((a, a.storage.estimate.value.filter(|v| *v > 0.)?)))
                .collect(),
        );
        award(
            Badge::Regular,
            self.top_since
                .iter()
                .filter(|(_, since)| now.saturating_sub(**since) >= REGULAR_AFTER)
                .filter_map(|(id, since)| {
                    let app = apps.iter().find(|a| &a.id == id)?;
                    // The earliest arrival has the longest stretch.
                    Some((app, -since.as_secs_f64()))
                })
                .collect(),
        );
        award(
            Badge::Freeloader,
            apps.iter()
                .filter(|a| a.usage.cpu_share.is_some_and(|s| s < IDLE_CPU))
                .filter_map(|a| Some((a, a.usage.ram_usd.filter(|v| *v > 0.)?)))
                .collect(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ctrl_alt_debt::{Estimate, Storage, Usage};

    fn app(id: &str, cpu: f64, ram_usd: f64, storage: Option<f64>) -> App {
        App {
            id: id.into(),
            name: id.into(),
            processes: Vec::new(),
            storage: Storage {
                estimate: Estimate {
                    value: storage,
                    partial: false,
                },
                ..Default::default()
            },
            combined: Estimate::default(),
            usage: Usage {
                cpu_share: Some(cpu),
                cpu_usd: Some(cpu * 500.),
                ram_usd: Some(ram_usd),
                value: Some(cpu * 500. + ram_usd),
                ..Default::default()
            },
        }
    }

    /// Records a sample at `seconds` and re-awards badges from it.
    fn observe(badges: &mut Badges, history: &mut History, seconds: u64, apps: &[App]) {
        history.record(Duration::from_secs(seconds), apps, None);
        badges.observe(history, apps);
    }

    #[test]
    fn each_app_gets_at_most_one_badge_in_priority_order() {
        let (mut badges, mut history) = (Badges::default(), History::default());
        // The leader also has the most storage, so the hoarder badge moves on.
        let apps = [
            app("chrome", 0.01, 100., Some(2.)),
            app("code", 0.001, 10., Some(1.)),
            app("idle", 0., 8., None),
        ];
        observe(&mut badges, &mut history, 0, &apps);
        assert_eq!(badges.get("chrome"), Some(Badge::BigSpender));
        assert_eq!(badges.get("code"), Some(Badge::Hoarder));
        assert_eq!(badges.get("idle"), Some(Badge::Freeloader));
    }

    #[test]
    fn surge_needs_a_full_window_and_a_real_jump() {
        let (mut badges, mut history) = (Badges::default(), History::default());
        let calm = [app("leader", 0.1, 100., None), app("game", 0.01, 5., None)];
        for s in 0..5 {
            observe(&mut badges, &mut history, s, &calm);
        }
        assert_eq!(badges.get("game"), None);
        let jump = [app("leader", 0.1, 100., None), app("game", 0.05, 5., None)];
        observe(&mut badges, &mut history, 5, &jump);
        assert_eq!(badges.get("game"), Some(Badge::Surge));
        // A jump from one sample to the next is not yet a surge.
        let (mut fresh, mut history) = (Badges::default(), History::default());
        observe(&mut fresh, &mut history, 0, &calm);
        observe(&mut fresh, &mut history, 1, &jump);
        assert_eq!(fresh.get("game"), None);
    }

    #[test]
    fn regular_goes_to_the_longest_top_three_stay() {
        let (mut badges, mut history) = (Badges::default(), History::default());
        let early = [
            app("leader", 0.1, 100., None),
            app("steady", 0.01, 20., None),
        ];
        observe(&mut badges, &mut history, 0, &early);
        let later = [
            app("leader", 0.1, 100., None),
            app("steady", 0.01, 20., None),
            app("newcomer", 0.01, 30., None),
        ];
        observe(&mut badges, &mut history, 30, &later);
        observe(&mut badges, &mut history, 59, &later);
        assert_eq!(badges.get("steady"), None);
        observe(&mut badges, &mut history, 60, &later);
        assert_eq!(badges.get("steady"), Some(Badge::Regular));
        assert_eq!(badges.get("newcomer"), None);
    }
}
