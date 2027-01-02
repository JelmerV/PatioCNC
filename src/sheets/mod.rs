//! Several sheets in one project ([plan](../../docs/plans/sheets.md)). The sheets lie side by side in the one drawing, and a shape
//! is cut from the sheet it lies on. That is worked out here when it is needed and never stored, so it cannot disagree with the
//! drawing.
//!
//! - [`all`] lists the sheets. Sheet 1 is `ProjectData::stock` and `clamps` at (0, 0); the others are `ProjectData::sheets`. Everything
//!   that works per sheet reads them through this module.
//! - [`Places`] says which sheet a box is on, by one rule for shapes, groups and the relief.
//! - [`jobs`] makes one ordinary one-sheet project per sheet, which the ordinary generator cuts ([`generate_cached`]).
//! - [`plugs`] puts an inlay's plug on a sheet; [`label`] and [`file_suffix`] name the sheets.
//! - [`layout`] finds room for a new sheet and keeps the sheets apart when one grows or goes.
//!
//! With one sheet everything is on it, wherever it lies, and nothing here changes anything.
use crate::i18n::{n_, tr};
use crate::ids::ObjectId;
use crate::model::{Clamp, ProjectData, Sheet, Stock};
use crate::selection::Selection;
use crate::shapes::S;

mod boards;
pub(crate) mod divided;
pub(crate) mod effects;
mod jobs;
pub(crate) use jobs::cuts_with;
pub(crate) mod layout;
mod names;
pub(crate) use names::name_program;
pub(crate) mod plugs;
mod zero;
pub(crate) use boards::mixed_note;
pub use boards::{list as thickness_list, under, under_relief, Boards, Cuts, Under};
pub use effects::{second_sheet, taken_in, waiting, Effects};
pub use jobs::{
    bare, generate, generate_cached, generate_job, generate_sheet, jobs, prepare, relief_beside,
    relief_not_carved, Beside, Job, SheetOutput,
};
pub(crate) use jobs::{beside_text, check_cutting, say_beside, some_cut};
pub use layout::room_here;
pub(crate) use layout::{beside_all, meets_another, set_first_stock};
pub use names::{file_suffix, label, listed, numbered};
pub use plugs::{of_plug, plug_stock, PlugPlace};
pub(crate) use zero::{follow_z_zero, same_z_zero};

/// Most sheets a project may have, the first included.
pub const MAX_SHEETS: usize = 200;
/// Largest side of a sheet, and farthest it may lie from the drawing's origin, mm.
pub const MAX_MM: f64 = 1e6;

/// Why a project cannot have these sheets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetError {
    /// More than [`MAX_SHEETS`].
    TooMany,
    /// A width, height or thickness that is not a positive number, or a side over [`MAX_MM`].
    Size,
    /// A position that is not in whole mm, or farther than [`MAX_MM`].
    Place,
    /// Two sheets over each other.
    Overlap,
    /// There is no such sheet.
    Missing,
    /// The only sheet cannot be removed.
    Last,
    /// The plug does not fit on the sheet with what is cut there.
    NoRoom,
    /// A second sheet cannot lie under all that is beside the first ([`room_here`]).
    NoPlace,
    /// Another sheet than the one that was changed would be cut differently ([`effects::Cuts`]).
    Disturbs,
    /// A group is open, whose drawing does not show what lies on the sheets ([`keep_size`]).
    Opened,
}

impl SheetError {
    /// The reason, for the person.
    pub fn text(self) -> &'static str {
        tr(match self {
            Self::TooMany => n_("A project can have at most 200 sheets."),
            Self::Size => n_(
                "A sheet needs a width, a height and a thickness above 0, and no side over 1 km.",
            ),
            Self::Place => n_("A sheet lies outside the drawing or not on a whole millimetre."),
            Self::Overlap => n_("Two sheets lie over each other."),
            Self::Missing => n_("That sheet is no longer in the project."),
            Self::Last => n_("The only sheet of a project cannot be deleted."),
            Self::NoRoom => n_("There is no room for the plug on this sheet."),
            Self::NoPlace => n_("No sheet fits under the parts beside this one."),
            Self::Disturbs => n_("Another sheet would be cut differently, so nothing was changed. Move what lies beside the sheets out of the way, and ungroup, unlink or flatten what has parts on several sheets."),
            Self::Opened => n_("Finish editing the group first"),
        })
    }
}

impl std::fmt::Display for SheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.text())
    }
}

impl std::error::Error for SheetError {}

/// Whether no sheet can get another size now: `d` is the drawing of an opened group, and with several sheets it does not show what a
/// larger one would push away or take in.
pub fn keep_size(d: &ProjectData) -> bool {
    (d.opened.as_ref()).is_some_and(|o| !o.around.sheets.is_empty() || !d.sheets.is_empty())
}

/// One sheet as everything reads it, the first included.
#[derive(Clone, Copy, Debug)]
pub struct SheetView<'a> {
    /// `ObjectId::NONE` for sheet 1, which has no id of its own.
    pub id: ObjectId,
    /// The lower-left corner in the drawing, mm.
    pub x: f64,
    pub y: f64,
    pub stock: &'a Stock,
    /// From the sheet's corner.
    pub clamps: &'a [Clamp],
}

impl SheetView<'_> {
    /// `[x0, y0, x1, y1]` in the drawing, mm.
    pub fn rect(&self) -> [f64; 4] {
        [self.x, self.y, self.x + self.stock.w, self.y + self.stock.h]
    }

    /// Its work zero in the drawing, mm: what X and Y are counted from on this sheet.
    pub fn work_zero(&self) -> (f64, f64) {
        let (x, y) = self.stock.work_zero_xy();
        (self.x + x, self.y + y)
    }

    fn holds(&self, p: [f64; 2]) -> bool {
        let r = self.rect();
        (r[0]..=r[2]).contains(&p[0]) && (r[1]..=r[3]).contains(&p[1])
    }
}

/// Whether the project has more than one sheet.
pub fn several(d: &ProjectData) -> bool {
    !d.sheets.is_empty()
}

/// Every sheet, in order; the first is always there. A sheet's place in this list is its number less one.
pub fn all(d: &ProjectData) -> Vec<SheetView<'_>> {
    let first = SheetView {
        id: ObjectId::NONE,
        x: 0.0,
        y: 0.0,
        stock: &d.stock,
        clamps: &d.clamps,
    };
    std::iter::once(first)
        .chain(d.sheets.iter().map(|s| SheetView {
            id: s.id,
            x: s.x,
            y: s.y,
            stock: &s.stock,
            clamps: s.clamps.as_deref().unwrap_or(&d.clamps),
        }))
        .collect()
}

/// Whether the sheet at `place` in [`all`] has clamps of its own, not those that every sheet shares.
pub fn has_own_clamps(d: &ProjectData, place: Option<usize>) -> bool {
    let sheet = place
        .and_then(|k| k.checked_sub(1))
        .and_then(|k| d.sheets.get(k));
    sheet.is_some_and(|s| s.clamps.is_some())
}

/// The sheet with this id (`ObjectId::NONE`: the first); the first when it is gone.
pub fn or_first(d: &ProjectData, id: ObjectId) -> SheetView<'_> {
    let sheets = all(d);
    let k = index_of(d, id).filter(|k| *k < sheets.len()).unwrap_or(0);
    sheets[k]
}

/// The place in [`all`] of the sheet with this id (`ObjectId::NONE`: the first).
pub fn index_of(d: &ProjectData, id: ObjectId) -> Option<usize> {
    if id.is_none() {
        return Some(0);
    }
    d.sheets.iter().position(|s| s.id == id).map(|i| i + 1)
}

/// The lock for nesting is about one of several sheets: the last one has none, as nothing would show it.
pub(crate) fn unlock_alone(d: &mut ProjectData) {
    d.stock.nest_lock &= several(d);
}

/// The sheets that Nest leaves alone, by id (`ObjectId::NONE`: the first). One sheet alone is never locked.
pub fn nest_locked(d: &ProjectData) -> Vec<ObjectId> {
    let locked = |s: &&SheetView| several(d) && s.stock.nest_lock;
    all(d).iter().filter(locked).map(|s| s.id).collect()
}

/// `s` without its name and its lock, which change no motion and are never part of what is compared or hashed.
pub(crate) fn unnamed(s: &Stock) -> Stock {
    Stock {
        name: String::new(),
        nest_lock: false,
        ..s.clone()
    }
}

/// Whether a project can have `sheets` beside its first, `stock`. The loader refuses a file that fails and the document an edit, so
/// a saved project always opens again. One sheet is never refused: its size is checked where it is used, as it always was.
pub fn check(stock: &Stock, sheets: &[Sheet]) -> Result<(), SheetError> {
    if sheets.is_empty() {
        return Ok(());
    }
    if sheets.len() >= MAX_SHEETS {
        return Err(SheetError::TooMany);
    }
    if !sized(stock) || !sheets.iter().all(|s| sized(&s.stock)) {
        return Err(SheetError::Size);
    }
    // NaN fails the comparison with its own rounding
    let place = |v: f64| v == v.round() && v.abs() <= MAX_MM;
    if !sheets.iter().all(|s| place(s.x) && place(s.y)) {
        return Err(SheetError::Place);
    }
    let mut rects = vec![rect_um(0.0, 0.0, stock)];
    for s in sheets {
        let r = rect_um(s.x, s.y, &s.stock);
        if rects.iter().any(|o| shared(o, &r) > 0) {
            return Err(SheetError::Overlap);
        }
        rects.push(r);
    }
    Ok(())
}

/// Whether one of several sheets can have this size.
fn sized(s: &Stock) -> bool {
    let side = |v: f64| v.is_finite() && um(v) > 0 && v <= MAX_MM;
    side(s.w) && side(s.h) && s.t.is_finite() && s.t > 0.0
}

/// Whole µm, held to where adding and doubling cannot overflow (far beyond [`MAX_MM`]).
fn um(mm: f64) -> i64 {
    ((mm * S).round() as i64).clamp(-(1 << 60), 1 << 60)
}

fn rect_um(x: f64, y: f64, s: &Stock) -> [i64; 4] {
    [um(x), um(y), um(x) + um(s.w), um(y) + um(s.h)]
}

/// The area two boxes share.
fn shared(a: &[i64; 4], b: &[i64; 4]) -> i128 {
    let side = |lo: usize, hi: usize| i128::from((a[hi].min(b[hi]) - a[lo].max(b[lo])).max(0));
    side(0, 2) * side(1, 3)
}

/// Where the sheets are, for asking which one things lie on. Whole numbers throughout, so moving a sheet with everything on it by
/// whole millimetres never changes an answer.
pub struct Places(Vec<[i64; 4]>);

impl Places {
    pub fn new(d: &ProjectData) -> Self {
        // in half µm, so that a line or point can count as 1 µm wide about its own place
        let half = |s: &SheetView| rect_um(s.x, s.y, s.stock).map(|v| 2 * v);
        Self(all(d).iter().map(half).collect())
    }

    /// Only a sheet of `stock` with its corner at `at`, there or not, to ask what [`Places::touched`] it.
    pub(crate) fn one(at: [f64; 2], stock: &Stock) -> Self {
        Self(vec![rect_um(at[0], at[1], stock).map(|v| 2 * v)])
    }

    /// The sheet a thing with this bounding box (mm) is on, as a place in [`all`]: with one sheet always that one, with several the one
    /// that covers most of the box, the first of equals. `None`: it touches no sheet and is not cut.
    pub fn of(&self, bbox: [f64; 4]) -> Option<usize> {
        if self.0.len() == 1 {
            return Some(0);
        }
        let b = Self::solid(bbox);
        let mut best = (0, None);
        for (i, r) in self.0.iter().enumerate() {
            let area = shared(r, &b);
            if area > best.0 {
                best = (area, Some(i));
            }
        }
        best.1
    }

    /// How many sheets a thing with this bounding box (mm) lies on.
    pub fn touched(&self, bbox: [f64; 4]) -> usize {
        let b = Self::solid(bbox);
        self.0.iter().filter(|r| shared(r, &b) > 0).count()
    }

    fn solid(bbox: [f64; 4]) -> [i64; 4] {
        let mut b = bbox.map(|v| 2 * um(v));
        for (lo, hi) in [(0, 2), (1, 3)] {
            if b[lo] == b[hi] {
                b[lo] -= 1;
                b[hi] += 1;
            }
        }
        b
    }
}

/// The sheet the drawn shape or placed group `id` is on as a whole, as a place in [`all`]. The shapes of a group, and the copies of a
/// live array, are each cut from the sheet they lie on themselves ([`jobs`]).
pub fn of_shape(d: &ProjectData, id: ObjectId) -> Option<usize> {
    let bbox = match d.loops.iter().find(|l| l.id == id) {
        Some(l) => crate::shapes::bbox(l),
        None => crate::parts::part_bbox(d, crate::parts::instance(d, id)?),
    };
    Places::new(d).of(bbox?)
}

/// The sheet that holds the box `bbox` (mm); the first when none does.
pub fn at(d: &ProjectData, bbox: [f64; 4]) -> SheetView<'_> {
    let sheets = all(d);
    let k = Places::new(d).of(bbox).filter(|k| *k < sheets.len());
    sheets[k.unwrap_or(0)]
}

/// The sheet the point `p` of the drawing (mm) lies on, with several sheets. `None`: beside them.
pub fn under_point(d: &ProjectData, p: [f64; 2]) -> Option<ObjectId> {
    let sheets = all(d);
    let on = sheets.iter().find(|s| sheets.len() > 1 && s.holds(p));
    on.map(|s| s.id)
}

/// The sheet the relief lies on; `None` without one, or when it lies on none.
pub fn under_the_relief(d: &ProjectData) -> Option<ObjectId> {
    let k = Places::new(d).of(layout::relief_box(d)?)?;
    all(d).get(k).map(|s| s.id)
}

/// The sheets that shapes of the selection lie on, those in groups included, the one with the most first. Empty with one sheet, and
/// when nothing selected lies on one.
pub fn holding(d: &ProjectData, sel: &Selection) -> Vec<ObjectId> {
    if !several(d) || sel.is_empty() {
        return vec![];
    }
    let (sheets, places) = (all(d), Places::new(d));
    let mut on: Vec<(usize, ObjectId)> = sheets.iter().map(|s| (0, s.id)).collect();
    let mut count = |l: &crate::model::LoopData| {
        let k = crate::shapes::bbox(l).and_then(|b| places.of(b));
        if let Some(on) = k.and_then(|k| on.get_mut(k)) {
            on.0 += 1;
        }
    };
    let mut left = sel.len();
    for l in d.loops.iter().filter(|l| sel.contains(&l.id)) {
        left -= 1;
        count(l);
    }
    left -= (d.instances.iter()).filter(|i| sel.contains(&i.id)).count();
    // in Operations a shape of a group is selected itself, wherever its group is placed
    let inside = left > 0;
    let picked = |i: &&crate::model::PartInstance| inside || sel.contains(&i.id);
    if d.instances.iter().any(|i| picked(&i)) {
        let defs = crate::nesting::Defs::new(d);
        for i in d.instances.iter().filter(picked) {
            let whole = sel.contains(&i.id);
            for level in defs.levels(i) {
                let own = level.part.loops.iter();
                for l in own.filter(|l| whole || sel.contains(&l.id)) {
                    count(&crate::parts::shape_world(&level.place, l));
                }
            }
        }
    }
    on.retain(|n| n.0 > 0);
    on.sort_by_key(|n| std::cmp::Reverse(n.0));
    on.into_iter().map(|n| n.1).collect()
}

/// The sheet to work on with this selected: `active` while something of it lies there, else the one with the most of it. `None` when
/// nothing of it lies on one of several sheets.
pub fn of_selection(d: &ProjectData, sel: &Selection, active: ObjectId) -> Option<ObjectId> {
    let on = holding(d, sel);
    (on.iter().find(|id| **id == active))
        .or(on.first())
        .copied()
}

/// The thickness of the sheet that holds the box `bbox` (mm); the first sheet's when none does.
pub fn thickness_at(d: &ProjectData, bbox: [f64; 4]) -> f64 {
    at(d, bbox).stock.t
}

#[cfg(test)]
mod tests;
