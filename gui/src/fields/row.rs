//! A section of form rows laid out by one calculation (`docs/engineering/interface.md`, *Form rows*): the labels, controls, units and
//! reset buttons of related rows are measured at the current font, units and language, then placed together.
//!
//! - **Side by side** while it fits: the labels share a column (as wide as the longest, or narrower with the labels wrapped
//!   between words), [`GAP`] before the controls, the unit right after its value in a column of its own, then a reset slot.
//! - **Stacked** when a label and its control cannot share the width: every label goes above its control, wrapping, for the
//!   whole section at once, so neighbouring rows never mix the two layouts. Only a switch that is too wide beside its label
//!   goes under it alone, as a check box has the whole row, while the other rows keep their columns.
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
use patiocnc_core::opkind::{OpKind, Setting};
use patiocnc_core::settings::{FieldContext, FieldKind, FieldValue};

use super::number;
use crate::theme::{self, space};
use draw::draw_line;
pub(crate) use draw::focus_help;
pub use plan::{seg_width, tool_width};
use plan::{Group, Plan};

mod draw;
pub mod focus;
mod plan;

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

/// The heading of a group of sections inside a card ("Tool", "Depth"): [`SECTION_GAP`] above it unless it is the first, its
/// words in the heading face at the body size and the secondary text colour, wrapping. The heading and the space carry the
/// grouping: no line, no frame.
pub fn heading(ui: &mut Ui, title: &str, first: bool) -> Response {
    if !first {
        // the item spacing is there already
        let gap = SECTION_GAP * theme::text_scale(ui.ctx()) - ui.spacing().item_spacing.y;
        ui.add_space(gap.max(0.0));
    }
    let mut font = egui::TextStyle::Heading.resolve(ui.style());
    font.size = egui::TextStyle::Body.resolve(ui.style()).size;
    let ink = ui.visuals().weak_text_color();
    ui.add(egui::Label::new(egui::RichText::new(title).font(font).color(ink)).wrap())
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
    /// A custom control that can be narrower than its width (it cuts its text short or turns into a drop-down).
    narrows: bool,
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

/// The layout each section found in a frame, kept in the context's data for the inspector width proof.
#[cfg(test)]
pub(crate) mod seen {
    use eframe::egui;

    #[derive(Clone, Copy, Debug)]
    pub struct Seen {
        /// The labels were above their controls.
        pub stacked: bool,
        /// The width the section had, and what its widest line took.
        pub avail: f32,
        pub used: f32,
    }

    fn key() -> egui::Id {
        egui::Id::unique("sections_seen_for_tests")
    }

    pub(super) fn push(ctx: &egui::Context, stacked: bool, avail: f32, used: f32) {
        let s = Seen {
            stacked,
            avail,
            used,
        };
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Seen>>(key()).push(s));
    }

    /// The sections seen since the last call.
    pub fn take(ctx: &egui::Context) -> Vec<Seen> {
        ctx.data_mut(|d| d.remove_temp::<Vec<Seen>>(key()))
            .unwrap_or_default()
    }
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
            narrows: false,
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

    /// The last row (a custom one) may be narrower than its width when the section is: it gets what the section has, and
    /// draws in that (a switch turns into a drop-down, `fields::choice`; a name is cut short).
    pub fn narrows(self) -> Self {
        self.last(|r| r.narrows = true)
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
        #[cfg(test)]
        seen::push(ui.ctx(), plan.stacked, avail, plan.used);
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

#[cfg(test)]
mod tests;
