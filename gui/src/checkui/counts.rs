//! How many findings there are, by severity: the header's Checks button, the Export panel and the export review show the same
//! counts, and none of them prints a finding.
use crate::app::{actions::ActionId, App, Level, Toolpaths};
use crate::panels::opstate::{paint_sign, Sign};
use crate::theme::{self, space};
use eframe::egui::{self, Ui};
use patiocnc_core::checks::Finding;
use patiocnc_core::i18n::{tr, tr_f, tr_n};

/// A collision with a clamp is an error; every other finding warns.
pub fn level(f: &Finding) -> Level {
    if f.kind.about_clamps() {
        Level::Error
    } else {
        Level::Warning
    }
}

/// The findings on hand by severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub errors: usize,
    pub warnings: usize,
    /// They are of the program on hand. When not, they are the last ones known and must look it.
    pub current: bool,
}

impl Counts {
    /// `None` when nothing is known: no program, or none that was ever checked.
    pub fn of(tp: &Toolpaths) -> Option<Self> {
        let current = super::unavailable(tp).is_none();
        let on_its_way = tp.gen_stale() || tp.jobs.checks_job.is_some();
        let known = current || !tp.state.checks.is_empty() || (on_its_way && tp.checked_before());
        if tp.state.output.is_none() || !known {
            return None;
        }
        let errors = (tp.state.checks.findings())
            .filter(|f| level(f) == Level::Error)
            .count();
        Some(Self {
            errors,
            warnings: tp.state.checks.len() - errors,
            current,
        })
    }

    pub fn total(self) -> usize {
        self.errors + self.warnings
    }

    /// "1 error · 2 warnings"; what there is none of is left out.
    pub fn words(self) -> String {
        if self.total() == 0 {
            return tr("No unresolved toolpath warnings").to_string();
        }
        let mut out = vec![];
        if self.errors > 0 {
            out.push(tr_n(self.errors as u64, "{n} error", "{n} errors"));
        }
        if self.warnings > 0 {
            out.push(tr_n(self.warnings as u64, "{n} warning", "{n} warnings"));
        }
        out.join(" · ")
    }

    fn signs(self) -> impl Iterator<Item = (Level, usize)> {
        [(Level::Error, self.errors), (Level::Warning, self.warnings)]
            .into_iter()
            .filter(|(_, n)| *n > 0)
    }
}

/// One line with the counts and, when there is something to look at, the way to the list. True when the way was taken.
pub fn line(ui: &mut Ui, tp: &Toolpaths) -> bool {
    let waiting = super::unavailable(tp);
    let Some(c) = Counts::of(tp).filter(|_| waiting.is_none()) else {
        ui.add(egui::Label::new(egui::RichText::new(waiting.unwrap_or_default()).weak()).wrap());
        return false;
    };
    let dark = ui.visuals().dark_mode;
    if c.total() == 0 {
        ui.colored_label(
            theme::status(dark).success,
            tr("✔ No warnings: nothing too deep, outside the machine or in a clamp's way."),
        );
        return false;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        for (level, n) in c.signs() {
            crate::msg::sign(ui, level);
            ui.label(match level {
                Level::Error => tr_n(n as u64, "{n} error", "{n} errors"),
                _ => tr_n(n as u64, "{n} warning", "{n} warnings"),
            });
            ui.add_space(space::M);
        }
        ui.button(tr("Review warnings…")).clicked()
    })
    .inner
}

/// The most a count shows; the tooltip has the real number.
const MOST: usize = 99;

/// The radius of a sign in the header button.
fn sign_r(ui: &Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Button) * 0.4
}

/// The width of a sign with its number.
fn count_w(ui: &Ui, n: usize) -> f32 {
    2. * sign_r(ui) + space::XS + crate::csd::text_w(ui, &n.min(MOST).to_string())
}

/// The room between the errors and the warnings.
fn between(ui: &Ui) -> f32 {
    sign_r(ui) * 1.1
}

/// The widths the header's Checks button can have, the widest first: the word with both counts, with one of them, and only the
/// counts. The header takes one by the room it has and never by what there is to count, so that nothing moves when a result comes.
pub fn button_widths(ui: &Ui) -> [f32; 3] {
    let pad = 2. * crate::csd::HEADER_PAD;
    let word = pad + crate::csd::text_w(ui, tr("Checks"));
    let one = count_w(ui, MOST);
    let both = 2. * one + between(ui);
    let counts = word.max(pad + both);
    let single = (word + space::S + one).max(counts);
    [(word + space::M + both).max(single), single, counts]
}

impl App {
    /// The header's Checks button: the word, and at its right the errors and then the warnings, each a sign and a number. Counts that
    /// do not fit beside the word take its place. While a newer result is worked out the last counts stay, grey. A tick means a
    /// checked program without findings.
    pub(crate) fn checks_button(&mut self, ui: &mut Ui, w: f32) {
        let counts = Counts::of(&self.tp);
        let list: Vec<_> = counts.map_or(vec![], |c| c.signs().collect());
        let mut need: f32 = list.iter().map(|(_, n)| count_w(ui, *n)).sum();
        need += match list.len() {
            0 => 2. * sign_r(ui),
            n => between(ui) * (n - 1) as f32,
        };
        let pad = crate::csd::HEADER_PAD;
        let fits = 2. * pad + crate::csd::text_w(ui, tr("Checks")) + space::S + need <= w + 0.5;
        let word = if fits || list.is_empty() {
            tr("Checks")
        } else {
            ""
        };
        let mut b = egui::Button::new((word, egui::Atom::grow()))
            .min_size(egui::vec2(w, theme::CONTROL_HEIGHT));
        if self.ui.win.checks {
            b = b.fill(ui.visuals().widgets.active.weak_bg_fill);
        }
        let r = ui.add(b);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Checks")));
        let r = r.on_hover_ui(|ui| {
            let waiting = super::unavailable(&self.tp);
            match (counts, waiting) {
                (Some(c), None) => ui.label(c.words()),
                (Some(c), Some(why)) => {
                    ui.label(why);
                    ui.weak(tr_f(
                        "Before the last change: {counts}",
                        &[("counts", &c.words())],
                    ))
                }
                (None, why) => ui.label(why.unwrap_or_default()),
            };
            ui.weak(tr("All the warnings about the toolpath"));
        });
        if let Some(c) = counts {
            let mut at = r.rect.shrink2(egui::vec2(pad, 0.));
            if !fits {
                at = egui::Rect::from_center_size(at.center(), egui::vec2(need, w));
            }
            if fits || !list.is_empty() {
                paint(ui, at, c.current, &list);
            }
        }
        if r.clicked() {
            let ctx = ui.ctx().clone();
            self.run_action_from(
                &ctx,
                ActionId::Checks,
                patiocnc_core::usage::Surface::Header,
            );
        }
    }
}

/// The counts, or a tick when there are none, against the right end of `at`.
fn paint(ui: &Ui, at: egui::Rect, current: bool, list: &[(Level, usize)]) {
    let r = sign_r(ui);
    let dark = ui.visuals().dark_mode;
    let weak = ui.visuals().weak_text_color();
    let y = at.center().y;
    let mut x = at.right();
    if list.is_empty() {
        let col = if current {
            theme::status(dark).success
        } else {
            weak
        };
        let h = ui.text_style_height(&egui::TextStyle::Button);
        paint_sign(ui.painter(), egui::pos2(x - r, y), Sign::Done, h, col);
        return;
    }
    let font = egui::TextStyle::Button.resolve(ui.style());
    for &(level, n) in list.iter().rev() {
        let (sign, text) = if current {
            (crate::msg::colour(level, dark), ui.visuals().text_color())
        } else {
            (weak, weak)
        };
        let n = ui.painter().text(
            egui::pos2(x, y),
            egui::Align2::RIGHT_CENTER,
            n.min(MOST),
            font.clone(),
            text,
        );
        x = n.left() - space::XS - r;
        crate::msg::paint_sign_sized(ui.painter(), egui::pos2(x, y), level, sign, r);
        x -= r + between(ui);
    }
}
