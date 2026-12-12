#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

mod badges;
mod catalog;
mod history;
mod theme;

use ctrl_alt_debt::{App, Footprint, Monitor, Ranking, Reading, Row};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180., 720.])
            .with_min_inner_size([1050., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        "Ctrl Alt Debt",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx, saved_dark());
            Ok(Box::new(Desktop::new(cc.egui_ctx.clone())?))
        }),
    )
}

struct Desktop {
    badges: badges::Badges,
    history: history::History,
    /// Where each app's row is drawn, easing toward its rank.
    slides: HashMap<String, f32>,
    installs: HashMap<String, Install>,
    scanner: Scanner,
    monitor: Monitor,
    lookup: catalog::Lookup,
    snapshots: Receiver<(Duration, Vec<Reading>)>,
    cpu: String,
    ram: String,
    filter: String,
    system: bool,
    show_prices: bool,
    include_storage: bool,
    closing_inspector: bool,
}

impl Desktop {
    fn new(ctx: egui::Context) -> std::io::Result<Self> {
        let monitor = Monitor::new(platform::logical_cpus()?);
        let lookup = catalog::Lookup::new(&ctx);
        let scanner = Scanner::new(ctx.clone())?;
        let (tx, snapshots) = sync_channel(1);
        thread::spawn(move || {
            let mut collector = platform::Collector::new();
            let start = Instant::now();
            loop {
                let tick = Instant::now();
                let readings = collector.snapshot();
                if tx.send((tick.duration_since(start), readings)).is_err() {
                    break;
                }
                ctx.request_repaint();
                thread::sleep(Duration::from_secs(1).saturating_sub(tick.elapsed()));
            }
        });
        Ok(Self {
            badges: badges::Badges::default(),
            history: history::History::default(),
            slides: HashMap::new(),
            installs: HashMap::new(),
            scanner,
            monitor,
            snapshots,
            filter: String::new(),
            system: false,
            show_prices: false,
            include_storage: false,
            closing_inspector: false,
            lookup,
            cpu: String::new(),
            ram: String::new(),
        })
    }
}

fn appearance_path() -> Option<PathBuf> {
    catalog::data_dir().map(|dir| dir.join("appearance"))
}

/// Light unless dark mode was chosen last time.
fn saved_dark() -> bool {
    appearance_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|saved| saved.trim() == "dark")
}

fn save_dark(dark: bool) {
    let Some(path) = appearance_path() else {
        return;
    };
    // Losing the preference only means starting in light mode next time.
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, if dark { "dark" } else { "light" });
}

fn usd(value: Option<f64>) -> String {
    value.map_or_else(|| "—".into(), |v| format!("${v:.2}"))
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok((time, readings)) = self.snapshots.try_recv() {
            self.monitor.sample(time, readings);
            self.history
                .record(time, self.monitor.apps(), self.monitor.running_tab().value);
            self.badges.observe(&self.history, self.monitor.apps());
        }
        for (id, roots) in self.monitor.take_install_scans() {
            let install = self.installs.entry(id).or_default();
            // Replacing the receiver discards any result for the previous roots.
            install.scan = (!roots.is_empty()).then(|| self.scanner.scan(roots));
            install.error = false;
        }
        for (id, install) in &mut self.installs {
            if let Some(rx) = &install.scan {
                match rx.try_recv() {
                    Ok(result) => {
                        install.error = result.incomplete || result.drives.is_empty();
                        self.monitor.set_footprint(id, result);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                    Err(_) => install.error = true,
                }
                install.scan = None;
            }
        }
        self.lookup.poll(ctx, &mut self.monitor);
        if self.show_prices {
            self.prices(ctx);
        }
        let has_storage = self
            .monitor
            .apps()
            .iter()
            .any(|app| app.storage.estimate.value.is_some());
        if !has_storage && self.include_storage {
            self.include_storage = false;
            if self.monitor.ranking() == Ranking::Combined {
                self.monitor.set_ranking(Ranking::Live);
            }
        }
        let frame = egui::Frame::central_panel(&ctx.style()).inner_margin(18);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                theme::logo(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new("Hardware prices").strong())
                        .clicked()
                    {
                        self.show_prices = !self.show_prices;
                    }
                    let dark = ui.visuals().dark_mode;
                    if ui
                        .button(if dark { "☀ Light" } else { "🌙 Dark" })
                        .on_hover_text(if dark {
                            "Switch to light mode"
                        } else {
                            "Switch to dark mode"
                        })
                        .clicked()
                    {
                        theme::set_dark(ctx, !dark);
                        save_dark(!dark);
                    }
                });
            });
            ui.add_space(14.);
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if self.show_prices {
                    self.show_prices = false;
                } else if self.monitor.selected().is_some() {
                    self.closing_inspector = true;
                }
            }
            let selected = self.monitor.selected().is_some();
            let progress = ctx.animate_bool_with_time_and_easing(
                ui.id().with("inspector"),
                selected && !self.closing_inspector,
                0.20,
                egui::emath::easing::cubic_out,
            );
            if self.closing_inspector && progress == 0. {
                self.monitor.clear_selection();
                self.closing_inspector = false;
            }

            // Slide the full-width inspector through the right edge while the list reflows.
            let area = ui.available_rect_before_wrap();
            let width = 410.;
            let gap = 14.;
            let mut list = area;
            list.max.x -= (width + gap) * progress;
            ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                ui.shrink_clip_rect(list.expand(4.));
                self.rankings(ui, has_storage);
            });
            if self.system {
                self.monitor.clear_selection();
            }
            if progress > 0. && self.monitor.selected().is_some() {
                let panel = egui::Rect::from_min_size(
                    list.right_top() + egui::vec2(gap, 0.),
                    egui::vec2(width, area.height()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                    ui.shrink_clip_rect(area);
                    self.inspector(ui);
                });
            }
        });
    }
}

/// How long each banner caption stays up.
const CAPTION_SECONDS: f64 = 6.;
/// A change in the running tab over the surge window, as a share of the tab,
/// that makes the wallet sweat or relax.
const MOOD_SHIFT: f64 = 0.015;

impl Desktop {
    fn flair(&self, ctx: &egui::Context) -> theme::Flair {
        let holders = self.badges.holders();
        let surge = holders
            .iter()
            .find(|(_, badge)| *badge == badges::Badge::Surge)
            .map(|(id, _)| id.to_string());
        let shift = self
            .history
            .tab_rise(badges::SURGE_WINDOW)
            .filter(|(latest, rise)| latest - rise > 0.)
            .map_or(0., |(latest, rise)| rise / (latest - rise));
        let mood = if surge.is_some() || shift >= MOOD_SHIFT {
            theme::Mood::Sweating
        } else if shift <= -MOOD_SHIFT {
            theme::Mood::Relaxed
        } else {
            theme::Mood::Steady
        };
        let captions = self.captions();
        let time = ctx.input(|i| i.time);
        let alpha = ((time % CAPTION_SECONDS) / 0.35).min(1.) as f32;
        if alpha < 1. {
            ctx.request_repaint();
        }
        let caption = (captions.len() > 1).then(|| {
            let slot = (time / CAPTION_SECONDS) as usize % captions.len();
            (captions[slot].clone(), alpha)
        });
        theme::Flair {
            mood,
            caption,
            surge,
        }
    }

    /// Lines about the current badge holders, after the standing joke.
    fn captions(&self) -> Vec<String> {
        use badges::Badge;
        let apps = self.monitor.apps();
        let mut captions = vec!["CPU + RAM in use. Nobody’s billing you.".to_owned()];
        captions.extend(self.badges.holders().into_iter().filter_map(|(id, badge)| {
            let app = apps.iter().find(|a| a.id == id)?;
            let name = &app.name;
            let usage = &app.usage;
            Some(match badge {
                Badge::BigSpender => match (usage.ram_usd, usage.value) {
                    (Some(ram), Some(value)) if ram >= value / 2. => {
                        format!("{name} alone is holding {} of RAM.", usd(Some(ram)))
                    }
                    _ => format!("{name} is running up {} on its own.", usd(usage.value)),
                },
                Badge::Surge => {
                    let (_, rise) = self.history.rise(id, badges::SURGE_WINDOW)?;
                    format!("{name} just jumped {} in 5 seconds.", usd(Some(rise)))
                }
                Badge::Hoarder => format!(
                    "{name} is sitting on {} of disk.",
                    usd(app.storage.estimate.value)
                ),
                Badge::Regular => {
                    let minutes = self.badges.regular_for(id)?.as_secs() / 60;
                    let stretch = if minutes <= 1 {
                        "a minute".to_owned()
                    } else {
                        format!("{minutes} minutes")
                    };
                    format!("{name} has been in the top three for {stretch}.")
                }
                Badge::Freeloader => format!(
                    "{name} is holding {} of RAM and doing nothing.",
                    usd(usage.ram_usd)
                ),
            })
        }));
        captions
    }
}

impl Desktop {
    /// Drop the price sheet under the Hardware prices button.
    fn prices(&mut self, ctx: &egui::Context) {
        let colors = theme::palette(ctx);
        let mut close = false;
        egui::Window::new("Hardware prices")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_size([460., 0.])
            .anchor(egui::Align2::RIGHT_TOP, [-18., 58.])
            .frame(theme::raised(colors, colors.paper, 15).inner_margin(16))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Hardware prices").size(19.).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("Close").clicked();
                        ui.weak("U.S. · USD");
                    });
                });
                ui.add_space(8.);
                let mut changed = false;
                let effective = self.monitor.prices();
                let [cpu, ram] = self.monitor.quotes();
                egui::Frame::new()
                    .fill(colors.lilac)
                    .corner_radius(10)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (index, (name, color, unit, input, quote, price)) in [
                            ("CPU", colors.peach, "", &mut self.cpu, cpu, effective.0),
                            ("RAM", colors.mint, "/ GB", &mut self.ram, ram, effective.1),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if index > 0 {
                                ui.add_space(10.);
                            }
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(" {name} "))
                                        .background_color(color)
                                        .strong(),
                                );
                                ui.label(RichText::new(usd(price)).size(22.).strong());
                                ui.weak(unit);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        changed |= ui
                                            .add(
                                                egui::TextEdit::singleline(input)
                                                    .desired_width(80.)
                                                    .hint_text("Override"),
                                            )
                                            .changed();
                                        ui.label("$");
                                    },
                                );
                            });
                            let manual = !input.trim().is_empty();
                            if manual && ctrl_alt_debt::prices::manual_price(input).is_none() {
                                ui.colored_label(
                                    colors.warning,
                                    "Invalid override · enter a dollar amount",
                                );
                            } else if manual {
                                ui.colored_label(
                                    colors.green,
                                    "Manual override · clear it to use the quote",
                                );
                            }
                            let basis = quote.map_or_else(
                                || "No quote yet".into(),
                                |(rate, basis)| {
                                    if manual {
                                        format!("Quote ${rate:.2} · {basis}")
                                    } else {
                                        basis
                                    }
                                },
                            );
                            ui.add(egui::Label::new(RichText::new(basis).small().weak()));
                        }
                    });
                if changed {
                    self.monitor.set_prices(&self.cpu, &self.ram);
                }
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    self.lookup.controls(ui, &mut self.monitor);
                });
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.small("Weekly U.S. prices adapted from");
                    ui.hyperlink_to(RichText::new("Pricify").small(), "https://pricify.ai/");
                    ui.small("under");
                    ui.hyperlink_to(
                        RichText::new("CC BY 4.0").small(),
                        "https://creativecommons.org/licenses/by/4.0/",
                    );
                    ui.small("· Dates reflect the source week or price list.");
                });
            });
        if close {
            self.show_prices = false;
        }
    }

    fn rankings(&mut self, ui: &mut egui::Ui, has_storage: bool) {
        let colors = theme::palette(ui.ctx());
        if !self.system {
            theme::banner(ui, &self.monitor, &self.flair(ui.ctx()));
            ui.add_space(15.);
        }
        ui.horizontal(|ui| {
            let count = self.monitor.apps().len();
            ui.selectable_value(
                &mut self.system,
                false,
                RichText::new(format!("Running apps  {count}"))
                    .strong()
                    .size(17.),
            );
            ui.selectable_value(&mut self.system, true, "System & unmatched");
            if !self.system
                && has_storage
                && ui
                    .checkbox(&mut self.include_storage, "Include storage")
                    .changed()
            {
                self.monitor.set_ranking(self.value_mode());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.system
                    && ui
                        .add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .desired_width((ui.available_width() - 16.).clamp(100., 215.))
                                .hint_text("Find an app…"),
                        )
                        .changed()
                {
                    self.monitor.set_filter(&self.filter);
                }
                if ui.available_width() > 245. {
                    ui.weak("* Partial estimate    ·    Live every second");
                }
            });
        });
        ui.add_space(7.);
        egui::Frame::new()
            .stroke((2., colors.outline))
            .fill(colors.paper)
            .corner_radius(12)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.table(ui);
            });
    }
}

fn percent(share: Option<f64>) -> String {
    share.map_or_else(|| "—".into(), |v| format!("{:.2}%", v * 100.))
}

fn calculations(
    ui: &mut egui::Ui,
    app: &App,
    prices: (Option<f64>, Option<f64>),
    trend: &[(f32, f64)],
) {
    let colors = theme::palette(ui.ctx());
    let usage = &app.usage;
    let price = |value: Option<f64>| {
        value.map_or_else(
            || "Unpriced".into(),
            |v| {
                format!("${v:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            },
        )
    };
    let gb = usage
        .ram_bytes
        .map_or_else(|| "—".into(), |b| format!("{:.6}", b as f64 / 1e9));
    let method = if usage.ram_approximate {
        "Approximate · includes resident memory that may count shared pages twice"
    } else if usage.ram_bytes.is_none() {
        "Memory unavailable"
    } else if cfg!(windows) {
        "Private working set"
    } else {
        "Physical footprint"
    };
    egui::Frame::new()
        .fill(colors.lilac)
        .corner_radius(10)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(usd(usage.value)).size(30.).strong());
                ui.label(match prices {
                    (Some(_), None) => "CPU value",
                    (None, Some(_)) => "RAM value",
                    _ => "Live value",
                });
                if usage.partial && usage.value.is_some() {
                    ui.colored_label(colors.warning, "Partial");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::sparkline(ui, trend, egui::vec2(120., 32.));
                });
            });
            if let (Some(cpu), Some(total)) = (usage.cpu_usd, usage.value)
                && total > 0.
                && usage.ram_usd.is_some()
            {
                let (bar, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 8.),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(bar, 4., colors.mint);
                let mut part = bar;
                part.set_width(bar.width() * (cpu / total) as f32);
                ui.painter().rect_filled(part, 4., colors.peach);
            }
            for (name, color, calculation, value) in [
                (
                    "CPU",
                    colors.peach,
                    format!("{} × {}", percent(usage.cpu_share), price(prices.0)),
                    usage.cpu_usd,
                ),
                (
                    "RAM",
                    colors.mint,
                    format!("{gb} GB × {}/GB", price(prices.1)),
                    usage.ram_usd,
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(" {name} "))
                            .background_color(color)
                            .strong(),
                    );
                    ui.label(calculation);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.monospace(usd(value));
                    });
                });
            }
            ui.weak(format!("CPU averaged over 5 s · {method}"));
        });
}

fn memory(usage: &ctrl_alt_debt::Usage) -> String {
    let prefix = if usage.ram_approximate { "≈" } else { "" };
    usage.ram_bytes.map_or_else(
        || "—".into(),
        |b| format!("{prefix}{:.1} MB", b as f64 / 1e6),
    )
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9)
}

fn processes(ui: &mut egui::Ui, app: &App) {
    let colors = theme::palette(ui.ctx());
    let count = app.processes.len();
    egui::CollapsingHeader::new(
        RichText::new(if count == 1 {
            "1 process".into()
        } else {
            format!("{count} processes")
        })
        .strong(),
    )
    .show(ui, |ui| {
        for (index, row) in app.processes.iter().enumerate() {
            let usage = &row.usage;
            egui::Frame::new()
                .fill(if index % 2 == 0 {
                    colors.paper
                } else {
                    colors.stripe
                })
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            amount(ui, usage.estimate());
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(&row.process.name).strong())
                                            .truncate(),
                                    )
                                    .on_hover_text(&row.process.name);
                                },
                            );
                        });
                    });
                    ui.small(format!(
                        "PID {}  ·  CPU {} ({})  ·  RAM {} ({})",
                        row.process.pid,
                        percent(usage.cpu_share),
                        usd(usage.cpu_usd),
                        memory(usage),
                        usd(usage.ram_usd)
                    ));
                });
        }
    });
}

enum Item<'a> {
    App(usize, &'a App, bool),
    Process(&'a Row),
}

const ROW_HEIGHT: f32 = 38.;

/// Eases each app's drawn position toward its rank and returns how far
/// each row is still drawn from its slot.
fn slide_rows(
    slides: &mut HashMap<String, f32>,
    ui: &egui::Ui,
    rows: &[Item],
    apps: &[App],
) -> Vec<f32> {
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    let ease = 1. - (-dt * 12.).exp();
    let mut moving = false;
    let offsets = rows
        .iter()
        .enumerate()
        .map(|(position, row)| {
            let Item::App(_, app, _) = row else {
                return 0.;
            };
            let target = position as f32;
            let shown = slides.entry(app.id.clone()).or_insert(target);
            // Long jumps, such as a new filter, snap instead of sweeping the list.
            if (target - *shown).abs() > 4. || (target - *shown).abs() < 0.01 {
                *shown = target;
            } else {
                *shown += (target - *shown) * ease;
                moving = true;
            }
            (*shown - target) * ROW_HEIGHT
        })
        .collect();
    if moving {
        ui.ctx().request_repaint();
    }
    slides.retain(|id, _| apps.iter().any(|a| &a.id == id));
    offsets
}

impl Desktop {
    fn value_mode(&self) -> Ranking {
        if self.include_storage {
            Ranking::Combined
        } else {
            Ranking::Live
        }
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let colors = theme::palette(ui.ctx());
        // Let clicks on text reach the same row response as clicks on empty space.
        ui.style_mut().interaction.selectable_labels = false;
        let mut rows = Vec::new();
        if self.system {
            rows.extend(self.monitor.unmatched().iter().map(Item::Process));
        } else {
            let selected = self.monitor.selected();

            for (index, app) in self.monitor.visible_apps().into_iter().enumerate() {
                let open = selected.is_some_and(|s| s.id == app.id);
                rows.push(Item::App(index, app, open));
            }
        }
        if rows.is_empty() {
            ui.weak(if self.system {
                "No system processes"
            } else if self.filter.is_empty() {
                "Waiting for running apps…"
            } else {
                "No matching apps. Try a shorter name."
            });
            return;
        }
        let compact = ui.available_width() < 880.;
        let apps = self.monitor.apps();
        let offsets = slide_rows(&mut self.slides, ui, &rows, apps);
        let scale = apps
            .iter()
            .filter_map(|app| app.estimate(self.monitor.ranking()).value)
            .reduce(f64::max);
        let painter = ui.painter().with_clip_rect(ui.available_rect_before_wrap());
        let header =
            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 34.));
        ui.painter().rect_filled(header, 6., colors.lilac);
        let mut clicked = None;
        let title = if self.system { "Process" } else { "App" };
        let mut ranking = self.monitor.ranking();
        let value_mode = self.value_mode();
        let layer = ui.layer_id();
        let ctx = ui.ctx().clone();
        if compact {
            ui.spacing_mut().item_spacing.x = 4.;
        }
        let table = TableBuilder::new(ui)
            .min_scrolled_height(40.)
            .id_salt(self.system)
            .sense(if self.system {
                egui::Sense::hover()
            } else {
                egui::Sense::click()
            })
            .striped(false)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().clip(true));
        let table = if self.system {
            table.column(Column::exact(60.)).column(Column::exact(116.))
        } else {
            table
                .column(Column::exact(116.))
                .column(Column::exact(if compact { 100. } else { 116. }))
        };
        let table = if compact {
            table.column(Column::exact(60.)).column(Column::exact(96.))
        } else {
            table
                .column(Column::exact(72.))
                .column(Column::exact(85.))
                .column(Column::exact(110.))
                .column(Column::exact(85.))
        };
        table
            .header(34., |mut header| {
                header.col(|ui| {
                    ui.strong(title);
                });
                if self.system {
                    header.col(|ui| {
                        ui.strong("PID");
                    });
                    header.col(|ui| {
                        ui.colored_label(colors.green, self.monitor.heading());
                    });
                } else {
                    for (mode, label) in [
                        (
                            value_mode,
                            if self.include_storage {
                                "Combined"
                            } else {
                                self.monitor.heading()
                            },
                        ),
                        (Ranking::Storage, "Storage"),
                    ] {
                        header.col(|ui| {
                            ui.selectable_value(&mut ranking, mode, label);
                            if ranking == mode {
                                theme::sort_arrow(ui);
                            }
                        });
                    }
                }
                let columns: &[&str] = if compact {
                    &["CPU", "RAM"]
                } else {
                    &["CPU", "CPU USD", "RAM", "RAM USD"]
                };
                for &title in columns {
                    header.col(|ui| {
                        let label = ui.strong(title);
                        match title {
                            "CPU" => {
                                label.on_hover_text("5 s average across all cores");
                            }
                            "RAM" => {
                                label.on_hover_text(
                                    "1 GB = 1,000 MB · ≈ Approximate resident memory",
                                );
                            }
                            _ => {}
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, rows.len(), |mut line| {
                    let first_shape = ctx.graphics(|g| {
                        g.get(layer)
                            .map_or(egui::layers::ShapeIdx(0), |l| l.next_idx())
                    });
                    let usage = match rows[line.index()] {
                        Item::App(_, app, open) => {
                            line.set_selected(open);
                            line.col(|ui| {
                                theme::initial(ui, &app.name);
                                ui.add(
                                    egui::Label::new(RichText::new(&app.name).strong()).truncate(),
                                )
                                .on_hover_text(&app.id);
                                if let Some(badge) = self.badges.get(&app.id)
                                    && ui.available_width() > 90.
                                {
                                    theme::badge(ui, badge);
                                }
                            });

                            &app.usage
                        }
                        Item::Process(row) => {
                            line.col(|ui| {
                                ui.add(egui::Label::new(&row.process.name).truncate())
                                    .on_hover_text(&row.process.name);
                            });
                            line.col(|ui| {
                                ui.weak(row.process.pid.to_string());
                            });
                            &row.usage
                        }
                    };
                    if let Item::App(_, app, _) = rows[line.index()] {
                        line.col(|ui| {
                            theme::value(
                                ui,
                                app.estimate(value_mode),
                                scale
                                    .filter(|_| ranking == value_mode)
                                    .map(|max| (max, ui.id().with(("bar", &app.id)))),
                            )
                        });
                        line.col(|ui| {
                            if let Some(bytes) = app.storage.bytes
                                && app.storage.estimate.value.is_none()
                            {
                                let suffix = if app.storage.scan_incomplete { "*" } else { "" };
                                let size = if bytes < 10_000_000 {
                                    format!("{:.2} MB", bytes as f64 / 1e6)
                                } else {
                                    format!("{:.2} GB", bytes as f64 / 1e9)
                                };
                                ui.weak(format!("{size}{suffix}"))
                                    .on_hover_text("Storage price unavailable. Select the app to see drive prices.");
                            } else {
                                theme::value(
                                    ui,
                                    app.storage.estimate,
                                    scale
                                        .filter(|_| ranking == Ranking::Storage)
                                        .map(|max| (max, ui.id().with(("bar", &app.id)))),
                                );
                            }
                        });
                    } else {
                        line.col(|ui| amount(ui, usage.estimate()));
                    }
                    for (reading, cost) in [
                        (percent(usage.cpu_share), usage.cpu_usd),
                        (memory(usage), usage.ram_usd),
                    ] {
                        if compact {
                            line.col(|ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.;
                                    ui.monospace(reading);
                                    ui.weak(usd(cost));
                                });
                            });
                        } else {
                            line.col(|ui| {
                                ui.monospace(reading);
                            });
                            line.col(|ui| {
                                ui.monospace(usd(cost));
                            });
                        }
                    }
                    let offset = offsets[line.index()];
                    if offset != 0. {
                        ctx.graphics_mut(|g| {
                            let list = g.entry(layer);
                            let end = list.next_idx();
                            list.transform_range(
                                first_shape,
                                end,
                                egui::emath::TSTransform::from_translation(egui::vec2(
                                    0., offset,
                                )),
                            );
                        });
                    }
                    let rect = line.response().rect;
                    if rect.bottom() > header.bottom() {
                        painter.line_segment(
                            [
                                egui::pos2(header.left(), rect.bottom()),
                                egui::pos2(header.right(), rect.bottom()),
                            ],
                            (0.7, colors.rule),
                        );
                    }
                    if let Item::App(index, _, open) = rows[line.index()]
                        && line.response().clicked()
                    {
                        clicked = Some((index, open));
                    }
                })
            });
        if ranking != self.monitor.ranking() {
            self.monitor.set_ranking(ranking);
        }
        if let Some((index, open)) = clicked {
            if open {
                self.closing_inspector = !self.closing_inspector;
            } else {
                self.closing_inspector = false;
                self.monitor.toggle(index);
            }
            ui.ctx().request_repaint();
        }
    }
}

struct Scan {
    roots: Vec<PathBuf>,
    result: mpsc::SyncSender<Footprint>,
}

// Serialize walks so a snapshot with many newly recognized apps doesn't
// launch a thread and compete for disk access for each one.
struct Scanner(mpsc::Sender<Scan>);

impl Scanner {
    fn new(ctx: egui::Context) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Scan>();
        thread::Builder::new()
            .name("install scans".into())
            .spawn(move || {
                for scan in rx {
                    let _ = scan.result.send(Footprint::scan(&scan.roots));
                    ctx.request_repaint();
                }
            })?;
        Ok(Self(tx))
    }

    fn scan(&self, roots: Vec<PathBuf>) -> Receiver<Footprint> {
        let (result, rx) = sync_channel(1);
        // A disconnected worker also disconnects this result receiver.
        let _ = self.0.send(Scan { roots, result });
        rx
    }
}

#[derive(Default)]
struct Install {
    paths: String,
    scan: Option<Receiver<Footprint>>,
    error: bool,
}

impl Desktop {
    fn inspector(&mut self, ui: &mut egui::Ui) {
        let colors = theme::palette(ui.ctx());
        egui::Frame::new()
            .inner_margin(14)
            .corner_radius(15)
            .stroke((2., colors.outline))
            .fill(colors.paper)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let app = self.monitor.selected().unwrap();
                ui.horizontal(|ui| {
                    theme::initial(ui, &app.name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.closing_inspector = true;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if let Some(badge) = self.badges.get(&app.id) {
                                theme::badge(ui, badge);
                            }
                            ui.add(
                                egui::Label::new(RichText::new(&app.name).size(19.).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&app.id);
                        });
                    });
                });
                ui.add_space(8.);
                self.details(ui);
            });
    }

    fn details(&mut self, ui: &mut egui::Ui) {
        let colors = theme::palette(ui.ctx());
        let Some(app) = self.monitor.selected() else {
            return;
        };
        let install = self.installs.entry(app.id.clone()).or_default();
        let mut edit = None;
        let mut assignment = None;
        egui::ScrollArea::vertical()
            .id_salt(("details", &app.id))
            .max_height(ui.available_height())
            .show(ui, |ui| {
                calculations(
                    ui,
                    app,
                    self.monitor.prices(),
                    &self.history.trend(&app.id),
                );
                ui.add_space(10.);
                egui::Frame::new()
                    .fill(colors.sky)
                    .corner_radius(10)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(usd(app.storage.estimate.value))
                                    .size(24.)
                                    .strong(),
                            );
                            ui.label("Storage value");
                            if app.storage.estimate.partial && app.storage.estimate.value.is_some() {
                                ui.colored_label(colors.warning, "Partial");
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if let Some(bytes) = app.storage.bytes {
                                    ui.monospace(gigabytes(bytes))
                                        .on_hover_text(format!("{bytes} bytes"));
                                } else if install.scan.is_some() {
                                    ui.weak("Scanning…");
                                    ui.spinner();
                                } else {
                                    ui.weak(if install.error {
                                        "Scan unavailable"
                                    } else {
                                        "No install folder"
                                    });
                                }
                            });
                        });
                        for part in &app.storage.drives {
                            let mut price = self
                                .monitor
                                .drive_price(&part.drive)
                                .cloned()
                                .unwrap_or_default();
                            let rate = part
                                .value
                                .filter(|_| part.bytes > 0)
                                .map(|v| v / (part.bytes as f64 / 1e9));
                            ui.push_id(&part.drive, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(" Disk ").background_color(colors.blue).strong())
                                        .on_hover_text(part.drive.display().to_string());
                                    let volume = if app.storage.drives.len() > 1 {
                                        format!("{} · ", part.drive.display())
                                    } else {
                                        String::new()
                                    };
                                    ui.label(format!(
                                        "{volume}{} × {}",
                                        gigabytes(part.bytes),
                                        rate.map_or_else(
                                            || "Unpriced".into(),
                                            |r| format!("${r:.4}/GB")
                                        )
                                    ));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.monospace(usd(part.value));
                                        },
                                    );
                                });
                                if price.has_override() {
                                    ui.weak("Manual drive price");
                                } else if let Some(label) = self.monitor.drive_label(&part.drive) {
                                    ui.add(egui::Label::new(RichText::new(label).small().weak()));
                                } else {
                                    ui.colored_label(colors.warning, "Drive price unavailable");
                                }
                                egui::CollapsingHeader::new("Override drive price")
                                    .default_open(price.has_override())
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label("$");
                                            let cost = ui.add(
                                                egui::TextEdit::singleline(&mut price.usd)
                                                    .desired_width(70.)
                                                    .hint_text("USD"),
                                            );
                                            ui.label("for");
                                            let capacity = ui.add(
                                                egui::TextEdit::singleline(&mut price.capacity_gb)
                                                    .desired_width(70.)
                                                    .hint_text("Capacity"),
                                            );
                                            ui.label("GB");
                                            if cost.changed() || capacity.changed() {
                                                edit = Some((part.drive.clone(), price.clone()));
                                            }
                                        });
                                        ui.weak("Clear both fields to use the quote.");
                                    });
                            });
                        }
                        if install.error {
                            ui.colored_label(
                                colors.warning,
                                "Some files or folders were unavailable. Check paths and permissions.",
                            );
                        }
                        ui.collapsing("Install folders", |ui| {
                            if let Some(path) = self.monitor.discovered_folder(&app.id) {
                                ui.label(format!("Detected · {}", path.display()));
                                ui.weak("Add other install folders below.");
                            }
                            ui.add_enabled(
                                install.scan.is_none(),
                                egui::TextEdit::multiline(&mut install.paths)
                                    .desired_rows(2)
                                    .desired_width(ui.available_width())
                                    .hint_text("Paste one absolute folder path per line"),
                            );
                            if install.scan.is_none() {
                                let roots: Vec<PathBuf> = install
                                    .paths
                                    .lines()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(PathBuf::from)
                                    .collect();
                                let valid =
                                    !roots.is_empty() && roots.iter().all(|p| p.is_absolute());
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(valid, egui::Button::new("Assign & scan"))
                                        .clicked()
                                    {
                                        assignment = Some(roots);
                                    }
                                    if ui.button("Clear manual").clicked() {
                                        install.paths.clear();
                                        assignment = Some(Vec::new());
                                    }
                                });
                            }
                        });
                    });
                if app.storage.bytes.is_some() && app.combined.value.is_some() {
                    ui.add_space(10.);
                    egui::Frame::new()
                        .stroke((1.5, colors.outline))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.strong("Live + storage");
                                if app.combined.partial {
                                    ui.colored_label(colors.warning, "Partial");
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(usd(app.combined.value))
                                                .size(20.)
                                                .strong(),
                                        );
                                    },
                                );
                            });
                        });
                }
                ui.add_space(10.);
                processes(ui, app);
            });
        if let Some(roots) = assignment {
            let id = app.id.clone();
            self.monitor.assign_install_folders(&id, roots);
            ui.ctx().request_repaint();
        }
        if let Some((drive, price)) = edit {
            self.monitor.set_drive_price(drive, price);
        }
    }
}

fn amount(ui: &mut egui::Ui, estimate: ctrl_alt_debt::Estimate) {
    theme::value(ui, estimate, None);
}
