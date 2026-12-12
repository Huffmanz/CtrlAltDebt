#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

use ctrl_alt_debt::{Monitor, Reading};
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
    snapshots: Receiver<(Duration, Vec<Reading>)>,
    cpu: String,
    ram: String,
}

impl Desktop {
    fn new(ctx: egui::Context) -> std::io::Result<Self> {
        let mut monitor = Monitor::new(platform::logical_cpus()?);
        let cpu = "400".to_owned();
        let ram = "10".to_owned();
        monitor.set_prices(&cpu, &ram);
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
            cpu,
            ram,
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
                ui.colored_label(MINT, format!("{} processes", self.monitor.rows().len()));
                ui.weak("Updated every second");
            });
            ui.add_space(14.);
            egui::Frame::group(ui.style()).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong("Manual prices · USD");
                    ui.separator();
                    ui.label("CPU  $");
                    let cpu = ui.add(egui::TextEdit::singleline(&mut self.cpu).desired_width(80.).hint_text("Unpriced"));
                    ui.label("RAM  $");
                    let ram = ui.add(egui::TextEdit::singleline(&mut self.ram).desired_width(80.).hint_text("Unpriced"));
                    ui.label("per GB");
                    if cpu.changed() || ram.changed() {
                        self.monitor.set_prices(&self.cpu, &self.ram);
                    }
                });
                ui.weak("Starting prices are examples. Clear a field to exclude that resource from the ranking.");
            });
            ui.add_space(14.);
            ui.weak("CPU averages all logical cores over 5 seconds. RAM is physical memory. 1 GB = 1,000 MB.");
            if self.monitor.rows().iter().any(|row| row.process.ram_approximate) {
                ui.weak("≈ Approximate RAM includes shared pages.");
            }
            ui.add_space(6.);
            let rows = self.monitor.rows();
            TableBuilder::new(ui)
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
                    for title in ["Process", "PID", "CPU", "CPU USD", "RAM", "RAM USD"] {
                        header.col(|ui| { ui.strong(title); });
                    }
                    header.col(|ui| { ui.colored_label(MINT, self.monitor.heading()); });
                })
                .body(|body| body.rows(26., rows.len(), |mut line| {
                    let row = &rows[line.index()];
                    line.col(|ui| { ui.add(egui::Label::new(&row.process.name).truncate()); });
                    line.col(|ui| { ui.weak(row.process.pid.to_string()); });
                    line.col(|ui| { ui.monospace(row.cpu_share.map_or_else(|| "—".into(), |v| format!("{:.2}%", v*100.))); });
                    line.col(|ui| { ui.monospace(usd(row.cpu_usd)); });
                    line.col(|ui| {
                        let prefix = if row.process.ram_approximate { "≈" } else { "" };
                        ui.monospace(row.process.ram_bytes.map_or_else(
                            || "—".into(),
                            |b| format!("{prefix}{:.1} MB", b as f64 / 1e6),
                        ));
                    });
                    line.col(|ui| { ui.monospace(usd(row.ram_usd)); });
                    line.col(|ui| {
                        ui.label(RichText::new(usd(row.value)).monospace().color(MINT).strong());
                        if row.partial {
                            ui.colored_label(Color32::LIGHT_YELLOW, "Partial");
                        }
                    });
                }));
        });
    }
}
