//! What an operation's card header says about it besides its name: its state (`patiocnc_core::opstate`, decided in core) and
//! the modes that change what it does at the machine when they are on (an air cut, a pause afterwards). Each is a sign and a
//! word, never colour alone, with its explanation on hover (workspace plan, "Operation states", "What appears by default").
//!
//! Up to date is a quiet tick without a word. When the header has no room for a word, its sign stays and the word moves to the
//! hover text.

use eframe::egui::{self, Color32, Pos2, Rect};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, Setting};
use patiocnc_core::opstate::OpState;

/// The sign of a badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// A circle open at the top right: being made again.
    Updating,
    Error,
    Warning,
    /// A circle struck through: nothing is cut.
    Nothing,
    /// A tick: up to date.
    Done,
    /// A cutter above a line: an air cut, above the stock.
    Air,
    /// Two bars: a pause.
    Pause,
}

/// One sign and word of a card header, with its explanation.
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub sign: Sign,
    /// Empty for Up to date: the tick alone.
    pub word: String,
    pub tip: String,
}

/// The badge of an operation's state.
pub fn of_state(s: OpState) -> Badge {
    let (sign, word, tip) = match s {
        OpState::Updating => (
            Sign::Updating,
            format!("{}…", s.label()),
            tr("Its toolpath or its warnings are being worked out: until they are, what is drawn and listed for it may not be current").to_string(),
        ),
        OpState::Refused => (
            Sign::Error,
            s.label().to_string(),
            tr("The toolpath could not be made because of this operation: the status bar says why. Nothing can be exported until it is").to_string(),
        ),
        OpState::NotMade => (
            Sign::Nothing,
            s.label().to_string(),
            tr("The toolpath for the whole job could not be made: the status bar says why. Nothing can be exported until it is").to_string(),
        ),
        OpState::NotChecked => (
            Sign::Warning,
            s.label().to_string(),
            tr("The checks could not run. They run again after the next change.").to_string(),
        ),
        OpState::Error { count } => (
            Sign::Error,
            format!("{} {count}", s.label()),
            tr_n(
                count as u64,
                "{n} error about this operation: the cutter or its holder runs into a clamp. The Checks list says where",
                "{n} errors about this operation: the cutter or its holder runs into a clamp. The Checks list says where",
            ),
        ),
        OpState::Warning { count } => (
            Sign::Warning,
            format!("{} {count}", s.label()),
            tr_n(
                count as u64,
                "{n} warning about this operation's toolpath or shapes. The Checks list says what and where",
                "{n} warnings about this operation's toolpath or shapes. The Checks list says what and where",
            ),
        ),
        OpState::NothingToCut { reason } => (
            Sign::Nothing,
            format!("{} · {}", s.label(), reason.label()),
            tr_f(
                "This operation cuts nothing: {reason}",
                &[("reason", &reason.label())],
            ),
        ),
        OpState::UpToDate => (
            Sign::Done,
            String::new(),
            tr("Up to date: the toolpath on screen was made from these settings and has no warnings about this operation")
                .to_string(),
        ),
    };
    Badge { sign, word, tip }
}

/// The badges of the modes of `p` that are on and change what it does at the machine: an air cut, a pause afterwards.
pub fn modes(p: &OpParams) -> Vec<Badge> {
    let k = p.kind;
    let mut out = vec![];
    if p.air && opkind::shows(k, Setting::Air, p) {
        out.push(Badge {
            sign: Sign::Air,
            word: tr("Air").to_string(),
            tip: tr(
                "Air cut: this operation runs above the stock and cuts nothing (Advanced options)",
            )
            .to_string(),
        });
    }
    if p.pause.is_some() && opkind::shows(k, Setting::Pause, p) {
        out.push(Badge {
            sign: Sign::Pause,
            word: tr("Pause").to_string(),
            tip: tr("The program stops after this operation and waits until you resume it (Advanced options)").to_string(),
        });
    }
    out
}

/// The colour of a sign and its word.
pub fn colour(sign: Sign, ui: &egui::Ui) -> Color32 {
    let dark = ui.visuals().dark_mode;
    match sign {
        Sign::Error => crate::msg::colour(crate::app::Level::Error, dark),
        Sign::Warning => crate::msg::colour(crate::app::Level::Warning, dark),
        Sign::Air | Sign::Pause => crate::theme::status(dark).attention,
        Sign::Updating | Sign::Nothing | Sign::Done => ui.visuals().weak_text_color(),
    }
}

/// Paints `sign` centred on `c`, `h` high.
pub fn paint_sign(p: &egui::Painter, c: Pos2, sign: Sign, h: f32, col: Color32) {
    let r = h * 0.42;
    let st = egui::Stroke::new((h * 0.11).max(1.2), col);
    let at = |x: f32, y: f32| c + egui::vec2(x * r, y * r);
    match sign {
        Sign::Error => crate::msg::paint_sign_sized(p, c, crate::app::Level::Error, col, r),
        Sign::Warning => crate::msg::paint_sign_sized(p, c, crate::app::Level::Warning, col, r),
        Sign::Updating => {
            // three quarters of a circle and the head of an arrow where it stops
            let pts: Vec<Pos2> = (0..=18)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 * 3.0 * i as f32 / 18.0;
                    at(a.cos(), -a.sin())
                })
                .collect();
            let end = pts[pts.len() - 1];
            p.add(egui::Shape::line(pts, st));
            p.line_segment([end, end + egui::vec2(r * 0.55, -r * 0.1)], st);
            p.line_segment([end, end + egui::vec2(-r * 0.1, -r * 0.55)], st);
        }
        Sign::Nothing => {
            p.circle_stroke(c, r, st);
            p.line_segment([at(-0.7, 0.7), at(0.7, -0.7)], st);
        }
        Sign::Done => {
            p.add(egui::Shape::line(
                vec![at(-0.8, 0.0), at(-0.25, 0.6), at(0.85, -0.6)],
                st,
            ));
        }
        Sign::Air => {
            // a cutter held above the stock's surface
            p.line_segment([at(-1.0, 0.9), at(1.0, 0.9)], st);
            p.add(egui::Shape::convex_polygon(
                vec![at(-0.45, -0.9), at(0.45, -0.9), at(0.0, 0.25)],
                col,
                egui::Stroke::NONE,
            ));
        }
        Sign::Pause => {
            for x in [-0.4, 0.4] {
                p.line_segment(
                    [at(x, -0.8), at(x, 0.8)],
                    egui::Stroke::new(st.width * 1.4, col),
                );
            }
        }
    }
}

/// The width of a sign, between a sign and its word, and between two badges, for text `h` high.
fn spacing(h: f32) -> (f32, f32, f32) {
    (h * 0.9, h * 0.2, h * 0.45)
}

/// How wide `badges` are on one line in `font`, the first `words` of them with their words, the others signs only.
pub fn width(ui: &egui::Ui, badges: &[Badge], font: &egui::FontId, words: usize) -> f32 {
    let (sign, inner, between) = spacing(font.size);
    let mut w = 0.0;
    for (i, b) in badges.iter().enumerate() {
        if i > 0 {
            w += between;
        }
        w += sign;
        if i < words && !b.word.is_empty() {
            w += inner
                + ui.fonts_mut(|f| {
                    f.layout_no_wrap(b.word.clone(), font.clone(), Color32::WHITE)
                        .size()
                        .x
                });
        }
    }
    w
}

/// Paints `badges` on one line from `left` (its vertical centre), at most `room` wide, in `font`; returns where each was
/// drawn and how wide they are together. The words go from the last badge first when they do not all fit; the signs stay.
pub fn paint(
    ui: &egui::Ui,
    painter: &egui::Painter,
    left: Pos2,
    room: f32,
    badges: &[Badge],
    font: &egui::FontId,
) -> (Vec<Rect>, f32) {
    let h = font.size;
    let (sign_w, inner, between) = spacing(h);
    let words = (0..=badges.len())
        .rev()
        .find(|&n| width(ui, badges, font, n) <= room)
        .unwrap_or(0);
    let mut x = left.x;
    let mut rects = vec![];
    for (i, b) in badges.iter().enumerate() {
        if i > 0 {
            x += between;
        }
        let col = colour(b.sign, ui);
        let start = x;
        paint_sign(
            painter,
            egui::pos2(x + sign_w / 2.0, left.y),
            b.sign,
            h,
            col,
        );
        x += sign_w;
        if i < words && !b.word.is_empty() {
            x += inner;
            let g = painter.layout_no_wrap(b.word.clone(), font.clone(), col);
            let gh = g.size().y;
            let gw = g.size().x;
            painter.galley(egui::pos2(x, left.y - gh / 2.0), g, col);
            x += gw;
        }
        rects.push(Rect::from_min_max(
            egui::pos2(start, left.y - h / 2.0),
            egui::pos2(x, left.y + h / 2.0),
        ));
    }
    #[cfg(test)]
    drawn::push(ui.ctx(), badges, words);
    (rects, x - left.x)
}

/// The badges the card headers drew, kept in the context's data for the tests.
#[cfg(test)]
pub(crate) mod drawn {
    use super::Badge;
    use eframe::egui;

    fn key() -> egui::Id {
        egui::Id::unique("op_badges_for_tests")
    }

    pub(super) fn push(ctx: &egui::Context, b: &[Badge], words: usize) {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<(Vec<Badge>, usize)>>(key())
                .push((b.to_vec(), words));
        });
    }

    /// The badges of each line since the last call, and how many of them showed their words.
    pub fn take(ctx: &egui::Context) -> Vec<(Vec<Badge>, usize)> {
        ctx.data_mut(|d| d.remove_temp::<Vec<(Vec<Badge>, usize)>>(key()))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
