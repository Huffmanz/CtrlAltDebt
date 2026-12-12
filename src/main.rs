#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

mod catalog;

use ctrl_alt_debt::{App, Monitor, Reading, Row};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};
use std::{
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000., 680.])
            .with_min_inner_size([840., 400.]),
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
        let mut monitor = Monitor::new(platform::logical_cpus()?);
        let lookup = catalog::Lookup::new(&mut monitor, &ctx);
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
            if let Some(app) = selected {
                calculations(ui, app, self.monitor.prices());
            }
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
        TableBuilder::new(ui)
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
            .column(Column::exact(150.))
            .header(32., |mut header| {
                for title in [title, "PID", "CPU", "CPU USD", "RAM", "RAM USD"] {
                    header.col(|ui| {
                        ui.strong(title);
                    });
                }
                header.col(|ui| {
                    ui.colored_label(MINT, self.monitor.heading());
                });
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
                    line.col(|ui| {
                        ui.label(
                            RichText::new(usd(usage.value))
                                .monospace()
                                .color(MINT)
                                .strong(),
                        );
                        if usage.partial {
                            ui.colored_label(Color32::LIGHT_YELLOW, "Partial");
                        }
                    });
                    if let Item::App(index, _, _) = rows[line.index()]
                        && line.response().clicked()
                    {
                        clicked = Some(index);
                    }
                })
            });
        if let Some(index) = clicked {
            self.monitor.toggle(index);
        }
    }
}
