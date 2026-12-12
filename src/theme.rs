use crate::{badges::Badge, usd};
use ctrl_alt_debt::{Estimate, Monitor};
use eframe::egui::{self, Color32, FontId, RichText, Stroke, Ui, pos2, vec2};

pub const INK: Color32 = Color32::from_rgb(37, 33, 45);
pub const PAPER: Color32 = Color32::from_rgb(255, 254, 249);
pub const LILAC: Color32 = Color32::from_rgb(230, 220, 255);
pub const GREEN: Color32 = Color32::from_rgb(18, 101, 65);
pub const WARNING: Color32 = Color32::from_rgb(154, 58, 20);
pub const PEACH: Color32 = Color32::from_rgb(255, 149, 109);
pub const MINT: Color32 = Color32::from_rgb(171, 235, 188);
pub const SKY: Color32 = Color32::from_rgb(222, 238, 255);
pub const BLUE: Color32 = Color32::from_rgb(172, 214, 255);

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

pub fn raised(fill: Color32, radius: u8) -> egui::Frame {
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Relaxed,
    Steady,
    Sweating,
}

/// What the banner's wallet and caption react to.
pub struct Flair {
    pub mood: Mood,
    /// A caption drawn from the current apps, and how far it has faded in.
    pub caption: Option<(String, f32)>,
    /// The app holding the surge badge, if any.
    pub surge: Option<String>,
}

pub fn banner(ui: &mut Ui, monitor: &Monitor, flair: &Flair) {
    let estimate = monitor.running_tab();
    let (caption, caption_alpha) = match (monitor.prices(), &flair.caption) {
        ((Some(_), Some(_)), Some((caption, alpha))) => (caption.as_str(), *alpha),
        ((Some(_), Some(_)), None) => ("CPU + RAM in use. Nobody’s billing you.", 1.),
        ((Some(_), None), _) => ("CPU only. RAM has no price yet.", 1.),
        ((None, Some(_)), _) => ("RAM only. CPU has no price yet.", 1.),
        _ => (
            "Waiting for prices. You can set them in Hardware prices.",
            1.,
        ),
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
            let price = match estimate.value {
                Some(value) => odometer(ui, rect.min + vec2(0., 20.), value),
                None => paint(20., 45., &usd(None)),
            };
            let mut right = price.right_center() + vec2(14., 0.);
            if let Some((delta, alpha)) = change(ui, estimate.value) {
                let color = if delta > 0. { WARNING } else { GREEN };
                let sign = if delta > 0. { "+" } else { "−" };
                let shown = ui.painter().text(
                    right - vec2(0., 6. * (1. - alpha)),
                    egui::Align2::LEFT_CENTER,
                    format!("{sign}${:.2}", delta.abs()),
                    FontId::proportional(18.),
                    color.gamma_multiply(alpha),
                );
                right.x = shown.right() + 14.;
            }
            if estimate.partial && estimate.value.is_some() {
                ui.painter().text(
                    right,
                    egui::Align2::LEFT_CENTER,
                    "Partial",
                    FontId::proportional(16.),
                    WARNING,
                );
            }
            ui.painter().text(
                rect.min + vec2(0., 78. + 4. * (1. - caption_alpha)),
                egui::Align2::LEFT_TOP,
                caption,
                FontId::proportional(14.),
                INK.gamma_multiply(caption_alpha),
            );
            let wallet = match flair.mood {
                Mood::Relaxed => egui::include_image!("wallet-calm.svg"),
                Mood::Steady => egui::include_image!("wallet.svg"),
                Mood::Sweating => egui::include_image!("wallet-sweat.svg"),
            };
            let hop = bounce(ui, estimate.value, flair.surge.as_deref());
            egui::Image::new(wallet).paint_at(
                ui,
                egui::Rect::from_center_size(
                    rect.right_center() - vec2(90., hop),
                    vec2(175., 112.),
                ),
            );
        });
}

/// How long the wallet stays in the air after a hop.
const HOP: f64 = 0.45;

#[derive(Clone, Default)]
struct Bounce {
    last: Option<f64>,
    surge: Option<String>,
    at: f64,
    height: f32,
}

/// How high the wallet is hopping: a little on every change in the tab
/// and higher when a new app surges.
fn bounce(ui: &Ui, value: Option<f64>, surge: Option<&str>) -> f32 {
    let id = egui::Id::new("wallet bounce");
    let now = ui.input(|i| i.time);
    let state = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<Bounce>(id);
        if surge.is_some() && state.surge.as_deref() != surge {
            state.at = now;
            state.height = 14.;
        } else if state.last.is_some()
            && value.is_some()
            && state.last != value
            && now - state.at >= HOP
        {
            state.at = now;
            state.height = 4.;
        }
        state.surge = surge.map(str::to_owned);
        state.last = value;
        state.clone()
    });
    let t = (now - state.at) / HOP;
    if !(0. ..1.).contains(&t) {
        return 0.;
    }
    ui.ctx().request_repaint();
    state.height * (t * std::f64::consts::PI).sin() as f32
}

/// How long a change in the running tab stays on screen.
const CHANGE_FADE: f64 = 1.2;

#[derive(Clone, Copy, Default)]
struct Change {
    last: Option<f64>,
    delta: f64,
    at: f64,
}

/// The latest movement of the running tab and how visible it still is.
fn change(ui: &Ui, value: Option<f64>) -> Option<(f64, f32)> {
    let id = egui::Id::new("running tab change");
    let now = ui.input(|i| i.time);
    let state = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_default::<Change>(id);
        if let (Some(last), Some(value)) = (state.last, value)
            && (value - last).abs() >= 0.005
        {
            state.delta = value - last;
            state.at = now;
        }
        if value.is_some() {
            state.last = value;
        }
        *state
    });
    let age = now - state.at;
    if state.delta == 0. || age >= CHANGE_FADE {
        return None;
    }
    ui.ctx().request_repaint();
    Some((state.delta, (1. - age / CHANGE_FADE) as f32))
}

/// Paints a dollar amount whose digits roll toward the latest value.
fn odometer(ui: &Ui, origin: egui::Pos2, value: f64) -> egui::Rect {
    let font = FontId::proportional(45.);
    // Whole cents are exact in f32, so settled digits sit squarely in place.
    let cents = f64::from(ui.ctx().animate_value_with_time(
        egui::Id::new("running tab"),
        (value.max(0.) * 100.).round() as f32,
        0.6,
    ));
    let text = usd(Some(value));
    let painter = ui.painter();
    let digit = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .iter()
        .map(|d| {
            painter
                .layout_no_wrap(d.to_string(), font.clone(), INK)
                .size()
        })
        .fold(vec2(0., 0.), |a, b| a.max(b));
    let places = text.chars().filter(char::is_ascii_digit).count();
    let mut x = origin.x;
    let mut place = places;
    for ch in text.chars() {
        if !ch.is_ascii_digit() {
            let glyph = painter.layout_no_wrap(ch.to_string(), font.clone(), INK);
            painter.galley(egui::pos2(x, origin.y), glyph.clone(), INK);
            x += glyph.size().x;
            continue;
        }
        place -= 1;
        let unit = 10f64.powi(place as i32);
        let whole = (cents / unit).floor();
        let current = whole % 10.;
        // A digit only turns while every digit below it is rolling over.
        let below = cents - whole * unit;
        let turn = if place == 0 {
            cents.fract()
        } else {
            (below - (unit - 1.)).clamp(0., 1.)
        } as f32;
        let cell = egui::Rect::from_min_size(egui::pos2(x, origin.y), digit);
        let clip = painter.with_clip_rect(cell.intersect(painter.clip_rect()));
        for (offset, d) in [(-turn, current), (1. - turn, (current + 1.) % 10.)] {
            if offset.abs() >= 1. {
                continue;
            }
            let glyph = clip.layout_no_wrap(format!("{d}"), font.clone(), INK);
            let left = x + (digit.x - glyph.size().x) / 2.;
            clip.galley(egui::pos2(left, origin.y + offset * digit.y), glyph, INK);
        }
        x += digit.x;
    }
    egui::Rect::from_min_max(origin, egui::pos2(x, origin.y + digit.y))
}

/// A minute of live values as a small line, newest at the right edge.
pub fn sparkline(ui: &mut Ui, points: &[(f32, f64)], size: egui::Vec2) {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if points.len() < 2 {
        return;
    }
    let (low, high) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), (_, v)| {
            (lo.min(*v), hi.max(*v))
        });
    let span = (high - low).max(high.abs() * 0.02).max(0.01);
    let mid = (high + low) / 2.;
    let window = crate::history::SPAN.as_secs_f32();
    let line: Vec<_> = points
        .iter()
        .map(|(age, v)| {
            pos2(
                rect.right() - rect.width() * (age / window).min(1.),
                rect.center().y - ((v - mid) / span) as f32 * (rect.height() - 6.),
            )
        })
        .collect();
    let painter = ui.painter();
    // Filled one strip at a time because the outline is not convex.
    for pair in line.windows(2) {
        painter.add(egui::Shape::convex_polygon(
            vec![
                pair[0],
                pair[1],
                pos2(pair[1].x, rect.bottom()),
                pos2(pair[0].x, rect.bottom()),
            ],
            PEACH.gamma_multiply(0.25),
            Stroke::NONE,
        ));
    }
    painter.add(egui::Shape::line(line.clone(), Stroke::new(1.6, INK)));
    painter.circle(line[line.len() - 1], 3., PEACH, Stroke::new(1.2, INK));
    response.on_hover_text(format!(
        "Last {:.0} s · low {} · high {}",
        points[0].0.ceil(),
        usd(Some(low)),
        usd(Some(high))
    ));
}

pub fn badge(ui: &mut Ui, badge: Badge) {
    let color = match badge {
        Badge::BigSpender => Color32::from_rgb(255, 173, 140),
        Badge::Surge => Color32::from_rgb(255, 214, 102),
        Badge::Hoarder => BLUE,
        Badge::Regular => Color32::from_rgb(208, 192, 255),
        Badge::Freeloader => MINT,
    };
    ui.label(
        RichText::new(format!(" {} ", badge.label()))
            .size(11.)
            .strong()
            .background_color(color),
    )
    .on_hover_text(badge.hint());
}

pub fn sort_arrow(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9., 9.), egui::Sense::hover());
    let points = vec![rect.left_top(), rect.right_top(), rect.center_bottom()];
    ui.painter()
        .add(egui::Shape::convex_polygon(points, INK, Stroke::NONE));
}

pub fn initial(ui: &mut Ui, name: &str) {
    let palette = [BLUE, MINT, LILAC, PEACH, Color32::from_rgb(255, 184, 207)];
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

pub fn value(ui: &mut Ui, estimate: Estimate, scale: Option<(f64, egui::Id)>) {
    if let (Some((max, id)), Some(value)) = (scale, estimate.value) {
        let rect = ui.available_rect_before_wrap();
        let start = pos2(rect.left(), rect.center().y - 12.);
        let target = if max > 0. {
            81. * (value / max).clamp(0., 1.) as f32
        } else {
            0.
        };
        let width = ui.ctx().animate_value_with_time(id, target, 0.35);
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
