//! The layout calculation of a [`Section`](super::Section): what each row needs at the current font, units and language, and
//! where the labels, controls, units and reset slots of the whole section go (side by side or stacked).

use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::settings::{FieldKind, FieldValue};

use super::{number, Control, Row, GAP, ROW_GAP};
use crate::theme::{self, space};
use crate::widgets;

/// What the sections of a group ([`Section::group`]) found in the last frame: whether any put its labels above, and the widest
/// label column side by side.
#[derive(Clone, Copy, Default)]
pub(super) struct Group {
    pub(super) frame: u64,
    pub(super) stacked: bool,
    pub(super) label_w: f32,
    /// The sections met this frame.
    pub(super) n: usize,
    pub(super) last: (bool, f32),
    pub(super) last_n: usize,
}

impl Group {
    /// Adds this section's own layout to the group's frame and returns what the group found in the frame before.
    pub(super) fn meet(ui: &Ui, id: egui::Id, stacked: bool, label_w: f32) -> Group {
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
        ui.data_mut(|d| {
            d.insert_temp(id, g);
            d.get_temp_mut_or_default::<Met>(egui::Id::unique("fields::row::met"))
                .0
                .push(id);
        });
        ui.ctx().add_plugin(Settle);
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

/// The groups met in this pass, for [`Settle`].
#[derive(Clone, Default)]
struct Met(Vec<egui::Id>);

/// At the end of each pass: a group that found something else than in the pass before (a section gone, so a narrower column or
/// nothing stacked) asks for one more pass, laid out with what it found. [`Group::meet`] cannot tell within the pass that a section
/// it met before will not come.
struct Settle;

impl egui::plugin::Plugin for Settle {
    fn debug_name(&self) -> &'static str {
        "fields::row::Settle"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let frame = ui.ctx().cumulative_frame_nr();
        let met = ui.data_mut(|d| {
            std::mem::take(
                &mut d
                    .get_temp_mut_or_default::<Met>(egui::Id::unique("fields::row::met"))
                    .0,
            )
        });
        let unsettled = met.into_iter().any(|id| {
            ui.data(|d| d.get_temp::<Group>(id)).is_some_and(|g| {
                g.frame == frame && (g.stacked != g.last.0 || (g.label_w - g.last.1).abs() > 0.5)
            })
        });
        if unsettled {
            ui.ctx().request_repaint();
        }
    }
}

/// The layout of one section: measured once, before anything is drawn.
pub(super) struct Plan {
    pub(super) stacked: bool,
    /// Side by side: the rows that have their label above all the same, a switch too wide for the column of the controls.
    pub(super) above: Vec<bool>,
    /// The label column (side by side) or the whole width (stacked).
    pub(super) label_w: f32,
    /// Each row's control width.
    pub(super) ctrl: Vec<f32>,
    /// Whether each row takes the unit column: every numeric row (a count too, so the columns line up) and a row with a unit.
    pub(super) has_unit: Vec<bool>,
    pub(super) unit_w: f32,
    pub(super) reset_w: f32,
    pub(super) gap: f32,
    pub(super) small_gap: f32,
    pub(super) row_gap: f32,
    /// Rows with [`Section::beside`] that share the line of the row before.
    pub(super) inline: Vec<bool>,
    /// Each row's label width on one line.
    pub(super) label_one: Vec<f32>,
    /// The width the section's widest line takes: label column, gap, control, unit and reset slot side by side (and a row
    /// beside it), or the widest control line when stacked (for the inspector width proof).
    #[cfg(test)]
    pub(super) used: f32,
}

impl Plan {
    /// `stack`: put the labels above whatever fits; `label_min`: the label column side by side is at least this wide (as
    /// far as the room allows).
    pub(super) fn new(ui: &Ui, rows: &[Row], avail: f32, stack: bool, label_min: f32) -> Plan {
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
        // a picker or a text field (not a number) is never wider than the section: its text is cut short (a switch that does
        // not fit becomes a drop-down, `fields::value`)
        for (r, w) in rows.iter().zip(ctrl.iter_mut()) {
            let shrinks = match &r.control {
                Control::Value { kind, .. } => matches!(
                    kind,
                    FieldKind::Tool | FieldKind::Text { .. } | FieldKind::Choice(_)
                ),
                Control::Custom { .. } => r.narrows,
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
        let reset_w = if rows.iter().any(|r| r.reset.is_some()) {
            small_gap + ui.spacing().interact_size.y
        } else {
            0.0
        };
        let has_unit: Vec<bool> = rows
            .iter()
            .map(|r| numeric(r) || !unit_of(ui, r).is_empty())
            .collect();
        // the unit column is as wide as the widest unit, or, when a unit is a phrase ("s after pen down") that would take
        // a control's line past the section, as wide as the room beside the widest control: the phrase wraps there
        // (`control_cells`), never narrower than its longest word
        let units = || rows.iter().map(|r| unit_of(ui, r));
        let unit_one = units().map(|u| width(&u)).fold(0.0_f32, f32::max).ceil();
        let unit_word = units()
            .flat_map(|u| u.split_whitespace().map(&width).collect::<Vec<_>>())
            .fold(0.0_f32, f32::max)
            .ceil();
        let beside_units = rows
            .iter()
            .zip(&ctrl)
            .zip(&has_unit)
            .filter(|(_, u)| **u)
            .map(|((r, w), _)| {
                avail - w - small_gap - if r.reset.is_some() { reset_w } else { 0.0 }
            })
            .fold(f32::MAX, f32::min)
            .floor();
        let unit_w = unit_one.min(beside_units.max(unit_word));
        let unit_cell = if unit_w > 0.0 {
            small_gap + unit_w
        } else {
            0.0
        };
        // a row's line: its control, its unit (in the unit column, when it has one), its reset slot (when it can reset)
        let line: Vec<f32> = rows
            .iter()
            .zip(&ctrl)
            .zip(&has_unit)
            .map(|((r, w), u)| {
                w + if *u { unit_cell } else { 0.0 } + if r.reset.is_some() { reset_w } else { 0.0 }
            })
            .collect();
        let labelled = || (0..rows.len()).filter(|&i| !is_check(&rows[i]));
        let shortest_wrap = labelled().map(|i| word(&rows[i])).fold(0.0_f32, f32::max);
        // the rows whose control leaves no room for the labels: when they are all switches, those go under their own label and the
        // other rows stay side by side
        let too_wide = |i: usize| avail - gap - line[i] < shortest_wrap;
        let above: Vec<bool> = (0..rows.len())
            .map(|i| !stack && is_switch(&rows[i]) && too_wide(i))
            .collect();
        let beside = || labelled().filter(|&i| !above[i]);
        let need = beside().map(|i| line[i]).fold(0.0_f32, f32::max);
        let widest = beside().map(|i| label_one[i]).fold(0.0_f32, f32::max);
        let room = avail - gap - need;
        let stacked = labelled().next().is_some() && (stack || beside().any(too_wide));
        let label_w = if stacked {
            avail
        } else {
            widest.max(label_min).min(room.max(0.0))
        };
        // a row beside another shares its line when the label column, the first control and the second row fit: the line is
        // label, gap, control, two gaps, label, gap, control (`draw_line`)
        let inline: Vec<bool> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                !stacked
                    && r.beside
                    && i > 0
                    && !is_check(r)
                    && !is_check(&rows[i - 1])
                    && !above[i]
                    && !above[i - 1]
                    && !rows[i - 1].beside
                    && label_w + 4.0 * gap + 2.0 * need + label_one[i] <= avail
            })
            .collect();
        #[cfg(test)]
        let used = if stacked {
            need
        } else {
            let pair = inline
                .iter()
                .zip(&label_one)
                .filter(|(i, _)| **i)
                .map(|(_, l)| 2.0 * need + 3.0 * gap + l)
                .fold(need, f32::max);
            let under = labelled().filter(|&i| above[i]).map(|i| line[i]);
            under.fold(label_w + gap + pair, f32::max)
        };
        Plan {
            #[cfg(test)]
            used,
            stacked,
            above,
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

/// A choice drawn as a switch, not as a drop-down.
fn is_switch(r: &Row) -> bool {
    matches!(&r.control, Control::Value { kind: FieldKind::Choice(o), .. } if matches!(o.len(), 2 | 3))
}

/// The unit a row shows after its control.
pub(super) fn unit_of(ui: &Ui, r: &Row) -> String {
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
pub(super) fn control_width(ui: &Ui, r: &Row) -> f32 {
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
                let names: Vec<&str> = std::iter::once(tr("No tool"))
                    .chain(ctx.tools.iter().map(|t| t.name.as_str()))
                    .collect();
                tool_width(ui, &names)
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
pub(super) const TOOL_W: f32 = 200.0;

/// The width of a picker for one of the cutters called `names`.
pub fn tool_width(ui: &Ui, names: &[&str]) -> f32 {
    widgets::combo_fit(ui, names).min(TOOL_W * theme::text_scale(ui.ctx()))
}

/// The number a numeric field value holds.
pub(super) fn number_of(v: &FieldValue) -> Option<f64> {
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
pub(super) fn with_number(v: &FieldValue, x: f64) -> FieldValue {
    match v {
        FieldValue::Length(_) => FieldValue::Length(x),
        FieldValue::Angle(_) => FieldValue::Angle(x),
        FieldValue::Percent(_) => FieldValue::Percent(x),
        FieldValue::Seconds(_) => FieldValue::Seconds(x),
        FieldValue::Count(_) => FieldValue::Count(x.round() as i64),
        other => other.clone(),
    }
}
