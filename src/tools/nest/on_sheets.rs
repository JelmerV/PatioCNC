//! Which sheets the Nest tool fills: the active one, all of them, or all and as many more as the parts need. Over several sheets the
//! plan is that of [`super::over`]; it has one answer, made on the worker thread like the search for a tighter layout.
use super::over::{self, Nested, Over};
use super::{Params, STAYS};
use crate::i18n::{n_, tr, tr_n, tr_nf};
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::selection::Selection;
use crate::settings::{Choice, DefaultValue, FieldKind, FieldSpec, When};
use crate::shapes;
use crate::sheets::{self, Places};
use crate::tools::{Improve, PlanEdit, Planned, StopFlag, ToolContext, ToolNote};

/// Field keys of the form. Both apply only where [`offered`] says so, and the window draws them itself.
pub const SHEETS: &str = "sheets";
pub const KEEP_GROUPS: &str = "keep_groups";
/// [`SHEETS`] choices.
pub const THIS: &str = "this";
pub const ALL: &str = "all";
pub const MORE: &str = "more";

/// Every sheet that could be filled is locked.
pub const LOCKED: &str = "nest.locked";

/// Which sheets to fill.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fill {
    /// The active sheet.
    This,
    /// Every sheet; with one sheet the same as [`Fill::This`].
    #[default]
    All,
    /// Every sheet, and new ones when these are full.
    More,
}

impl Fill {
    pub(super) fn of(key: &str) -> Fill {
        match key {
            THIS => Fill::This,
            MORE => Fill::More,
            _ => Fill::All,
        }
    }
}

pub(super) const SHEETS_FIELD: FieldSpec = FieldSpec {
    key: SHEETS,
    label: n_("Fill"),
    tip: None,
    kind: FieldKind::Choice(&[
        Choice {
            key: THIS,
            label: n_("This sheet"),
            tip: Some(n_("Every selected part goes on the active sheet, also when that is of another thickness or material")),
        },
        Choice {
            key: ALL,
            label: n_("All sheets"),
            tip: Some(n_("A part goes only on a sheet as thick as the one it lies on and of the same material")),
        },
        Choice {
            key: MORE,
            label: n_("All sheets, and add more when needed"),
            tip: Some(n_("A part goes only on a sheet as thick as the one it lies on and of the same material. A new sheet is like the one it is added for.")),
        },
    ]),
    default: DefaultValue::Choice(ALL),
    when: When::Own,
};

pub(super) const KEEP_FIELD: FieldSpec = FieldSpec {
    key: KEEP_GROUPS,
    label: n_("Keep groups together"),
    tip: Some(n_(
        "A group is nested as one part. Off: each part in it finds its own place, also on another sheet, and the group stays a group.",
    )),
    kind: FieldKind::Bool,
    default: DefaultValue::Bool(false),
    when: When::Own,
};

/// Whether a project gives a choice of sheets when `fill` is chosen now: with one sheet and no wish for more there is nothing to choose.
pub fn offered(d: &ProjectData, fill: &str) -> bool {
    sheets::several(d) || fill == MORE
}

/// Whether some of the parts found no place in a plan with these notes, so that more sheets could help.
pub fn left_some(notes: &[ToolNote]) -> bool {
    let left = [super::LEFT_OUT, super::PUT_ASIDE, super::NONE_FITS];
    notes.iter().any(|n| left.contains(&n.id)) && notes.iter().all(|n| n.id != super::TOO_LARGE)
}

/// What to nest over, when it is not just the active sheet.
pub(super) fn over(ctx: &ToolContext, p: &Params) -> Option<Over> {
    let d = ctx.data;
    let add = p.fill == Fill::More;
    if p.fill == Fill::This || ctx.in_group || !(add || sheets::several(d)) {
        return None;
    }
    Some(Over {
        sheets: sheets::all(d).iter().map(|s| s.id).collect(),
        add,
        active: ctx.sheet,
        locked: sheets::nest_locked(d),
        keep_groups: p.keep_groups,
    })
}

/// Why nothing can be put on the chosen sheets: they are locked.
pub(super) fn locked(ctx: &ToolContext, p: &Params) -> Option<Planned> {
    let locked = sheets::nest_locked(ctx.data);
    let why = match over(ctx, p) {
        None if ctx.in_group && locked.contains(&ctx.board().id) => {
            tr("This sheet is locked for nesting. Finish editing the group, then unlock it in its menu.")
        }
        None if locked.contains(&ctx.board().id) => {
            tr("This sheet is locked for nesting: unlock it in its menu, or fill all sheets.")
        }
        Some(o) if !o.add && locked.len() == o.sheets.len() => {
            tr("Every sheet is locked for nesting: unlock one in its menu, or add sheets.")
        }
        _ => return None,
    };
    Some(Planned::nothing(ToolNote::warning(LOCKED, why)))
}

/// Takes what lies on the sheets `locked` out of `units`, and with a locked sheet what a live array repeats: its copies go where its
/// shape goes, so to a locked sheet or away from it. What was taken out.
pub(super) fn leave_locked(
    d: &ProjectData,
    units: &mut Vec<Vec<ObjectId>>,
    locked: &[ObjectId],
) -> Selection {
    if locked.is_empty() {
        return Selection::new();
    }
    let places = Places::new(d);
    let all = sheets::all(d);
    let on_locked = |l: &crate::model::LoopData| {
        let on = shapes::bbox(l).and_then(|b| places.of(b));
        on.and_then(|k| all.get(k))
            .is_some_and(|s| locked.contains(&s.id))
    };
    let mut out = Selection::new();
    units.retain(|u| {
        let drawn = super::unit_shapes(d, u);
        let stays = drawn.iter().any(on_locked)
            || super::copies_follow(d, std::slice::from_ref(u), std::slice::from_ref(&drawn));
        if stays {
            out.extend(u);
        }
        !stays
    });
    out
}

pub(super) fn stays_note() -> ToolNote {
    ToolNote::info(STAYS, stays_text())
}

pub(super) fn stays_text() -> &'static str {
    tr("What lies on a locked sheet stays where it is, and so does an inlay’s plug that was put on a sheet, with what is cut around it or in it and every part that shares a pocket or a groove with it. When a sheet is locked, live arrays stay too.")
}

/// The shapes and groups that lie on sheet `id`, also what is hidden or locked: it belongs to a part as the rest does, and the tool says
/// what keeps it from moving.
pub fn content(d: &ProjectData, id: ObjectId) -> Selection {
    let places = Places::new(d);
    let on = sheets::index_of(d, id);
    let here = |b: Option<[f64; 4]>| on.is_some() && b.and_then(|b| places.of(b)) == on;
    let shapes = d.loops.iter().filter(|l| here(shapes::bbox(l)));
    let groups = (d.instances.iter()).filter(|i| here(crate::parts::part_bbox(d, i)));
    (shapes.map(|l| l.id)).chain(groups.map(|i| i.id)).collect()
}

/// The plan over several sheets as the open tool makes it: one round, on a copy of the project.
pub(super) struct OverSheets {
    data: ProjectData,
    selection: Selection,
    params: Params,
    over: Over,
    stop: StopFlag,
    made: Option<Nested>,
}

impl OverSheets {
    pub(super) fn new(ctx: &ToolContext, p: &Params, over: Over, stop: &StopFlag) -> OverSheets {
        OverSheets {
            data: ctx.data.clone(),
            selection: ctx.selection.clone(),
            params: p.clone(),
            over,
            stop: stop.clone(),
            made: None,
        }
    }
}

impl Improve for OverSheets {
    fn round(&mut self) -> bool {
        let (d, sel, p) = (&self.data, &self.selection, &self.params);
        self.made = self
            .made
            .take()
            .or_else(|| over::plan(d, sel, p, &self.over, &self.stop));
        true
    }

    fn planned(&self) -> Planned {
        let Some(made) = &self.made else {
            return Planned::keep(vec![], vec![]);
        };
        let edits = match made.is_empty() {
            true => vec![],
            false => vec![PlanEdit::Nest(Box::new(made.clone()))],
        };
        Planned {
            label: Some(super::LABEL),
            ..Planned::keep(edits, made.notes.clone())
        }
    }

    fn done(&self) -> bool {
        self.made.is_some()
    }

    fn only_one(&self) -> bool {
        self.done()
    }

    fn status(&self) -> Option<String> {
        let made = self.made.as_ref().filter(|m| m.sheets > 0)?;
        let used = format!("{:.0}", made.used * 100.0);
        let on = tr_nf(
            made.sheets as u64,
            "{n} sheet, {p} % used.",
            "{n} sheets, {p} % used.",
            &[("p", &used)],
        );
        Some(match made.added() as u64 {
            0 => on,
            n => {
                let new = tr_n(n, "{n} sheet is new.", "{n} sheets are new.");
                format!("{on} {new}")
            }
        })
    }
}
