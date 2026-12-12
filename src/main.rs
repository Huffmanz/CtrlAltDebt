#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

mod catalog;

use ctrl_alt_debt::{App, Footprint, Monitor, Ranking, Reading, Row};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, sync_channel},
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
            let mut visuals = egui::Visuals::dark();
            visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(212);
            visuals.weak_text_color = Some(Color32::from_gray(168));
            cc.egui_ctx.set_visuals(visuals);
            Ok(Box::new(Desktop::new(cc.egui_ctx.clone())?))
        }),
    )
}

struct Desktop {
    installs: HashMap<String, Install>,
    monitor: Monitor,
    lookup: catalog::Lookup,
    snapshots: Receiver<(Duration, Vec<Reading>)>,
    cpu: String,
    ram: String,
    filter: String,
    system: bool,
}

impl Desktop {
    fn new(ctx: egui::Context) -> std::io::Result<Self> {
        let monitor = Monitor::new(platform::logical_cpus()?);
        let lookup = catalog::Lookup::new(&ctx);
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
            installs: HashMap::new(),
            monitor,
            snapshots,
            filter: String::new(),
            system: false,
            lookup,
            cpu: String::new(),
            ram: String::new(),
        })
    }
}

const MINT: Color32 = Color32::from_rgb(106, 226, 191);

fn usd(value: Option<f64>) -> String {
    value.map_or_else(|| "—".into(), |v| format!("${v:.2}"))
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok((time, readings)) = self.snapshots.try_recv() {
            self.monitor.sample(time, readings);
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
        let frame = egui::Frame::central_panel(&ctx.style()).inner_margin(20);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Ctrl Alt Debt").strong().size(24.));
                ui.separator();
                ui.colored_label(MINT, format!("{} apps", self.monitor.apps().len()));
                ui.weak("Updated every second");
            });
            ui.add_space(14.);
            egui::Frame::group(ui.style())
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.strong("Hardware Prices · U.S. USD");
                        self.lookup.controls(ui, &mut self.monitor);
                        ui.weak("Clear an override to use the quote.");
                    });
                    ui.horizontal(|ui| {
                        ui.weak("Weekly US prices adapted from");
                        ui.hyperlink_to("Pricify", "https://pricify.ai/");
                        ui.hyperlink_to(
                            "CC BY 4.0",
                            "https://creativecommons.org/licenses/by/4.0/",
                        );
                        ui.weak("Dates reflect the source week or price list.");
                    });
                    let mut changed = false;
                    let [cpu, ram] = self.monitor.quote_labels();
                    for (resource, input, quote) in [
                        ("CPU", &mut self.cpu, cpu),
                        ("RAM / GB", &mut self.ram, ram),
                    ] {
                        ui.horizontal(|ui| {
                            ui.add_sized([75., 20.], egui::Label::new(resource));
                            ui.label("$");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(input)
                                        .desired_width(80.)
                                        .hint_text("Override"),
                                )
                                .changed();
                            if !input.trim().is_empty() {
                                if ctrl_alt_debt::prices::manual_price(input).is_some() {
                                    ui.colored_label(MINT, "Manual");
                                } else {
                                    ui.colored_label(Color32::LIGHT_RED, "Invalid override");
                                }
                            }
                            ui.label(quote);
                        });
                    }
                    if changed {
                        self.monitor.set_prices(&self.cpu, &self.ram);
                    }
                });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.system, false, "Running apps");
                ui.selectable_value(&mut self.system, true, "System & unmatched");
                if !self.system
                    && ui
                        .add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text("Filter apps by name"),
                        )
                        .changed()
                {
                    self.monitor.set_filter(&self.filter);
                }
            });
            ui.add_space(6.);
            if !self.system {
                self.details(ui);
            }
            self.table(ui);
        });
    }
}

fn percent(share: Option<f64>) -> String {
    share.map_or_else(|| "—".into(), |v| format!("{:.2}%", v * 100.))
}

fn calculations(ui: &mut egui::Ui, app: &App, prices: (Option<f64>, Option<f64>)) {
    let usage = &app.usage;
    let price = |value: Option<f64>| value.map_or_else(|| "Unpriced".into(), |v| format!("${v}"));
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
    ui.horizontal(|ui| {
        ui.colored_label(MINT, &app.name);
        ui.weak(format!("{} processes", app.processes.len()));
        if usage.partial {
            ui.colored_label(Color32::LIGHT_YELLOW, "Partial · available readings only");
        }
    });
    ui.label(format!(
        "CPU   {} of total capacity (5 s) × {} = {}",
        percent(usage.cpu_share),
        price(prices.0),
        usd(usage.cpu_usd)
    ));
    ui.label(format!(
        "RAM   {gb} GB × {}/GB = {}    ·    {method}",
        price(prices.1),
        usd(usage.ram_usd)
    ));
}

enum Item<'a> {
    App(usize, &'a App, bool),
    Process(&'a Row),
}

impl Desktop {
    fn table(&mut self, ui: &mut egui::Ui) {
        let mut rows = Vec::new();
        if self.system {
            rows.extend(self.monitor.unmatched().iter().map(Item::Process));
        } else {
            let selected = self.monitor.selected();

            for (index, app) in self.monitor.visible_apps().into_iter().enumerate() {
                let open = selected.is_some_and(|s| s.id == app.id);
                rows.push(Item::App(index, app, open));
                if open {
                    rows.extend(app.processes.iter().map(Item::Process));
                }
            }
        }
        if rows.is_empty() {
            ui.weak("No matching processes");
            return;
        }
        ui.weak("CPU · 5 s average across all cores     RAM · 1 GB = 1,000 MB     ≈ Approximate resident memory");
        let mut clicked = None;
        let title = if self.system {
            "Process"
        } else {
            "App / process"
        };
        let mut ranking = self.monitor.ranking();
        let table = TableBuilder::new(ui)
            .id_salt(self.system)
            .sense(if self.system {
                egui::Sense::hover()
            } else {
                egui::Sense::click()
            })
            .striped(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().clip(true))
            .column(Column::exact(60.))
            .column(Column::exact(72.))
            .column(Column::exact(85.))
            .column(Column::exact(110.))
            .column(Column::exact(85.))
            .column(Column::exact(134.));
        let table = if self.system {
            table
        } else {
            table
                .column(Column::exact(134.))
                .column(Column::exact(134.))
        };
        table
            .header(32., |mut header| {
                for title in [title, "PID", "CPU", "CPU USD", "RAM", "RAM USD"] {
                    header.col(|ui| {
                        ui.strong(title);
                    });
                }
                if self.system {
                    header.col(|ui| {
                        ui.colored_label(MINT, self.monitor.heading());
                    });
                } else {
                    for (mode, label) in [
                        (Ranking::Live, self.monitor.heading()),
                        (Ranking::Storage, "Storage"),
                        (Ranking::Combined, "Combined"),
                    ] {
                        header.col(|ui| {
                            let text = if ranking == mode {
                                format!("{label} ▼")
                            } else {
                                label.into()
                            };
                            ui.selectable_value(&mut ranking, mode, text);
                        });
                    }
                }
            })
            .body(|body| {
                body.rows(26., rows.len(), |mut line| {
                    let usage = match rows[line.index()] {
                        Item::App(_, app, open) => {
                            line.set_selected(open);
                            let arrow = if open { "▼" } else { "▶" };
                            line.col(|ui| {
                                ui.add(
                                    egui::Label::new(format!("{arrow}  {}", app.name)).truncate(),
                                )
                                .on_hover_text(&app.id);
                            });
                            line.col(|_| {});
                            &app.usage
                        }
                        Item::Process(row) => {
                            line.col(|ui| {
                                if !self.system {
                                    ui.add_space(18.);
                                }
                                ui.add(egui::Label::new(&row.process.name).truncate())
                                    .on_hover_text(&row.process.name);
                            });
                            line.col(|ui| {
                                ui.weak(row.process.pid.to_string());
                            });
                            &row.usage
                        }
                    };
                    line.col(|ui| {
                        ui.monospace(percent(usage.cpu_share));
                    });
                    line.col(|ui| {
                        ui.monospace(usd(usage.cpu_usd));
                    });
                    line.col(|ui| {
                        let prefix = if usage.ram_approximate { "≈" } else { "" };
                        ui.monospace(usage.ram_bytes.map_or_else(
                            || "—".into(),
                            |b| format!("{prefix}{:.1} MB", b as f64 / 1e6),
                        ));
                    });
                    line.col(|ui| {
                        ui.monospace(usd(usage.ram_usd));
                    });
                    line.col(|ui| amount(ui, usage.estimate()));
                    if let Item::App(_, app, _) = rows[line.index()] {
                        line.col(|ui| amount(ui, app.storage.estimate));
                        line.col(|ui| amount(ui, app.combined));
                    }
                    if let Item::App(index, _, _) = rows[line.index()]
                        && line.response().clicked()
                    {
                        clicked = Some(index);
                    }
                })
            });
        if ranking != self.monitor.ranking() {
            self.monitor.set_ranking(ranking);
        }
        if let Some(index) = clicked {
            self.monitor.toggle(index);
        }
    }
}

#[derive(Default)]
struct Install {
    paths: String,
    scan: Option<Receiver<Footprint>>,
    error: bool,
}

impl Desktop {
    fn details(&mut self, ui: &mut egui::Ui) {
        let Some(app) = self.monitor.selected() else {
            return;
        };
        let install = self.installs.entry(app.id.clone()).or_default();
        let mut edit = None;
        let mut clear = false;
        egui::ScrollArea::vertical()
            .id_salt("details")
            .max_height(ui.available_height() * 0.55)
            .show(ui, |ui| {
                calculations(ui, app, self.monitor.prices());
                let size = app.storage.bytes.map_or_else(
                    || "—".into(),
                    |b| format!("{b} bytes ({:.4} GB)", b as f64 / 1e9),
                );
                ui.horizontal(|ui| {
                    ui.label(format!("Installation   {size}"));
                    amount(ui, app.storage.estimate);
                    ui.label("Combined");
                    amount(ui, app.combined);
                });
                for part in &app.storage.drives {
                    let mut price = self
                        .monitor
                        .drive_price(&part.drive)
                        .cloned()
                        .unwrap_or_default();
                    ui.push_id(&part.drive, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(part.drive.display().to_string());
                            ui.label(format!("{} bytes  ·  Drive $", part.bytes));
                            let cost = ui.add(
                                egui::TextEdit::singleline(&mut price.usd)
                                    .desired_width(70.)
                                    .hint_text("USD"),
                            );
                            ui.label("capacity");
                            let capacity = ui.add(
                                egui::TextEdit::singleline(&mut price.capacity_gb)
                                    .desired_width(70.)
                                    .hint_text("GB"),
                            );
                            ui.label(format!("GB  =  {}", usd(part.value)));
                            if !price.usd.trim().is_empty() || !price.capacity_gb.trim().is_empty()
                            {
                                ui.weak("Manual · clear both fields to reset");
                            } else if let Some(label) = self.monitor.drive_label(&part.drive) {
                                ui.weak(label);
                            }
                            if cost.changed() || capacity.changed() {
                                edit = Some((part.drive.clone(), price));
                            }
                        })
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Install folders");
                    ui.add_enabled(
                        install.scan.is_none(),
                        egui::TextEdit::multiline(&mut install.paths)
                            .desired_rows(2)
                            .desired_width(400.)
                            .hint_text("Paste one absolute folder path per line"),
                    );
                    if install.scan.is_some() {
                        ui.spinner();
                        ui.label("Scanning…");
                    } else {
                        let roots: Vec<PathBuf> = install
                            .paths
                            .lines()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(PathBuf::from)
                            .collect();
                        let valid = !roots.is_empty() && roots.iter().all(|p| p.is_absolute());
                        if ui
                            .add_enabled(valid, egui::Button::new("Assign & scan"))
                            .clicked()
                        {
                            let (tx, rx) = sync_channel(1);
                            install.scan = Some(rx);
                            let ctx = ui.ctx().clone();
                            thread::spawn(move || {
                                let _ = tx.send(Footprint::scan(&roots));
                                ctx.request_repaint();
                            });
                        }
                        if ui.button("Clear").clicked() {
                            *install = Install::default();
                            clear = true;
                        }
                    }
                });
                if install.error {
                    ui.colored_label(
                        Color32::LIGHT_YELLOW,
                        "Some files or folders were unavailable. Check paths and permissions.",
                    );
                }
            });
        if clear {
            let id = app.id.clone();
            self.monitor.set_footprint(&id, Footprint::default());
        }
        if let Some((drive, price)) = edit {
            self.monitor.set_drive_price(drive, price);
        }
    }
}

fn amount(ui: &mut egui::Ui, estimate: ctrl_alt_debt::Estimate) {
    let ctrl_alt_debt::Estimate { value, partial } = estimate;
    ui.label(RichText::new(usd(value)).monospace().color(MINT).strong());
    if partial && value.is_some() {
        ui.colored_label(Color32::LIGHT_YELLOW, "Partial");
    }
}
