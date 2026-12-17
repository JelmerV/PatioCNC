//! The joints of the selected fitted set, or of the shapes the Fit joints window is fitting (`tools::fit_joints::found`,
//! worked out once per document version, selection and setting before painting: `App::joint_marks`). Each feature is drawn
//! along its segments in its kind's colour, dimmed and dashed when it is left as drawn, red with a sign when it cannot be fitted; the
//! one under the pointer is drawn wider with what it joins, and a tooltip tells its measure, what fitting does to it and its
//! mates.
use super::OverlayFrame;
use crate::app::Level;
use eframe::egui::{self, Color32, Pos2, Stroke};
use patiocnc_core::fit_joints::FeatureKind;
use patiocnc_core::tools::fit_joints::{Mark, State};

/// How near (px) the pointer must be to a feature's line to hover it.
const REACH_PX: f32 = 6.0;

/// The colour of a feature: its kind's (the theme's operation hues, in detector order), dimmed when left as drawn (and drawn
/// dashed, so it reads as off in both modes and over the selection outline), the
/// error colour when it cannot be fitted.
fn colour(m: &Mark, dark: bool) -> Color32 {
    let k = FeatureKind::ALL
        .iter()
        .position(|k| *k == m.kind)
        .unwrap_or(0);
    let kind = crate::theme::op_color(k, dark);
    match m.state {
        State::Problem(_) => crate::theme::status(dark).error,
        State::Off | State::Left(_) => kind.gamma_multiply(0.6),
        State::Fitted(_) | State::Fits => kind,
    }
}

/// Distance (px) from `p` to the segment `a`–`b`.
fn distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

pub(super) fn paint(f: &OverlayFrame) {
    let Some(found) = f.prep.joints.as_deref().and_then(Option::as_ref) else {
        return;
    };
    let dark = f.app.ui.theme.dark;
    let marks = &found.marks;
    let screen: Vec<Vec<Vec<Pos2>>> = marks
        .iter()
        .map(|m| {
            m.lines
                .iter()
                .map(|l| l.iter().map(|p| f.to_s(*p)).collect())
                .collect()
        })
        .collect();
    let pointer = f
        .resp
        .hovered()
        .then(|| f.ui.input(|i| i.pointer.hover_pos()))
        .flatten()
        .filter(|_| !crate::widgets::any_popup_open(f.ui.ctx()));
    let hovered = pointer.and_then(|p| {
        screen
            .iter()
            .enumerate()
            .flat_map(|(i, m)| {
                m.iter()
                    .flat_map(move |l| l.windows(2).map(move |w| (i, distance(p, w[0], w[1]))))
            })
            .filter(|(_, d)| *d <= REACH_PX)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    let lit: Vec<usize> = hovered
        .map(|i| {
            std::iter::once(i)
                .chain(marks[i].mates.iter().copied())
                .collect()
        })
        .unwrap_or_default();
    for (i, (m, lines)) in marks.iter().zip(&screen).enumerate() {
        let w = if lit.contains(&i) { 5.0_f32 } else { 3.0 };
        let stroke = Stroke::new(w, colour(m, dark));
        let left = matches!(m.state, State::Off | State::Left(_));
        for l in lines {
            if left {
                f.painter
                    .extend(egui::Shape::dashed_line(l, stroke, 6.0, 4.0));
            } else {
                f.painter.add(egui::Shape::line(l.clone(), stroke));
            }
        }
    }
    // what cannot be fitted has a sign as well as its colour, at the middle of its first line
    for (m, lines) in marks.iter().zip(&screen) {
        if !matches!(m.state, State::Problem(_)) {
            continue;
        }
        if let Some(l) = lines.first().filter(|l| !l.is_empty()) {
            let c = l[l.len() / 2] + egui::vec2(0.0, -14.0);
            if f.frame.rect.contains(c) {
                crate::msg::paint_sign(
                    f.painter,
                    c,
                    Level::Error,
                    crate::msg::colour(Level::Error, dark),
                );
            }
        }
    }
    if let Some(i) = hovered {
        crate::widgets::show_tooltip_text(
            f.ui.ctx(),
            f.ui.layer_id(),
            egui::Id::unique(("joint_hover", marks[i].key, i)),
            &marks[i].tip(marks, &|mm| crate::widgets::fmt_len(f.ui, mm)),
        );
    }
}
