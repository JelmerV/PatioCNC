//! How many findings there are, by severity: the header's Checks button, the Job summary and the export review show the same
//! counts, and none of them prints a finding.
use super::Drawn;
use crate::app::{actions::ActionId, App, Level, Toolpaths};
use crate::panels::opstate::{paint_sign, Sign};
use crate::theme::{self, space};
use eframe::egui::{self, Ui};
use patiocnc_core::checks::Finding;
use patiocnc_core::i18n::{tr, tr_f, tr_n};

/// The sign a finding has wherever it is shown.
pub fn level(f: &Finding) -> Level {
    if f.kind.is_error() {
        Level::Error
    } else {
        Level::Warning
    }
}

/// How many findings of each severity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub errors: usize,
    pub warnings: usize,
}

impl Tally {
    fn of<'a>(found: impl Iterator<Item = &'a Finding>) -> Self {
        found.fold(Self::default(), |mut t, f| {
            match level(f) {
                Level::Error => t.errors += 1,
                _ => t.warnings += 1,
            }
            t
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

/// The findings on hand by severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// Those of the toolpath checks. `None` when nothing is known: no program, or none that was ever checked.
    pub toolpath: Option<Tally>,
    /// Those of the drawing, which are always of the project as it is now.
    pub drawing: Tally,
    /// The toolpath's are of the program on hand. When not, they are the last ones known and must look it.
    pub current: bool,
}

impl Counts {
    /// `None` when there is nothing to count and nothing to say that there is none.
    pub fn of(tp: &Toolpaths, drawn: &Drawn) -> Option<Self> {
        let current = super::unavailable(tp).is_none();
        let on_its_way = tp.gen_stale() || tp.jobs.checks_job.is_some();
        let known = current || !tp.state.checks.is_empty() || (on_its_way && tp.checked_before());
        let known = known && tp.state.output.is_some();
        let drawing = Tally::of(drawn.iter().map(|(_, f)| f));
        (known || drawing.total() > 0).then(|| Self {
            toolpath: known.then(|| Tally::of(tp.state.checks.findings())),
            drawing,
            current,
        })
    }

    /// Both together.
    pub fn all(self) -> Tally {
        let t = self.toolpath.unwrap_or_default();
        Tally {
            errors: t.errors + self.drawing.errors,
            warnings: t.warnings + self.drawing.warnings,
        }
    }

    /// The counts with their signs, and whether all that each counts is known to hold now.
    fn signs(self) -> impl Iterator<Item = (Level, usize, bool)> {
        let old = self.toolpath.filter(|_| !self.current).unwrap_or_default();
        self.all().signs().map(move |(level, n)| {
            let old = match level {
                Level::Error => old.errors,
                _ => old.warnings,
            };
            (level, n, old == 0)
        })
    }
}

/// What is said when the program is copied to the clipboard, which does not ask first as an export does.
pub fn copied(tp: &Toolpaths, drawn: &Drawn) -> (Level, String) {
    if super::unavailable(tp).is_some() || tp.checks_failed() {
        let text = tr("G-code copied, but its checks have not finished: whether it has errors or warnings is not known.");
        return (Level::Warning, text.into());
    }
    let all = Counts::of(tp, drawn).map(Counts::all).unwrap_or_default();
    if all.total() == 0 {
        return (Level::Info, tr("G-code copied.").into());
    }
    let counts: [(&str, &dyn std::fmt::Display); 1] = [("counts", &all.words())];
    let text = tr_f("G-code copied. The job has {counts}: see Checks.", &counts);
    (Level::Warning, text)
}

/// One line with the counts, or why there are none yet, and, when there is something to look at, the way to the list. True when the
/// way was taken.
pub fn line(ui: &mut Ui, tp: &Toolpaths, drawn: &Drawn) -> bool {
    let counts = Counts::of(tp, drawn);
    // while the toolpath is not checked, only what the drawing says is known
    let known = match super::unavailable(tp) {
        None => counts.map(Counts::all).unwrap_or_default(),
        Some(why) => {
            match &tp.state.gen_error {
                Some(e) => {
                    crate::msg::line(ui, Level::Error, e);
                }
                None => {
                    ui.add(egui::Label::new(egui::RichText::new(why).weak()).wrap());
                }
            }
            let drawing = counts.map(|c| c.drawing).unwrap_or_default();
            if drawing.total() == 0 {
                return false;
            }
            drawing
        }
    };
    if known.total() == 0 {
        ui.colored_label(
            theme::status(ui.visuals().dark_mode).success,
            tr("✔ No warnings: nothing too deep, outside the machine or in a clamp's way."),
        );
        return false;
    }
    if tp.checks_failed() {
        let why = tr("The checks could not run. They run again after the next change.");
        ui.add(egui::Label::new(egui::RichText::new(why).weak()).wrap());
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        for (level, n) in known.signs() {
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
    /// do not fit beside the word take its place. While a newer result is worked out the last counts stay, grey where they hold a
    /// finding of the older program. A tick means a checked program without findings.
    pub(crate) fn checks_button(&mut self, ui: &mut Ui, w: f32) {
        let drawn = self.drawing_checks();
        let counts = Counts::of(&self.tp, &drawn);
        let list: Vec<_> = counts.map_or(vec![], |c| c.signs().collect());
        let mut need: f32 = list.iter().map(|(_, n, _)| count_w(ui, *n)).sum();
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
            let Some(why) = waiting else {
                ui.label(counts.map(Counts::all).unwrap_or_default().words());
                ui.weak(tr("All the warnings about the toolpath"));
                return;
            };
            ui.label(why);
            if let Some(c) = counts {
                if c.drawing.total() > 0 {
                    ui.label(c.drawing.words());
                }
                if let Some(old) = c.toolpath {
                    ui.weak(tr_f(
                        "Before the last change: {counts}",
                        &[("counts", &old.words())],
                    ));
                }
            }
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
fn paint(ui: &Ui, at: egui::Rect, current: bool, list: &[(Level, usize, bool)]) {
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
    for &(level, n, holds) in list.iter().rev() {
        let (sign, text) = if holds {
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
