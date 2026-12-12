use crate::usd;
use ctrl_alt_debt::{App, Estimate, Monitor};
use eframe::egui::{self, Color32, FontId, RichText, Stroke, Ui, pos2, vec2};

pub const INK: Color32 = Color32::from_rgb(37, 33, 45);
pub const PAPER: Color32 = Color32::from_rgb(255, 254, 249);
pub const LILAC: Color32 = Color32::from_rgb(230, 220, 255);
pub const GREEN: Color32 = Color32::from_rgb(18, 101, 65);
pub const WARNING: Color32 = Color32::from_rgb(154, 58, 20);
pub const PEACH: Color32 = Color32::from_rgb(255, 149, 109);
pub const MINT: Color32 = Color32::from_rgb(171, 235, 188);

pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    let mut v = egui::Visuals::light();
    v.panel_fill = Color32::from_rgb(255, 249, 237);
    v.window_fill = PAPER;
    v.extreme_bg_color = PAPER;
    v.weak_text_color = Some(Color32::from_rgb(94, 83, 89));
    v.selection.bg_fill = Color32::from_rgb(255, 221, 146);
    v.selection.stroke = Stroke::new(1., INK);
    v.widgets.noninteractive.fg_stroke.color = INK;
    v.widgets.inactive.weak_bg_fill = PAPER;
    v.widgets.inactive.bg_stroke = Stroke::new(1.5, INK);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(255, 234, 166);
    v.widgets.active.weak_bg_fill = PEACH;
    for widget in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        widget.fg_stroke.color = INK;
        widget.corner_radius = 7.into();
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.button_padding = vec2(10., 5.);
        s.spacing.interact_size.y = 27.;
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.));
    });
}

fn raised(fill: Color32, radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .stroke((2., INK))
        .corner_radius(radius)
        .shadow(egui::epaint::Shadow {
            offset: [1, 3],
            blur: 0,
            spread: 0,
            color: INK,
        })
}

pub fn logo(ui: &mut Ui) {
    for word in ["Ctrl", "Alt", "Debt"] {
        raised(if word == "Debt" { PEACH } else { PAPER }, 8)
            .inner_margin(egui::Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.label(RichText::new(word).size(19.).strong().color(INK));
            });
    }
}

fn total(apps: &[App]) -> Estimate {
    let mut sum = Estimate::default();
    for app in apps {
        let usage = &app.usage;
        if let Some(value) = usage.value {
            *sum.value.get_or_insert(0.) += value;
        }
        sum.partial |= usage.partial || usage.value.is_none();
    }
    sum
}

pub fn banner(ui: &mut Ui, monitor: &Monitor) {
    let estimate = total(monitor.apps());
    let caption = match monitor.prices() {
        (Some(_), Some(_)) => "CPU + RAM in use. Nobody’s billing you.",
        (Some(_), None) => "CPU only. RAM has no price yet.",
        (None, Some(_)) => "RAM only. CPU has no price yet.",
        _ => "Waiting for prices. You can set them in Hardware prices.",
    };
    raised(Color32::from_rgb(255, 219, 86), 15)
        .inner_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 100.), egui::Sense::hover());
            let paint = |y, size, text: &str| {
                ui.painter().text(
                    rect.min + vec2(0., y),
                    egui::Align2::LEFT_TOP,
                    text,
                    FontId::proportional(size),
                    INK,
                )
            };
            paint(0., 17., "Your apps’ running tab");
            let price = paint(20., 45., &usd(estimate.value));
            if estimate.partial && estimate.value.is_some() {
                ui.painter().text(
                    price.right_center() + vec2(14., 0.),
                    egui::Align2::LEFT_CENTER,
                    "Partial",
                    FontId::proportional(16.),
                    WARNING,
                );
            }
            paint(78., 14., caption);
            egui::Image::new(egui::include_image!("wallet.svg")).paint_at(
                ui,
                egui::Rect::from_center_size(rect.right_center() - vec2(90., 0.), vec2(175., 112.)),
            );
        });
}

pub fn sort_arrow(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9., 9.), egui::Sense::hover());
    let points = vec![rect.left_top(), rect.right_top(), rect.center_bottom()];
    ui.painter()
        .add(egui::Shape::convex_polygon(points, INK, Stroke::NONE));
}

pub fn initial(ui: &mut Ui, name: &str) {
    let palette = [
        Color32::from_rgb(172, 214, 255),
        MINT,
        LILAC,
        PEACH,
        Color32::from_rgb(255, 184, 207),
    ];
    let initial = name.chars().next().unwrap_or('?');
    let (rect, _) = ui.allocate_exact_size(vec2(25., 25.), egui::Sense::hover());
    ui.painter().rect(
        rect,
        7.,
        palette[initial as usize % palette.len()],
        (1.3, INK),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial.to_uppercase().to_string(),
        FontId::proportional(15.),
        INK,
    );
}

pub fn value(ui: &mut Ui, estimate: Estimate, scale: Option<f64>) {
    if let (Some(max), Some(value)) = (scale, estimate.value) {
        let rect = ui.available_rect_before_wrap();
        let start = pos2(rect.left(), rect.center().y - 12.);
        let width = if max > 0. {
            81. * (value / max).clamp(0., 1.) as f32
        } else {
            0.
        };
        ui.painter()
            .rect_filled(egui::Rect::from_min_size(start, vec2(width, 24.)), 5., MINT);
    }
    ui.add_space(4.);
    ui.label(
        RichText::new(usd(estimate.value))
            .monospace()
            .strong()
            .color(INK),
    );
    if estimate.partial && estimate.value.is_some() {
        ui.colored_label(WARNING, "*")
            .on_hover_text("Partial estimate · available measurements only");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ctrl_alt_debt::{Origin, Reading};
    use std::time::Duration;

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
        assert_eq!(total(monitor.apps()).value, None);
        monitor.set_prices("", "10");
        monitor.set_filter("One");
        let sum = total(monitor.apps());
        assert_eq!(sum.value, Some(30.));
        assert!(sum.partial);
    }
}
