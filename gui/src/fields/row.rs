//! A section of form rows laid out by one calculation (workspace plan, *Form layout* rules 1–5): the labels, controls, units and
//! reset buttons of related rows are measured at the current font, units and language, then placed together.
//!
//! - **Side by side** while it fits: the labels share a column (as wide as the longest, or narrower with the labels wrapped
//!   between words), [`GAP`] before the controls, the unit right after its value in a column of its own, then a reset slot.
//! - **Stacked** when a label and its control cannot share the width: every label goes above its control, wrapping, for the
//!   whole section at once, so neighbouring rows never mix the two layouts.
//! - A row added with [`Section::beside`] shares the line of the row before it while both fit and gets its own row otherwise.
//! - A numeric control is as wide as its text needs ([`super::number::need_width`]); the numeric controls of a section share
//!   the widest of those widths, so their values and units line up. Nothing is shrunk or cut to fewer decimals.
//! - A row with a default to go back to keeps a slot for its reset button right after its unit, whether the button shows or
//!   not, so the button appearing moves nothing; the numeric rows share their width and unit column, so their slots line up.
//! - Every row's widgets live under an id made from the section and the row's key, never from the layout, so focus, the text
//!   being typed and the Tab order (the order of the rows) are the same in both layouts.
//! - Help: the label and the control show the row's tip on hover, and the control shows it while it has keyboard focus. A
//!   greyed-out row says why on hover (`widgets::why_ui`), and its label takes keyboard focus to say it there too.
//!
//! Spacing comes from the theme and grows with the text: [`GAP`] between label and control, [`ROW_GAP`] between rows and
//! [`SECTION_GAP`] between sections ([`section_gap`]).
use eframe::egui::{self, Response, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::opkind::{OpKind, Setting};
use patiocnc_core::settings::{FieldContext, FieldKind, FieldValue};

use super::number;
use crate::theme::{self, space};
use crate::widgets::{self, Tip};

/// Between a label and its control, before scaling with the text.
pub const GAP: f32 = space::M;
/// Between two rows.
pub const ROW_GAP: f32 = space::XS;
/// Between two sections.
pub const SECTION_GAP: f32 = space::L;

/// The space between two sections, scaled with the text.
pub fn section_gap(ui: &mut Ui) {
    ui.add_space(SECTION_GAP * theme::text_scale(ui.ctx()));
}

/// The value a row's reset button puts back.
#[derive(Clone, Debug, PartialEq)]
pub enum Reset {
    Number(f64),
    Value(FieldValue),
    /// The caller puts the default back when [`RowOutput::reset`] says the button was used (an override that is cleared, a
    /// second tool that is taken off): the button shows while [`Section::overridden`] says so.
    Clear,
}

impl From<f64> for Reset {
    fn from(v: f64) -> Reset {
        Reset::Number(v)
    }
}

impl From<FieldValue> for Reset {
    fn from(v: FieldValue) -> Reset {
        Reset::Value(v)
    }
}

/// What a custom row draws: given the width it may use, returns the control's response.
type Draw<'a> = Box<dyn FnOnce(&mut Ui, f32) -> Response + 'a>;

enum Control<'a> {
    /// A number of a numeric field kind (mm for a length).
    Number { kind: FieldKind, v: &'a mut f64 },
    /// Any field kind with its value; numeric kinds draw as [`Control::Number`].
    Value {
        kind: FieldKind,
        v: &'a mut FieldValue,
        ctx: &'a FieldContext<'a>,
    },
    /// A check box whose words are the label.
    Check(&'a mut bool),
    /// The caller's own control, `width` wide.
    Custom { width: f32, draw: Draw<'a> },
}

struct Row<'a> {
    key: egui::Id,
    label: String,
    tip: Option<String>,
    why: Option<String>,
    reset: Option<Reset>,
    /// The words of the reset button, in place of "Back to the default, …".
    reset_tip: Option<String>,
    /// Whether the row holds an override: its reset button shows by this, not by the value.
    overridden: Option<bool>,
    unit: Option<String>,
    /// A short readout after the unit and the reset slot.
    note: Option<String>,
    beside: bool,
    control: Control<'a>,
}

/// A group of form rows drawn with one layout calculation. Build it with the row methods, give the last row its help, reason,
/// reset or unit with the modifiers, then [`Section::show`] it.
///
/// ```ignore
/// let out = Section::new("pocket-depths")
///     .setting(kind, Setting::Depth, tr("Depth"), &mut p.depth).reset(3.0)
///     .setting(kind, Setting::PassDepth, tr("Pass"), &mut pass).beside()
///     .value("dir", tr("Direction"), dir_kind, &mut dir, &fctx).tip(dir_help)
///     .show(ui);
/// ```
pub struct Section<'a> {
    salt: egui::Id,
    rows: Vec<Row<'a>>,
    label_min: f32,
    group: Option<egui::Id>,
    /// The last row asked for was not added (a setting without a numeric field): the modifiers after it change nothing.
    skipped: bool,
}

/// What a row did this frame.
#[derive(Clone, Debug)]
pub struct RowOutput {
    /// The row's key, as [`egui::Id::unique`] makes it from the key given to the row.
    pub key: egui::Id,
    pub changed: bool,
    /// The row's reset button was used this frame (`changed` is set too).
    pub reset: bool,
    /// Where the label and the control were drawn (a check row: the box and its words, twice).
    #[cfg(test)]
    pub rects: (egui::Rect, egui::Rect),
    /// The control's id.
    #[cfg(test)]
    pub id: egui::Id,
    /// The reset slot, where the section has one.
    #[cfg(test)]
    pub reset_slot: Option<egui::Rect>,
}

/// What a section did this frame.
#[derive(Clone, Debug, Default)]
pub struct SectionOutput {
    /// Some row's value changed.
    pub changed: bool,
    /// The labels were above their controls.
    pub stacked: bool,
    pub rows: Vec<RowOutput>,
}

impl SectionOutput {
    /// What the row made with `key` did (a setting's key is its name), if the section had it.
    pub fn row(&self, key: impl std::hash::Hash + std::fmt::Debug) -> Option<&RowOutput> {
        let key = egui::Id::unique(key);
        self.rows.iter().find(|r| r.key == key)
    }

    /// Whether the row made with `key` changed its value this frame.
    pub fn changed(&self, key: impl std::hash::Hash + std::fmt::Debug) -> bool {
        self.row(key).is_some_and(|r| r.changed)
    }

    /// Whether the reset button of the row made with `key` was used this frame.
    pub fn reset(&self, key: impl std::hash::Hash + std::fmt::Debug) -> bool {
        self.row(key).is_some_and(|r| r.reset)
    }
}

/// Where the row made with key `key` (as [`RowOutput::key`]) last drew its control and its reset slot, kept in the context's
/// data for the tests that click them.
#[cfg(test)]
pub(crate) fn drawn_at(key: egui::Id) -> egui::Id {
    egui::Id::unique("row_drawn_for_tests").with(key)
}

/// What every row of a section is drawn with.
struct Ctx<'p> {
    plan: &'p Plan,
    /// The spacing the controls are drawn with (the section's own sets the gaps between rows).
    spacing: &'p egui::style::Spacing,
    section: egui::Id,
}

impl<'a> Section<'a> {
    /// A section whose ids are made from `id_salt` (unique among the sections of its parent).
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Section {
            salt: egui::Id::unique(id_salt),
            rows: vec![],
            label_min: 0.0,
            group: None,
            skipped: false,
        }
    }

    /// Lays the section out with the other sections of `group` (the sections of one card): their labels share one column, and
    /// when one of them puts its labels above its controls, all of them do (from the next frame; a repaint is asked for).
    pub fn group(mut self, group: egui::Id) -> Self {
        self.group = Some(group);
        self
    }

    /// The label column is at least `w` wide while the rows are side by side, so the controls of neighbouring sections (the
    /// sections of one card) start in one column.
    pub fn label_min(mut self, w: f32) -> Self {
        self.label_min = w;
        self
    }

    fn push(
        mut self,
        key: impl std::hash::Hash + std::fmt::Debug,
        label: impl Into<String>,
        c: Control<'a>,
    ) -> Self {
        self.skipped = false;
        self.rows.push(Row {
            key: egui::Id::unique(key),
            label: label.into(),
            tip: None,
            why: None,
            reset: None,
            reset_tip: None,
            overridden: None,
            unit: None,
            note: None,
            beside: false,
            control: c,
        });
        self
    }

    /// A number of a numeric field `kind` (length in mm, angle, count, percentage, seconds), labelled `label`.
    pub fn number(
        self,
        key: impl std::hash::Hash + std::fmt::Debug,
        label: impl Into<String>,
        kind: FieldKind,
        v: &'a mut f64,
    ) -> Self {
        self.push(key, label, Control::Number { kind, v })
    }

    /// Operation setting `s` of an operation of `op` (`v` in the setting's unit: mm, degrees, %, seconds or a count) with its
    /// field's limits (`Setting::field_kind`); a setting without a numeric field draws nothing.
    pub fn setting(
        mut self,
        op: OpKind,
        s: Setting,
        label: impl Into<String>,
        v: &'a mut f64,
    ) -> Self {
        match s.field_kind(op) {
            Ok(
                kind @ (FieldKind::Length { .. }
                | FieldKind::Angle { .. }
                | FieldKind::Count { .. }
                | FieldKind::Percent { .. }
                | FieldKind::Seconds { .. }),
            ) => self.number(s.name(), label, kind, v),
            _ => {
                self.skipped = true;
                self
            }
        }
    }

    /// A value of any field kind; numbers draw as [`Section::number`] does, a choice as a switch or a drop-down, a tool as the
    /// project's cutters.
    pub fn value(
        self,
        key: impl std::hash::Hash + std::fmt::Debug,
        label: impl Into<String>,
        kind: FieldKind,
        v: &'a mut FieldValue,
        ctx: &'a FieldContext<'a>,
    ) -> Self {
        self.push(key, label, Control::Value { kind, v, ctx })
    }

    /// A check box with `label` as its words, across the row.
    pub fn check(
        self,
        key: impl std::hash::Hash + std::fmt::Debug,
        label: impl Into<String>,
        on: &'a mut bool,
    ) -> Self {
        self.push(key, label, Control::Check(on))
    }

    /// The caller's own control, `width` points wide at the current font: `draw` gets the width and returns its response
    /// (`changed()` counts as a change of the row).
    pub fn custom(
        self,
        key: impl std::hash::Hash + std::fmt::Debug,
        label: impl Into<String>,
        width: f32,
        draw: impl FnOnce(&mut Ui, f32) -> Response + 'a,
    ) -> Self {
        self.push(
            key,
            label,
            Control::Custom {
                width,
                draw: Box::new(draw),
            },
        )
    }

    fn last(mut self, f: impl FnOnce(&mut Row<'a>)) -> Self {
        if self.skipped {
            return self;
        }
        if let Some(r) = self.rows.last_mut() {
            f(r);
        }
        self
    }

    /// The help of the last row: on hover of its label and control, and while the control has keyboard focus.
    pub fn tip(self, text: impl Into<String>) -> Self {
        let t = text.into();
        self.last(|r| r.tip = (!t.is_empty()).then_some(t))
    }

    /// Greys the last row out when `why` gives the reason.
    pub fn off(self, why: Option<impl Into<String>>) -> Self {
        let w = why.map(Into::into);
        self.last(|r| r.why = w)
    }

    /// Gives the last row a reset button that puts `to` back; it shows while the value differs.
    pub fn reset(self, to: impl Into<Reset>) -> Self {
        let to = to.into();
        self.last(|r| r.reset = Some(to))
    }

    /// The words of the last row's reset button (its help), in place of "Back to the default, …".
    pub fn reset_tip(self, text: impl Into<String>) -> Self {
        let t = text.into();
        self.last(|r| r.reset_tip = Some(t))
    }

    /// Whether the last row holds an override of a default: its reset button shows while it does, whatever the value (an
    /// override that happens to equal the default can still be taken off).
    pub fn overridden(self, on: bool) -> Self {
        self.last(|r| r.overridden = Some(on))
    }

    /// The unit after the last row's value, in place of its kind's own.
    pub fn unit(self, text: impl Into<String>) -> Self {
        let t = text.into();
        self.last(|r| r.unit = Some(t))
    }

    /// A short readout after the last row's value and reset slot ("3 layers", "of the tool diameter"): on the row's line when
    /// it fits there, else wrapping on a line of its own under the control.
    pub fn note(self, text: impl Into<String>) -> Self {
        let t = text.into();
        self.last(|r| r.note = (!t.is_empty()).then_some(t))
    }

    /// The last row competes for the line of the row before it: it shares it while both fit side by side, and gets its own
    /// row otherwise.
    pub fn beside(self) -> Self {
        self.last(|r| r.beside = true)
    }

    /// Measures every row and draws the section.
    pub fn show(self, ui: &mut Ui) -> SectionOutput {
        let avail = ui.available_width();
        // the section's own layout first; the group's, and a wider label column, can change it
        let own = Plan::new(ui, &self.rows, avail, false, 0.0);
        let (mut stack, mut label_min) = (false, self.label_min);
        if let Some(g) = self.group {
            let shared = Group::meet(ui, g, own.stacked, own.label_w);
            stack = shared.stacked;
            label_min = label_min.max(shared.label_w);
        }
        let plan = if stack || label_min > own.label_w {
            Plan::new(ui, &self.rows, avail, stack, label_min)
        } else {
            own
        };
        let id = ui.make_persistent_id(self.salt);
        let mut out = SectionOutput {
            stacked: plan.stacked,
            ..Default::default()
        };
        let spacing = ui.spacing().clone();
        // rows go down, whatever the layout around the section
        let down = egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min));
        ui.scope_builder(down, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, plan.row_gap);
            let mut rows = self.rows.into_iter().enumerate().peekable();
            while let Some((i, row)) = rows.next() {
                // a row that shares this line comes right after it
                let next = rows
                    .next_if(|(j, r)| r.beside && plan.inline.get(*j).copied().unwrap_or(false))
                    .map(|(_, r)| r);
                let cx = Ctx {
                    plan: &plan,
                    spacing: &spacing,
                    section: id,
                };
                let o = draw_line(ui, &cx, i, row, next);
                out.changed |= o.iter().any(|r| r.changed);
                out.rows.extend(o);
            }
        });
        out
    }
}

/// What the sections of a group ([`Section::group`]) found in the last frame: whether any put its labels above, and the widest
/// label column side by side.
#[derive(Clone, Copy, Default)]
struct Group {
    frame: u64,
    stacked: bool,
    label_w: f32,
    /// The sections met this frame.
    n: usize,
    last: (bool, f32),
    last_n: usize,
}

impl Group {
    /// Adds this section's own layout to the group's frame and returns what the group found in the frame before.
    fn meet(ui: &Ui, id: egui::Id, stacked: bool, label_w: f32) -> Group {
        let frame = ui.ctx().cumulative_frame_nr();
        let mut g = ui.data(|d| d.get_temp::<Group>(id)).unwrap_or_default();
        if g.frame != frame {
            g = Group {
                frame,
                last: (g.stacked, g.label_w),
                last_n: g.n,
                ..Default::default()
            };
        }
        g.n += 1;
        g.stacked |= stacked;
        if !stacked {
            g.label_w = g.label_w.max(label_w);
        }
        ui.data_mut(|d| d.insert_temp(id, g));
        // a section that changes what the group found is laid out by it in the next frame; and once as many sections as
        // in the last frame have met, a group that now finds less (a narrower column, nothing stacked) is laid out again too
        let grew = (stacked && !g.last.0) || (!stacked && label_w > g.last.1 + 0.5);
        let differs = g.stacked != g.last.0 || (g.label_w - g.last.1).abs() > 0.5;
        if grew || (g.n == g.last_n && differs) {
            ui.ctx().request_repaint();
        }
        Group {
            stacked: g.last.0,
            label_w: g.last.1,
            ..g
        }
    }
}

/// The layout of one section: measured once, before anything is drawn.
struct Plan {
    stacked: bool,
    /// The label column (side by side) or the whole width (stacked).
    label_w: f32,
    /// Each row's control width.
    ctrl: Vec<f32>,
    /// Whether each row takes the unit column: every numeric row (a count too, so the columns line up) and a row with a unit.
    has_unit: Vec<bool>,
    unit_w: f32,
    reset_w: f32,
    gap: f32,
    small_gap: f32,
    row_gap: f32,
    /// Rows with [`Section::beside`] that share the line of the row before.
    inline: Vec<bool>,
    /// Each row's label width on one line.
    label_one: Vec<f32>,
}

impl Plan {
    /// `stack`: put the labels above whatever fits; `label_min`: the label column side by side is at least this wide (as
    /// far as the room allows).
    fn new(ui: &Ui, rows: &[Row], avail: f32, stack: bool, label_min: f32) -> Plan {
        let s = theme::text_scale(ui.ctx());
        let (gap, small_gap, row_gap) = (GAP * s, space::XS * s, ROW_GAP * s);
        let font = egui::TextStyle::Body.resolve(ui.style());
        let width = |t: &str| {
            ui.painter()
                .layout_no_wrap(t.to_string(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        };
        let is_check = |r: &Row| matches!(r.control, Control::Check(_));
        let label_one: Vec<f32> = rows.iter().map(|r| width(&r.label).ceil()).collect();
        let word = |r: &Row| {
            r.label
                .split_whitespace()
                .map(&width)
                .fold(0.0_f32, f32::max)
                .ceil()
        };
        // numeric controls share the widest width any of them needs
        let mut ctrl: Vec<f32> = rows.iter().map(|r| control_width(ui, r)).collect();
        let numeric = |r: &Row| match &r.control {
            Control::Number { .. } => true,
            Control::Value { kind, .. } => number::shown(ui, *kind).is_some(),
            _ => false,
        };
        let num_w = rows
            .iter()
            .zip(&ctrl)
            .filter(|(r, _)| numeric(r))
            .map(|(_, w)| *w)
            .fold(0.0_f32, f32::max);
        for (r, w) in rows.iter().zip(ctrl.iter_mut()) {
            if numeric(r) {
                *w = num_w;
            }
        }
        // a picker or a text field (not a number, not a switch) is never wider than the section: its text is cut short
        for (r, w) in rows.iter().zip(ctrl.iter_mut()) {
            let shrinks = match &r.control {
                Control::Value { kind, .. } => match kind {
                    FieldKind::Tool | FieldKind::Text { .. } => true,
                    FieldKind::Choice(opts) => opts.len() > 3,
                    _ => false,
                },
                _ => false,
            };
            if shrinks {
                *w = w.min(
                    avail
                        - if r.reset.is_some() {
                            small_gap + ui.spacing().interact_size.y
                        } else {
                            0.0
                        },
                );
            }
        }
        let unit_w = rows
            .iter()
            .map(|r| width(&unit_of(ui, r)))
            .fold(0.0_f32, f32::max)
            .ceil();
        let unit_cell = if unit_w > 0.0 {
            small_gap + unit_w
        } else {
            0.0
        };
        let reset_w = if rows.iter().any(|r| r.reset.is_some()) {
            small_gap + ui.spacing().interact_size.y
        } else {
            0.0
        };
        // a row's line: its control, its unit (in the unit column, when it has one), its reset slot (when it can reset)
        let has_unit: Vec<bool> = rows
            .iter()
            .map(|r| numeric(r) || !unit_of(ui, r).is_empty())
            .collect();
        let line: Vec<f32> = rows
            .iter()
            .zip(&ctrl)
            .zip(&has_unit)
            .map(|((r, w), u)| {
                w + if *u { unit_cell } else { 0.0 } + if r.reset.is_some() { reset_w } else { 0.0 }
            })
            .collect();
        let need = rows
            .iter()
            .zip(&line)
            .filter(|(r, _)| !is_check(r))
            .map(|(_, w)| *w)
            .fold(0.0_f32, f32::max);
        let labelled = || rows.iter().zip(&label_one).filter(|(r, _)| !is_check(r));
        let widest = labelled().map(|(_, w)| *w).fold(0.0_f32, f32::max);
        let shortest_wrap = rows
            .iter()
            .filter(|r| !is_check(r))
            .map(word)
            .fold(0.0_f32, f32::max);
        let room = avail - gap - need;
        let stacked = labelled().next().is_some() && (stack || room < shortest_wrap);
        let label_w = if stacked {
            avail
        } else {
            widest.max(label_min).min(room.max(0.0))
        };
        // a row beside another shares its line when it all fits: label, gap, control, two gaps, label, gap, control (`draw_line`)
        let inline = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                !stacked
                    && r.beside
                    && i > 0
                    && !is_check(r)
                    && !is_check(&rows[i - 1])
                    && !rows[i - 1].beside
                    && label_w + 4.0 * gap + 2.0 * need + label_one[i] <= avail
            })
            .collect();
        Plan {
            stacked,
            label_w,
            ctrl,
            has_unit,
            unit_w,
            reset_w,
            gap,
            small_gap,
            row_gap,
            inline,
            label_one,
        }
    }
}

/// The unit a row shows after its control.
fn unit_of(ui: &Ui, r: &Row) -> String {
    if let Some(u) = &r.unit {
        return u.clone();
    }
    match &r.control {
        Control::Number { kind, .. } | Control::Value { kind, .. } => {
            number::unit(ui, *kind).to_string()
        }
        _ => String::new(),
    }
}

/// The width a row's control needs at the current font.
fn control_width(ui: &Ui, r: &Row) -> f32 {
    let s = theme::text_scale(ui.ctx());
    match &r.control {
        Control::Number { kind, v } => number::need_width(ui, *kind, **v),
        Control::Value { kind, v, ctx } => match (kind, number_of(v)) {
            (_, Some(x)) if number::shown(ui, *kind).is_some() => number::need_width(ui, *kind, x),
            (FieldKind::Choice(opts), _) => {
                let labels: Vec<&str> = opts.iter().map(|o| tr(o.label)).collect();
                if matches!(opts.len(), 2 | 3) {
                    seg_width(ui, &labels)
                } else {
                    widgets::combo_fit(ui, &labels)
                }
            }
            // a cutter's name is cut short with an ellipsis rather than widening the form past a sensible width
            (FieldKind::Tool, _) => {
                let names: Vec<&str> = std::iter::once(tr("None"))
                    .chain(ctx.tools.iter().map(|t| t.name.as_str()))
                    .collect();
                widgets::combo_fit(ui, &names).min(TOOL_W * s)
            }
            (FieldKind::Text { .. }, _) => 2.0 * widgets::FIELD_W * s,
            _ => ui.spacing().interact_size.y,
        },
        Control::Check(_) => 0.0,
        Control::Custom { width, .. } => *width,
    }
}

/// The width of a switch of two or three `labels` (`zoomcard::seg2`, `seg3`), as they size their parts.
pub fn seg_width(ui: &Ui, labels: &[&str]) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let w = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.to_string(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max)
        .ceil()
        + 22.0;
    w * labels.len() as f32
}

/// The widest a tool picker grows before a name is cut short, before scaling with the text.
const TOOL_W: f32 = 200.0;

/// The number a numeric field value holds.
fn number_of(v: &FieldValue) -> Option<f64> {
    match v {
        FieldValue::Length(x)
        | FieldValue::Angle(x)
        | FieldValue::Percent(x)
        | FieldValue::Seconds(x) => Some(*x),
        FieldValue::Count(n) => Some(*n as f64),
        _ => None,
    }
}

/// `v` with its number replaced by `x`.
fn with_number(v: &FieldValue, x: f64) -> FieldValue {
    match v {
        FieldValue::Length(_) => FieldValue::Length(x),
        FieldValue::Angle(_) => FieldValue::Angle(x),
        FieldValue::Percent(_) => FieldValue::Percent(x),
        FieldValue::Seconds(_) => FieldValue::Seconds(x),
        FieldValue::Count(_) => FieldValue::Count(x.round() as i64),
        other => other.clone(),
    }
}

/// Draws one line of the section: a row, and the row that shares its line. Returns what each did.
fn draw_line(ui: &mut Ui, cx: &Ctx, i: usize, row: Row, next: Option<Row>) -> Vec<RowOutput> {
    let (plan, section) = (cx.plan, cx.section);
    if matches!(row.control, Control::Check(_)) {
        return vec![check_row(ui, cx, row)];
    }
    let h = ui.spacing().interact_size.y;
    if plan.stacked {
        let label = label_galley(ui, &row.label, plan.label_w);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(plan.label_w, label.size().y),
            egui::Sense::hover(),
        );
        let lr = paint_label(ui, section, &row, rect, label);
        let (o, below) = ui
            .horizontal(|ui| control_cells(ui, cx, i, row, lr, false, true))
            .inner;
        notes_below(ui, 0.0, below.into_iter());
        return vec![o];
    }
    let mut outs = vec![];
    let mut below = vec![];
    ui.horizontal(|ui| {
        let cell = |ui: &mut Ui, w: f32, row: &Row| {
            let label = label_galley(ui, &row.label, w);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(w, label.size().y.max(h)), egui::Sense::hover());
            (rect, label)
        };
        let (rect, label) = cell(ui, plan.label_w, &row);
        let lr = paint_label(ui, section, &row, rect, label);
        ui.add_space(plan.gap);
        let shared = next.is_some();
        let (o, n) = control_cells(ui, cx, i, row, lr, true, !shared);
        outs.push(o);
        below.extend(n);
        if let Some(second) = next {
            ui.add_space(2.0 * plan.gap);
            let (rect, label) = cell(ui, plan.label_one[i + 1], &second);
            let lr = paint_label(ui, section, &second, rect, label);
            ui.add_space(plan.gap);
            let (o, n) = control_cells(ui, cx, i + 1, second, lr, true, false);
            outs.push(o);
            below.extend(n);
        }
    });
    notes_below(ui, plan.label_w + plan.gap, below.into_iter());
    outs
}

/// The notes that did not fit on their row's line, wrapping under the controls (`indent` from the section's left edge).
fn notes_below(ui: &mut Ui, indent: f32, notes: impl Iterator<Item = String>) {
    for n in notes {
        ui.horizontal(|ui| {
            ui.add_space(indent);
            ui.add(egui::Label::new(egui::RichText::new(n).weak()).wrap());
        });
    }
}

fn label_galley(ui: &Ui, text: &str, w: f32) -> std::sync::Arc<egui::Galley> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().layout(
        text.to_string(),
        font,
        ui.visuals().text_color(),
        w.max(1.0),
    )
}

/// Paints a label in `rect` (centred on the control's line when it fits on one) and makes it a place for the row's help: a
/// greyed-out row's label takes keyboard focus, so its reason can be read without a pointer.
fn paint_label(
    ui: &mut Ui,
    section: egui::Id,
    row: &Row,
    rect: egui::Rect,
    g: std::sync::Arc<egui::Galley>,
) -> Response {
    let y = rect.center().y - g.size().y / 2.0;
    let col = if row.why.is_some() {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    ui.painter().galley(egui::pos2(rect.left(), y), g, col);
    let sense = if row.why.is_some() {
        egui::Sense::focusable_noninteractive()
    } else {
        egui::Sense::hover()
    };
    let r = ui.interact(rect, section.with(row.key).with("label"), sense);
    if let Some(why) = &row.why {
        let help = help_text(row.tip.as_deref(), Some(why));
        let r2 = r.clone().on_hover_text(&help);
        if r2.has_focus() {
            focus_help(ui, r2.id.with("focus"), rect, &help);
        }
    }
    r
}

/// The row's help and its reason, one under the other.
fn help_text(tip: Option<&str>, why: Option<&str>) -> String {
    [tip, why]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Shows `text` beside `rect` for as long as this is called each frame (help for a control that has keyboard focus).
pub(crate) fn focus_help(ui: &Ui, id: egui::Id, rect: egui::Rect, text: &str) {
    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, rect).show(|ui| {
        ui.label(text);
    });
}

/// The control, its unit, its reset slot and its note (when `inline` and it fits; otherwise it is returned, for under the line),
/// at the row's position on the line.
fn control_cells(
    ui: &mut Ui,
    cx: &Ctx,
    i: usize,
    mut row: Row,
    label: Response,
    beside_label: bool,
    inline: bool,
) -> (RowOutput, Option<String>) {
    let (plan, spacing, section) = (cx.plan, cx.spacing, cx.section);
    let row_id = section.with(row.key);
    let w = plan.ctrl.get(i).copied().unwrap_or(0.0);
    let unit = unit_of(ui, &row);
    let mut builder = egui::UiBuilder::new()
        .scope_id(row_id)
        .layout(egui::Layout::left_to_right(egui::Align::Center));
    if row.why.is_some() {
        builder = builder.disabled();
    }
    // a greyed-out row's label already shows the help with its reason (`paint_label`): pairing it would show the help twice
    let plain_label = row.why.is_none();
    if beside_label && plain_label {
        widgets::wait_for_field(ui.ctx(), &label, &row.label);
    }
    let control = &mut row.control;
    let inner = ui.scope_builder(builder, |ui| {
        *ui.spacing_mut() = spacing.clone();
        draw_control(ui, row_id, control, w)
    });
    let inner = widgets::why_ui(inner, row.why.as_deref());
    let (resp, mut changed) = inner.inner;
    let resp = match &row.tip {
        Some(t) => {
            if !beside_label && plain_label {
                label.clone().on_hover_text(t);
            }
            resp.tip(t)
        }
        None => resp,
    };
    let focused = ui.ctx().memory(|m| m.focused());
    if let Some(t) = &row.tip {
        if !resp.hovered() && (focused == Some(resp.id) || focused == Some(resp.id.with("te"))) {
            focus_help(ui, row_id.with("focus"), resp.rect, t);
        }
    }
    // the unit straight after the value, in a column as wide as the widest unit, then the reset slot: numeric rows share
    // their width, so their units and reset slots line up
    if plan.has_unit.get(i).copied().unwrap_or(false) {
        ui.add_space(plan.small_gap);
        let col = ui.visuals().weak_text_color();
        let g = ui
            .painter()
            .layout_no_wrap(unit, egui::TextStyle::Body.resolve(ui.style()), col);
        let (r, _) =
            ui.allocate_exact_size(egui::vec2(plan.unit_w, g.size().y), egui::Sense::hover());
        ui.painter().galley(r.left_top(), g, col);
    }
    #[cfg(test)]
    let mut reset_slot = None;
    let mut went_back = false;
    if row.reset.is_some() {
        ui.add_space(plan.small_gap);
        let side = plan.reset_w - plan.small_gap;
        let (slot, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
        #[cfg(test)]
        {
            reset_slot = Some(slot);
        }
        if let (Some(to), None) = (&row.reset, &row.why) {
            if row.overridden.unwrap_or_else(|| !at(&row.control, to)) {
                let text = match &row.reset_tip {
                    Some(t) => t.clone(),
                    None => reset_text(ui, &row.control, to),
                };
                if reset_button(ui, row_id.with("reset"), slot, &text) {
                    put(&mut row.control, to);
                    went_back = true;
                    changed = true;
                }
            }
        }
    }
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(drawn_at(row.key), (resp.rect, reset_slot)));
    let mut below = row.note.take();
    if let Some(n) = below.take_if(|n| {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let w = ui
            .painter()
            .layout_no_wrap(n.clone(), font, egui::Color32::WHITE)
            .size()
            .x;
        inline && w + plan.small_gap <= ui.available_width()
    }) {
        ui.add_space(plan.small_gap);
        ui.weak(n);
    }
    let out = RowOutput {
        key: row.key,
        changed,
        reset: went_back,
        #[cfg(test)]
        rects: (label.rect, resp.rect),
        #[cfg(test)]
        id: resp.id,
        #[cfg(test)]
        reset_slot,
    };
    (out, below)
}

/// Draws a row's control `w` wide. Returns its response and whether the value changed.
fn draw_control(ui: &mut Ui, id: egui::Id, c: &mut Control, w: f32) -> (Response, bool) {
    match c {
        Control::Number { kind, v } => {
            let r = number::number(ui, w, *kind, v);
            let ch = r.changed();
            (r, ch)
        }
        Control::Value { kind, v, ctx } => {
            if let Some(mut x) = number_of(v).filter(|_| number::shown(ui, *kind).is_some()) {
                let before = x;
                let r = number::number(ui, w, *kind, &mut x);
                let ch = x != before;
                if ch {
                    **v = with_number(v, x);
                }
                return (r, ch);
            }
            let h = ui.spacing().interact_size.y;
            let (r, nv) = super::value(ui, id.with("value"), [w, h], *kind, v, ctx);
            match nv {
                Some(nv) => {
                    **v = nv;
                    (r, true)
                }
                None => (r, false),
            }
        }
        Control::Check(on) => {
            let r = widgets::check(ui, on, "");
            let ch = r.changed();
            (r, ch)
        }
        Control::Custom { width, draw } => {
            let draw = std::mem::replace(draw, Box::new(|ui: &mut Ui, _| ui.label("")));
            let r = draw(ui, *width);
            let ch = r.changed();
            (r, ch)
        }
    }
}

/// Whether the control holds `to` already.
fn at(c: &Control, to: &Reset) -> bool {
    match (c, to) {
        (Control::Number { v, .. }, Reset::Number(x)) => (**v - x).abs() < 1e-9,
        (Control::Value { v, .. }, Reset::Value(x)) => **v == *x,
        (Control::Value { v, .. }, Reset::Number(x)) => {
            number_of(v).is_some_and(|y| (y - x).abs() < 1e-9)
        }
        (Control::Check(on), Reset::Value(FieldValue::Bool(b))) => **on == *b,
        _ => true,
    }
}

/// Puts `to` back. True when the value changed.
fn put(c: &mut Control, to: &Reset) -> bool {
    if at(c, to) {
        return false;
    }
    match (c, to) {
        (Control::Number { v, .. }, Reset::Number(x)) => **v = *x,
        (Control::Value { v, .. }, Reset::Value(x)) => **v = x.clone(),
        (Control::Value { v, .. }, Reset::Number(x)) => **v = with_number(v, *x),
        (Control::Check(on), Reset::Value(FieldValue::Bool(b))) => **on = *b,
        _ => return false,
    }
    true
}

/// "Back to the default, 3 mm": the help of a reset button.
fn reset_text(ui: &Ui, c: &Control, to: &Reset) -> String {
    let value = match (c, to) {
        (Control::Number { kind, .. } | Control::Value { kind, .. }, Reset::Number(x)) => {
            format!(
                "{} {}",
                number::text(ui, *kind, *x),
                number::unit(ui, *kind)
            )
        }
        (Control::Value { kind, .. }, Reset::Value(v)) => match number_of(v) {
            Some(x) => format!("{} {}", number::text(ui, *kind, x), number::unit(ui, *kind)),
            None => match (kind, v) {
                (FieldKind::Choice(opts), FieldValue::Choice(k)) => opts
                    .iter()
                    .find(|o| o.key == *k)
                    .map_or_else(String::new, |o| tr(o.label).to_string()),
                _ => String::new(),
            },
        },
        _ => String::new(),
    };
    let value = value.trim();
    if value.is_empty() {
        tr("Back to the default").to_string()
    } else {
        tr_f("Back to the default, {value}", &[("value", &value)])
    }
}

/// The reset button in its slot: the undo mark, with its words as help. True when it was used.
fn reset_button(ui: &mut Ui, id: egui::Id, slot: egui::Rect, help: &str) -> bool {
    let r = ui.interact(slot, id, egui::Sense::click());
    let vis = *ui.style().interact(&r);
    if r.hovered() || r.has_focus() {
        ui.painter().rect(
            slot,
            theme::radius::M,
            vis.bg_fill,
            vis.bg_stroke,
            egui::StrokeKind::Middle,
        );
    }
    crate::icons::paint_icon(
        ui.painter(),
        crate::icons::Icon::Undo,
        slot.center(),
        vis.fg_stroke.color,
        theme::icon::SMALL,
    );
    let r = r.on_hover_text(help);
    if r.has_focus() && !r.hovered() {
        focus_help(ui, id.with("focus"), slot, help);
    }
    r.clicked()
}

/// A check row: the box and its words across the row, wrapping.
fn check_row(ui: &mut Ui, cx: &Ctx, mut row: Row) -> RowOutput {
    let (spacing, row_id) = (cx.spacing, cx.section.with(row.key));
    let mut builder = egui::UiBuilder::new()
        .scope_id(row_id)
        .layout(egui::Layout::top_down(egui::Align::Min));
    if row.why.is_some() {
        builder = builder.disabled();
    }
    let label = row.label.clone();
    let inner = ui.scope_builder(builder, |ui| {
        *ui.spacing_mut() = spacing.clone();
        match &mut row.control {
            Control::Check(on) => widgets::check(ui, on, label),
            _ => ui.label(""),
        }
    });
    let inner = widgets::why_ui(inner, row.why.as_deref());
    let resp = inner.inner;
    let resp = match &row.tip {
        Some(t) => resp.tip(t),
        None => resp,
    };
    if let Some(t) = &row.tip {
        if resp.has_focus() && !resp.hovered() {
            focus_help(ui, row_id.with("focus"), resp.rect, t);
        }
    }
    if let Some(why) = &row.why {
        // a greyed-out box takes no focus: the row does, to say why
        let help = help_text(row.tip.as_deref(), Some(why));
        let r = ui.interact(
            resp.rect,
            row_id.with("why"),
            egui::Sense::focusable_noninteractive(),
        );
        if r.has_focus() {
            focus_help(ui, r.id.with("focus"), resp.rect, &help);
        }
    }
    let changed = resp.changed();
    RowOutput {
        key: row.key,
        changed,
        reset: false,
        #[cfg(test)]
        rects: (resp.rect, resp.rect),
        #[cfg(test)]
        id: resp.id,
        #[cfg(test)]
        reset_slot: None,
    }
}

#[cfg(test)]
mod tests;
