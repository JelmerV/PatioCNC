//! What an edit does to native curve shapes (native curves CV2a, increment 3), checked for every batch the document applies:
//! one that would take the project past the points a file can be opened with is refused, and the curved shapes an edit
//! turned into polylines are named afterwards, so Undo can be chosen knowingly (CVD4 as amended on 19 December 2026). So are the drawn
//! shapes that lost the values they were drawn with.
use std::collections::HashMap;

use super::edit::{Change, EditError, ListEdit};
use crate::i18n;
use crate::ids::ObjectId;
use crate::model::native::{self, MAX_LOAD_POINTS};
use crate::model::{LoopData, PartDef, ProjectData};
use crate::shapes;

/// Drops the contour of every shape `changes` write whose points no longer come from it (an edit that changed the points
/// without knowing the curve): it is a polyline, and would otherwise be counted by [`check_points`] at its curve's cost.
/// The document applies only batches passed through here, a load derives every contour's points afresh and undo returns to
/// states it applied, so no project the document holds keeps a stale contour.
pub(crate) fn drop_stale(changes: &mut [Change]) {
    let fix = |l: &mut LoopData| {
        if l.cv.is_some() && !l.is_native() {
            l.drop_native();
        }
    };
    for c in changes {
        match c {
            Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                fix(value)
            }
            Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                value.loops.iter_mut().for_each(fix)
            }
            _ => {}
        }
    }
}

/// What a shape's contour costs, read from the contour it holds without hashing its points again: that would run over
/// every derived coordinate on every frame of a drag. Exact, since the document holds no stale contour ([`drop_stale`]).
fn shape_cost(l: &LoopData) -> usize {
    l.cv.as_ref().map_or(0, native::Native::cost)
}

fn total(d: &ProjectData) -> usize {
    d.loops
        .iter()
        .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
        .map(shape_cost)
        .sum()
}

fn part_cost(p: &PartDef) -> usize {
    p.loops.iter().map(shape_cost).sum()
}

/// Refuses `changes` when they bring native shapes and leave the project's derived points above [`MAX_LOAD_POINTS`]: such
/// a project could be saved but not opened again. A batch that adds no native shape, or lowers the total, always passes.
pub(crate) fn check_points(d: &ProjectData, changes: &[Change]) -> Result<(), EditError> {
    let adds = changes.iter().any(|c| match c {
        Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
            value.cv.is_some()
        }
        Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
            value.loops.iter().any(|l| l.cv.is_some())
        }
        _ => false,
    });
    if !adds {
        return Ok(());
    }
    let before = total(d);
    // each shape's and Part's cost as the batch leaves it, by id; the first write of an id replaces what it had
    let mut shapes: HashMap<ObjectId, (usize, usize)> = HashMap::new();
    let mut parts: HashMap<ObjectId, (usize, usize)> = HashMap::new();
    // looked up by id once, not searched for each change
    let loops: HashMap<ObjectId, &LoopData> = d.loops.iter().map(|l| (l.id, l)).collect();
    let old_shape = |id: ObjectId| loops.get(&id).map_or(0, |l| shape_cost(l));
    let old_part = |id: ObjectId| d.parts.iter().find(|p| p.id == id).map_or(0, part_cost);
    for c in changes {
        match c {
            Change::Shape(ListEdit::Insert { value, .. }) => {
                shapes.entry(value.id).or_insert((0, 0)).1 = shape_cost(value);
            }
            Change::Shape(ListEdit::Replace { id, value }) => {
                shapes.entry(*id).or_insert((old_shape(*id), 0)).1 = shape_cost(value);
            }
            Change::Shape(ListEdit::Remove { id }) => {
                shapes.entry(*id).or_insert((old_shape(*id), 0)).1 = 0;
            }
            Change::Part(ListEdit::Insert { value, .. }) => {
                parts.entry(value.id).or_insert((0, 0)).1 = part_cost(value);
            }
            Change::Part(ListEdit::Replace { id, value }) => {
                parts.entry(*id).or_insert((old_part(*id), 0)).1 = part_cost(value);
            }
            Change::Part(ListEdit::Remove { id }) => {
                parts.entry(*id).or_insert((old_part(*id), 0)).1 = 0;
            }
            _ => {}
        }
    }
    let (gone, added) = shapes
        .values()
        .chain(parts.values())
        .fold((0usize, 0usize), |(g, a), (old, new)| (g + old, a + new));
    let after = before.saturating_sub(gone).saturating_add(added);
    if after > MAX_LOAD_POINTS && after > before {
        return Err(EditError::TooManyCurvePoints);
    }
    Ok(())
}

/// What a shape lost in an edit that did not ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    /// Its curves: it became a polyline.
    Curves,
    /// Only the values it was drawn with (its corner radius, its corners): it became a plain path.
    Values,
}

/// A shape that lost something in an edit.
#[derive(Clone, Debug)]
pub(crate) struct Lost {
    id: ObjectId,
    name: String,
    /// Whether the edit removed the shape rather than replacing it.
    removed: bool,
    what: What,
}

impl Lost {
    fn of(l: &LoopData, removed: bool, what: What) -> Self {
        let (id, name) = (l.id, l.name.clone());
        Self {
            id,
            name,
            removed,
            what,
        }
    }

    /// The same for a shape that is replaced and not removed.
    pub(crate) fn replaced(self) -> Self {
        Self {
            removed: false,
            ..self
        }
    }
}

/// Whether `l` has a curve to lose. A curve shape of straight lines alone (a drawn rectangle, polygon, star or line) is the same
/// outline as a polyline.
fn is_curved(l: &LoopData) -> bool {
    l.cv.as_ref().is_some_and(|n| !n.contour().only_lines())
}

/// Whether `l` was drawn as something with a value of its own: all but a rectangle with sharp corners.
fn has_values(l: &LoopData) -> bool {
    let drawn = l.cv.as_ref().is_some_and(|n| n.primitive().is_some());
    drawn && shapes::corner_radius(l).is_none_or(|r| r > 0.0)
}

/// What `old` lost when it became `new`. (Read from the contours they hold: see [`shape_cost`].)
fn loss(old: &LoopData, new: &LoopData) -> Option<What> {
    let was = old.cv.as_ref()?;
    let Some(is) = &new.cv else {
        return if is_curved(old) {
            Some(What::Curves)
        } else {
            has_values(old).then_some(What::Values)
        };
    };
    // a rectangle with sharp corners that was stretched askew: its width and height are gone. (A tool that takes such a rectangle
    // makes something else of it, with other nodes.)
    let askew = || was.contour().node_count() == is.contour().node_count();
    let dropped = was.primitive().is_some() && is.primitive().is_none();
    (dropped && (has_values(old) || askew())).then_some(What::Values)
}

/// What the shapes that `changes` replace lose, those of groups included; for a shape in a group only its values, since the tools
/// name the curves ([`consumed`]). Unnamed shapes are counted, not named.
pub(crate) fn lost_curves(d: &ProjectData, changes: &[Change]) -> Vec<Lost> {
    let replaces = |c: &Change| {
        matches!(
            c,
            Change::Shape(ListEdit::Replace { .. }) | Change::Part(ListEdit::Replace { .. })
        )
    };
    if !changes.iter().any(replaces) {
        return vec![];
    }
    let curves = |loops: &'_ [LoopData]| -> HashMap<ObjectId, usize> {
        let of = loops.iter().enumerate().filter(|(_, l)| l.cv.is_some());
        of.map(|(i, l)| (l.id, i)).collect()
    };
    let loose = curves(&d.loops);
    let mut out = vec![];
    for c in changes {
        match c {
            Change::Shape(ListEdit::Replace { id, value }) => {
                let old = loose.get(id).map(|i| &d.loops[*i]);
                out.extend(old.and_then(|l| Some(Lost::of(l, false, loss(l, value)?))));
            }
            Change::Part(ListEdit::Replace { id, value }) => {
                let Some(part) = d.parts.iter().find(|p| p.id == *id) else {
                    continue;
                };
                let old = curves(&part.loops);
                for new in &value.loops {
                    let was = old.get(&new.id).map(|i| &part.loops[*i]);
                    let lost = was.filter(|l| loss(l, new) == Some(What::Values));
                    out.extend(lost.map(|l| Lost::of(l, false, What::Values)));
                }
            }
            _ => {}
        }
    }
    out
}

/// The shapes on the drawing and in groups.
fn all_shapes(d: &ProjectData) -> impl Iterator<Item = &LoopData> {
    d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops))
}

/// What the shapes `ids` of `d` lose when they are removed: for a shape tool whose plan removes them to add polyline results
/// made from them (Combine, an Offset that splits a shape; native curves CV4a), named after the step like a shape replaced
/// by a polyline.
pub(crate) fn consumed(d: &ProjectData, ids: &[ObjectId]) -> Vec<Lost> {
    let what = |l: &LoopData| match is_curved(l) {
        true => Some(What::Curves),
        false => has_values(l).then_some(What::Values),
    };
    all_shapes(d)
        .filter(|l| ids.contains(&l.id))
        .filter_map(|l| Some(Lost::of(l, true, what(l)?)))
        .collect()
}

/// The shapes of `lost` that are still without it in `d`, each once: a replaced one that is a polyline now, or a plain path, a
/// removed one that is still gone. A drag frame that lost a curve and a later frame that brought it back, a cancelled gesture and an
/// undone step leave nothing to say.
fn still_lost(d: &ProjectData, lost: Vec<Lost>) -> Vec<Lost> {
    let mut each: HashMap<ObjectId, usize> = HashMap::new();
    let mut out: Vec<Lost> = vec![];
    for l in lost {
        match each.get(&l.id) {
            // the curves say more than the values
            Some(&i) if l.what == What::Curves => out[i].what = What::Curves,
            Some(_) => {}
            None => {
                each.insert(l.id, out.len());
                out.push(l);
            }
        }
    }
    if out.is_empty() {
        return out;
    }
    let now: HashMap<ObjectId, &LoopData> = (all_shapes(d))
        .filter(|l| each.contains_key(&l.id))
        .map(|l| (l.id, l))
        .collect();
    out.retain(|l| match now.get(&l.id).map(|now| now.cv.as_ref()) {
        Some(cv) if l.what == What::Curves => cv.is_none(),
        Some(cv) => cv.is_none_or(|n| n.primitive().is_none()),
        None => l.removed,
    });
    out
}

/// What to tell the person about the shapes of `lost` that are still without their curves or their values; `None` when nothing is lost.
pub(crate) fn lost_note(d: &ProjectData, lost: Vec<Lost>) -> Option<String> {
    let lost = still_lost(d, lost);
    let names = |what: What| -> Vec<String> {
        let of = lost.iter().filter(|l| l.what == what);
        of.map(|l| l.name.clone()).collect()
    };
    let notes = [
        curves_note(&names(What::Curves)),
        values_note(&names(What::Values)),
    ];
    let notes: Vec<String> = notes.into_iter().flatten().collect();
    (!notes.is_empty()).then(|| notes.join("\n"))
}

fn values_note(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [name] if !name.is_empty() => Some(i18n::tr_f(
            "\"{name}\" became a plain path: the values it was drawn with can no longer be typed. Undo brings them back.",
            &[("name", name)],
        )),
        _ => Some(i18n::tr_n(
            names.len() as u64,
            "{n} drawn shape became a plain path: the values it was drawn with can no longer be typed. Undo brings them back.",
            "{n} drawn shapes became plain paths: the values they were drawn with can no longer be typed. Undo brings them back.",
        )),
    }
}

impl super::Document {
    /// What the shapes `ids` lose when the next step removes them: for a shape tool whose results, made from them, are polylines
    /// (`commands::tools::commit_at`). Call [`super::Document::note_consumed_curves`] with the answer once the step is applied.
    pub(crate) fn consumed_curves(&self, ids: &[ObjectId]) -> Vec<Lost> {
        consumed(&self.file.data, ids)
    }

    /// Adds `lost` (from [`super::Document::consumed_curves`]) to what the next follow note names.
    pub(crate) fn note_consumed_curves(&mut self, lost: Vec<Lost>) {
        self.lost.extend(lost);
    }

    /// `edit`, an edit that changes a curve or the values of a drawn shape because the person asked for that (Edit points, the
    /// conversions): what the shapes lose in it is not said.
    pub(crate) fn on_purpose<R>(&mut self, edit: impl FnOnce(&mut Self) -> R) -> R {
        self.on_purpose_for(|_| true, edit)
    }

    /// [`super::Document::on_purpose`] for the shapes that `asked` says; what others lose is said.
    pub(crate) fn on_purpose_for<R>(
        &mut self,
        asked: impl Fn(ObjectId) -> bool,
        edit: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let before = self.lost.len();
        let r = edit(self);
        let new = self.lost.split_off(before);
        (self.lost).extend(new.into_iter().filter(|l| !asked(l.id)));
        r
    }
}

/// About curved shapes that became polylines: their names, empty for unnamed ones.
fn curves_note(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let named: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !n.is_empty())
        .collect();
    let n = names.len().to_string();
    Some(match (names.len(), named.as_slice()) {
        (1, [name]) => i18n::tr_f(
            "The curved shape \"{name}\" became a polyline. Undo brings its curves back.",
            &[("name", name)],
        ),
        (1, _) => i18n::tr("A curved shape became a polyline. Undo brings its curves back.").into(),
        (_, []) => i18n::tr_f(
            "{n} curved shapes became polylines. Undo brings their curves back.",
            &[("n", &n)],
        ),
        _ => i18n::tr_f(
            "{n} curved shapes became polylines ({names}). Undo brings their curves back.",
            &[("n", &n), ("names", &named.join(", "))],
        ),
    })
}
