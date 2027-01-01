//! The shape tool registry (Ext 3, editing plan phase 3): tools that change the selected shapes, described once and planned
//! without touching the document.
//!
//! A tool is a [`ShapeTool`]: a [`ToolDescriptor`] (stable id, translated names, order, step, shortcut and its settings form),
//! [`ShapeTool::available`] with a typed reason when it cannot run, and [`ShapeTool::plan`], a pure function of a read-only
//! [`ToolContext`] and validated [`Values`] that returns a [`ToolPlan`]. A plan holds the exact shapes the tool would write, with
//! local handles (id 0) for new shapes: planning consumes no document ids. [`ToolPlan::preview`] shows the result on a copy;
//! `commands::tools::commit` writes the same plan as one undo step, and refuses it when the document or the selection moved on
//! since it was planned ([`PlanKey`]), so a stale preview is never applied.
//!
//! [`REGISTRY`] is an explicit ordered list (no runtime discovery); [`check_registry`] rejects duplicate ids, clashing
//! shortcuts and malformed forms. The GUI's action list reads its labels, palette words and keys from the descriptors, and one
//! host (`gui/src/toolhost.rs`) draws every registered tool in the inspector, so a new tool adds a module here and a registry entry, not
//! fields to `App` or branches to the frame. Tools write the typed vocabulary of [`crate::settings`]; [`TypedTool`] turns a
//! tool with typed parameters into the object-safe contract.
pub use improve::{Improve, PlanSearch, StopFlag};
use std::collections::{BTreeSet, HashMap};
use std::marker::PhantomData;
use std::sync::Arc;

use crate::document::{places::Instead, Document};
use crate::i18n::{n_, tr, tr_f, tr_n};
use crate::ids::{self, ObjectId};
use crate::model::{LoopData, ProjectData};
use crate::parts::lift::{self, Lifted};
use crate::selection::Selection;
use crate::settings::{
    check_form, same_form, FieldContext, FieldError, FieldSpec, FormError, Values,
};
use crate::shapes::keep::{Became, Succession};
use crate::sheets::{self, SheetView};
use crate::workflow::StepOf;

pub mod align;
pub mod boxes;
pub mod clean;
pub mod combine;
pub mod corners;
pub mod fingers;
pub mod fit_joints;
pub mod improve;
mod joined;
pub mod nest;
pub mod offset;
pub mod to_curve;

/// A tool's stable id: never translated, never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ToolId(pub &'static str);

/// A key combination for a tool's action: `key` is an ASCII upper-case letter or digit; `command` is Ctrl (Cmd on a Mac).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub command: bool,
    pub shift: bool,
    pub key: char,
}

/// Everything the app shows about a tool before it runs.
#[derive(Clone, Copy, Debug)]
pub struct ToolDescriptor {
    pub id: ToolId,
    /// Menu and palette label (a translation key, with "…" when it asks for values).
    pub name: &'static str,
    /// Title and undo step label (a translation key).
    pub title: &'static str,
    /// What its help mark says (a translation key).
    pub help: &'static str,
    /// What the Apply button says on hover while nothing is selected (a translation key).
    pub needs: &'static str,
    /// Extra words the command palette finds it by.
    pub palette: &'static str,
    /// Position in the registry: strictly increasing along [`REGISTRY`].
    pub order: u16,
    /// The workflow step it belongs to.
    pub step: StepOf,
    pub shortcut: Option<Chord>,
    /// The settings form, in screen order.
    pub fields: &'static [FieldSpec],
    /// Whether the tool stays open after a change ([`Finish::Repeat`]) or ends ([`Finish::Once`]).
    pub finish: Finish,
    /// What the tool works on.
    pub scope: Scope,
    /// True when it works on the picked points while a shape's points are edited ([`ToolContext::points`]).
    pub points: bool,
    /// What its button in the drawing palette says on hover (a translation key); `None` for a tool without one.
    pub button: Option<&'static str>,
}

/// What a tool does once Apply has changed something. The buttons are the same for all: Apply and Close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// It stays open, to go again.
    Repeat,
    /// It ends (it stays open with the note when nothing changed).
    Once,
}

/// What a tool works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The selected shapes.
    Selection,
    /// The selected shapes, or every shape when nothing is selected.
    SelectionOrAll,
    /// Nothing: the tool adds new shapes (Box), whatever is selected.
    Adds,
}

/// The points picked in the shape whose points are being edited: a tool may work on those instead of on whole shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Points<'a> {
    pub shape: ObjectId,
    /// Its nodes, in the order Edit points shows them (`LoopData::numbers_of_nodes`).
    pub picked: &'a BTreeSet<usize>,
}

/// What a tool may read: the project, the selection, the document's edit version, the points picked while a shape's points
/// are edited and the active sheet, never a way to write.
#[derive(Clone, Copy)]
pub struct ToolContext<'a> {
    pub data: &'a ProjectData,
    pub selection: &'a Selection,
    pub revision: u64,
    pub points: Option<Points<'a>>,
    /// The active sheet, by id (`ObjectId::NONE`: the first): where a tool puts new shapes, and the stock it reads for what lies on no
    /// sheet. View state of the app, so it is no part of the document.
    pub sheet: ObjectId,
    /// `data` is a group that is opened: its parts stay on the active sheet, and no sheet is added, as closing the group keeps only those that
    /// a plug lies on.
    pub in_group: bool,
    /// The document's last lift of the shapes of groups, if there is a document.
    pub lifts: Option<&'a lift::Memo>,
    /// The groups the shapes of `data` were taken out of, inside [`ToolContext::within`].
    pub groups: Option<&'a Lifted>,
}

impl<'a> ToolContext<'a> {
    pub fn of(doc: &'a Document) -> ToolContext<'a> {
        ToolContext {
            data: doc.data(),
            selection: doc.selection(),
            revision: doc.edit_ver(),
            points: None,
            sheet: ObjectId::NONE,
            in_group: false,
            lifts: Some(doc.lifts()),
            groups: None,
        }
    }

    /// The same context with `sheet` the active one.
    pub fn with_sheet(self, sheet: ObjectId) -> ToolContext<'a> {
        ToolContext { sheet, ..self }
    }

    /// The same context for an opened group.
    pub fn within_group(self, in_group: bool) -> ToolContext<'a> {
        ToolContext { in_group, ..self }
    }

    /// The active sheet; the first when it is gone.
    pub fn board(&self) -> SheetView<'a> {
        sheets::or_first(self.data, self.sheet)
    }

    /// How thick the sheets under the drawn `shapes` are, mm: the active sheet's thickness for what lies on none. Every thickness, when
    /// they differ.
    pub fn thickness(&self, shapes: &[ObjectId]) -> Result<f64, Vec<f64>> {
        match sheets::under(self.data, shapes) {
            sheets::Under::Nothing => Ok(self.board().stock.t),
            sheets::Under::One(t) => Ok(t),
            sheets::Under::Mixed(ts) => Err(ts),
        }
    }

    /// The shapes of the selected groups as loose ones; none when the selection holds no group or a shape's points are edited.
    pub fn lifted(&self) -> Option<Result<Arc<Lifted>, &'static str>> {
        if self.points.is_some() || !lift::needs(self.data, self.selection) {
            return None;
        }
        Some(match self.lifts {
            Some(memo) => memo.lift(self.data, self.revision, self.selection),
            None => lift::lift(self.data, self.selection).map(Arc::new),
        })
    }

    /// What a tool of scope `scope` that works through groups has loose: [`ToolContext::lifted`], or with nothing selected the shapes of
    /// the whole drawing. Also how many shapes of that are left out, because their groups have linked copies.
    pub fn reach(&self, scope: Scope) -> (Option<Arc<Lifted>>, usize) {
        let whole = scope == Scope::SelectionOrAll && self.selection.is_empty();
        if !whole || self.points.is_some() || self.data.parts.is_empty() {
            return (self.lifted().and_then(Result::ok), 0);
        }
        let (selection, left) = lift::everything(self.data);
        let all = ToolContext {
            selection: &selection,
            ..*self
        };
        (all.lifted().and_then(Result::ok), left)
    }

    /// The same context with the shapes of groups loose.
    pub fn within<'b>(&self, l: &'b Lifted) -> ToolContext<'b>
    where
        'a: 'b,
    {
        ToolContext {
            data: &l.data,
            selection: &l.selection,
            groups: Some(l),
            ..*self
        }
    }

    /// The shapes the selection holds, those of groups included.
    pub fn shape_count(&self) -> usize {
        match self.lifted() {
            Some(Ok(l)) => l.selection.len(),
            _ => self.selection.len(),
        }
    }

    /// The same context while the points `points` of a shape are being edited.
    pub fn with_points(self, points: Option<Points<'a>>) -> ToolContext<'a> {
        ToolContext { points, ..self }
    }

    /// The shapes a tool of scope `scope` works on, as list positions in order.
    pub fn positions(&self, scope: Scope) -> Vec<usize> {
        match scope {
            Scope::Adds => vec![],
            Scope::SelectionOrAll if self.selection.is_empty() => {
                (0..self.data.loops.len()).collect()
            }
            _ => ids::positions(self.data, self.selection),
        }
    }

    /// The document's side of a plan's inputs: edit version, selection and the selected shapes.
    pub fn state(&self) -> DocState {
        use std::hash::{Hash, Hasher};
        // the selected shapes themselves, too: a scratch or Part-edit document can share an edit version with another one
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.data.loops.len().hash(&mut h);
        self.hash_groups(&mut h);
        for l in self
            .data
            .loops
            .iter()
            .filter(|l| self.selection.contains(&l.id))
        {
            l.id.hash(&mut h);
            l.pts.hash(&mut h);
            l.c.hash(&mut h);
        }
        if let Some(p) = self.points {
            p.shape.hash(&mut h);
            p.picked.hash(&mut h);
        }
        DocState {
            revision: self.revision,
            selection: self.selection.clone(),
            shapes: h.finish(),
        }
    }

    /// The groups in the selection, and those with a selected shape: where they are and what is in them.
    fn hash_groups(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        if !lift::needs(self.data, self.selection) {
            return;
        }
        let place = |i: &crate::model::PartInstance, h: &mut _| {
            (i.id, i.part, i.mirror).hash(h);
            [i.x, i.y, i.rot_deg].map(f64::to_bits).hash(h);
        };
        let tops = (self.data.instances.iter()).filter(|i| self.selection.contains(&i.id));
        let held = crate::nesting::reachable_from(self.data, tops.clone().map(|i| i.part));
        tops.for_each(|i| place(i, h));
        for p in &self.data.parts {
            if held.contains(&p.id) || p.loops.iter().any(|l| self.selection.contains(&l.id)) {
                p.children.iter().for_each(|i| place(i, h));
                for l in &p.loops {
                    (l.id, &*l.pts, l.c).hash(h);
                }
            }
        }
    }

    /// The inputs a plan of tool `tool` with `values` depends on.
    pub fn key(&self, tool: ToolId, values: &Values) -> PlanKey {
        PlanKey {
            tool,
            values: values.fingerprint(),
            doc: self.state(),
            sheet: self.sheet,
            in_group: self.in_group,
        }
    }
}

/// The document's state a plan was made in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DocState {
    revision: u64,
    selection: Selection,
    shapes: u64,
}

/// What a plan was made from: the tool, its settings and the document's state. A plan whose key differs from the current
/// one is stale.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlanKey {
    pub tool: ToolId,
    values: u64,
    pub doc: DocState,
    /// The active sheet it was made with, and whether it was for an opened group.
    sheet: ObjectId,
    in_group: bool,
}

/// Why a tool cannot run on the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// Nothing is selected.
    NoSelection,
    /// The selection holds a linked result, or is locked: the reason is a translation key. The tool opens and says it.
    Refused(&'static str),
    /// The selection lacks what the tool works on (two closed outlines, a corner...): the reason is a translation key. Like
    /// [`Unavailable::NoSelection`], it keeps the tool shut and greys out the action.
    Needs(&'static str),
}

impl Unavailable {
    /// The reason for the user, translated.
    pub fn message(self) -> &'static str {
        match self {
            Unavailable::NoSelection => tr("Select a shape first"),
            Unavailable::Refused(k) | Unavailable::Needs(k) => tr(k),
        }
    }
}

/// Why a plan could not be made.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolError {
    Unavailable(Unavailable),
    /// A setting failed validation.
    Field(FieldError),
    /// The values belong to another tool's form.
    WrongForm,
}

impl ToolError {
    pub fn message(&self) -> String {
        match self {
            ToolError::Unavailable(u) => u.message().to_string(),
            ToolError::Field(e) => e.message(),
            ToolError::WrongForm => tr("These settings belong to another tool.").to_string(),
        }
    }
}

/// How a note reads: a warning tells what went wrong or was left out, an info what the tool does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteLevel {
    Info,
    Warning,
}

/// Something a plan has to say about its result. Each tool makes its own notes in its own module (their ids and texts are
/// the tool's), so a new tool adds nothing here.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolNote {
    /// A stable id, `<tool>.<what>`, for tests and scripts (never shown, never translated).
    pub id: &'static str,
    pub level: NoteLevel,
    /// The sentence, translated when the plan was made.
    pub text: String,
}

impl ToolNote {
    pub fn warning(id: &'static str, text: impl Into<String>) -> ToolNote {
        ToolNote {
            id,
            level: NoteLevel::Warning,
            text: text.into(),
        }
    }

    pub fn info(id: &'static str, text: impl Into<String>) -> ToolNote {
        ToolNote {
            id,
            level: NoteLevel::Info,
            text: text.into(),
        }
    }
}

/// One change of a plan, to a top-level object.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanEdit {
    /// Shape `id` becomes `shape` (keeping its id and its place in the list).
    Replace { id: ObjectId, shape: LoopData },
    /// Shape `id` goes; `to` says what became of it.
    Remove { id: ObjectId, to: Removed },
    /// `shape` is added at the end; its id is a local handle, made a fresh document id when the plan is applied. It was made from the
    /// shapes `from`, whose group it goes into (none: from the whole selection).
    Add {
        shape: LoopData,
        from: Vec<ObjectId>,
    },
    /// The objects `ids` (shapes and Part instances) move by `(dx, dy)` mm, as `commands::translate_each` moves them.
    Move { ids: Selection, dx: f64, dy: f64 },
    /// The placed text of group `group` becomes plain outlines: its shapes leave the group and the group goes.
    PlainText { group: i64 },
    /// A unit of objects turns about the centre of its box and moves so its box starts at a place, as
    /// `commands::modify::nest` places it.
    Place(crate::commands::modify::Placement),
    /// The parts go over several sheets, and new ones among them, as `nest::over` planned it.
    Nest(Box<nest::over::Nested>),
    /// One outside cut `depth` mm deep round the shapes the plan adds, as `commands::generate::add_box` makes it (none when
    /// the tool list has only pens).
    OutsideCut { depth: f64 },
    /// The shapes the plan adds become one shape group named `name` that keeps `record` (a generated set, Ext 5h). The record
    /// names the added shapes by [`added_handle`]; a box's outside cut is the one this plan makes.
    Record {
        name: String,
        record: crate::model::Generated,
    },
    /// The shapes `members` (already in the drawing, replaced by this plan or not) become one shape group that keeps
    /// `record`, a fitted set: the group they all are, when it is nothing else, or a new one named after it or `name`
    /// (`commands::fit_joints::regroup`).
    Group {
        members: Vec<ObjectId>,
        name: String,
        record: crate::model::Generated,
    },
}

/// What became of a shape a plan takes away: where its manual tabs and chosen start go (`shapes::keep`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removed {
    /// It was joined into this shape, or was the same outline: the tabs go there, and the start if that has none.
    Into(ObjectId),
    /// It was the same outline as this shape, which may not be changed: the tabs go there if it is linked to their operation.
    CopyOf(ObjectId),
    /// Its outline went into the shapes the plan adds that were made from it: what lies on them goes there, and the rest was cut away.
    Joined,
    /// New shapes were made of it, which do not take them over: they are lost.
    Remade,
    /// Nothing is left of it.
    Gone,
}

/// How a plan's [`PlanEdit::Record`] names the `k`-th shape the plan adds (a reserved id, never saved).
pub fn added_handle(k: usize) -> ObjectId {
    ObjectId::from_wire(crate::ids::EXPANDED_ID + k as u64)
}

/// What is selected after a plan is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterSelect {
    /// The replaced and the added shapes.
    Results,
    /// The selection the plan was made in, less what it removed.
    Keep,
}

/// What a tool would do: the exact edits, what it says about them, and what they were planned from.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolPlan {
    pub key: PlanKey,
    /// The undo step's label (a translation key).
    pub label: &'static str,
    pub edits: Vec<PlanEdit>,
    pub notes: Vec<ToolNote>,
    pub select: AfterSelect,
    /// Curve shapes the plan removes because a polyline it makes took them in (Clean up joining a curve to a polyline;
    /// native curves CV4b): named after the step as curves that became polylines.
    pub to_polyline: Vec<ObjectId>,
    /// Native shapes removed only because native results replaced them (e.g. a circle offset into concentric circles): not
    /// converted to polylines.
    pub kept_native: Vec<ObjectId>,
    /// The edits are to the shapes of groups as loose ones ([`crate::parts::lift`]): of these.
    pub lifted: Option<Selection>,
}

impl ToolPlan {
    /// The shapes the plan turns from a curve into a polyline, in place.
    pub(crate) fn straightened(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.edits.iter().filter_map(|e| match e {
            PlanEdit::Replace { id, shape } if !shape.is_native() => Some(*id),
            _ => None,
        })
    }

    fn of(key: PlanKey, d: &'static ToolDescriptor, p: Planned) -> ToolPlan {
        ToolPlan {
            key,
            label: p.label.unwrap_or(d.title),
            edits: p.edits,
            notes: p.notes,
            select: p.select,
            to_polyline: p.to_polyline,
            kept_native: p.kept_native,
            lifted: None,
        }
    }

    /// The shapes the plan removes while it adds shapes that are not curves: what Combine and an Offset that splits a shape
    /// make their polyline results from (native curves CV4a), and its [`ToolPlan::to_polyline`]. Empty when it adds none
    /// and has none.
    pub fn consumed(&self) -> Vec<ObjectId> {
        let adds_polyline = self
            .edits
            .iter()
            .any(|e| matches!(e, PlanEdit::Add { shape, .. } if !shape.is_native()));
        let removed = self.edits.iter().filter_map(|e| match e {
            PlanEdit::Remove { id, .. } if adds_polyline && !self.kept_native.contains(id) => {
                Some(*id)
            }
            _ => None,
        });
        let mut ids = self.to_polyline.clone();
        ids.extend(removed.filter(|id| !self.to_polyline.contains(id)));
        ids
    }

    /// The notes as one text; `None` when there are none.
    pub fn message(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let texts: Vec<&str> = self.notes.iter().map(|n| n.text.as_str()).collect();
        Some(texts.join(" "))
    }

    /// The warnings as one text: what the tool says about a plan before it is applied (an info note tells what the tool did,
    /// which is only true afterwards). `None` when there are none.
    pub fn warning(&self) -> Option<String> {
        let texts: Vec<&str> = self
            .notes
            .iter()
            .filter(|n| n.level == NoteLevel::Warning)
            .map(|n| n.text.as_str())
            .collect();
        (!texts.is_empty()).then(|| texts.join(" "))
    }

    /// True when a note tells what went wrong or was left out.
    pub fn warns(&self) -> bool {
        self.notes.iter().any(|n| n.level == NoteLevel::Warning)
    }

    /// The ids of the notes, in order.
    pub fn note_ids(&self) -> Vec<&'static str> {
        self.notes.iter().map(|n| n.id).collect()
    }

    /// The project as it would be after the plan, and the selection it would leave, computed on a copy.
    pub fn preview(&self, d: &ProjectData) -> (ProjectData, Selection) {
        let mut after = d.clone();
        let sel = self.apply_to(&mut after);
        (after, sel)
    }

    /// The shapes the plan takes away for another one or for those it adds.
    pub(crate) fn copies(&self) -> impl Iterator<Item = (ObjectId, Instead)> + '_ {
        self.edits.iter().filter_map(|e| match e {
            PlanEdit::Remove { id, to } => match to {
                Removed::Into(to) | Removed::CopyOf(to) => Some((*id, Instead::Shape(*to))),
                Removed::Joined => Some((*id, Instead::New)),
                Removed::Remade | Removed::Gone => None,
            },
            _ => None,
        })
    }

    /// Writes the plan into `d` (a working copy) and returns the new selection ([`AfterSelect`]). Shared by
    /// [`ToolPlan::preview`] and the commit, so a preview shows exactly what Apply writes.
    pub(crate) fn apply_to(&self, d: &mut ProjectData) -> Selection {
        let sel = &self.key.doc.selection;
        let Some(shapes) = &self.lifted else {
            return self.write(d).0;
        };
        // that it works was seen when the plan was made
        self.write_lifted(d, shapes)
            .map_or_else(|_| sel.clone(), |(s, _)| s)
    }

    /// [`ToolPlan::apply_to`] through the groups in the selection. Returns the names of the groups that are gone as well, and does
    /// nothing when the result has no place, for the reason given.
    fn write_lifted(
        &self,
        d: &mut ProjectData,
        shapes: &Selection,
    ) -> Result<(Selection, Vec<String>), &'static str> {
        let sel = &self.key.doc.selection;
        let (ids, gone) = lift::through(d, shapes, |d, _| Ok(self.write(d)), sel)?;
        if self.select == AfterSelect::Results {
            return Ok((ids, gone));
        }
        // what was selected stays so, a shape in a group or the group
        let mut there = crate::ids::all_ids(d);
        there.retain(|id| sel.contains(id));
        Ok((there.into_iter().collect(), gone))
    }

    /// Writes the edits into `d`: the new selection, and what the new shapes were made from.
    fn write(&self, d: &mut ProjectData) -> (Selection, lift::Made) {
        let mut from: Vec<&[ObjectId]> = vec![];
        let mut replaced: Vec<ObjectId> = vec![];
        let mut became = Succession::default();
        let mut removed: Vec<(ObjectId, Removed)> = vec![];
        let mut added: Vec<LoopData> = vec![];
        let mut texts: Vec<i64> = vec![];
        let mut moves: Vec<(Selection, f64, f64)> = vec![];
        let mut places: Vec<crate::commands::modify::Placement> = vec![];
        let mut cut: Option<f64> = None;
        let mut record: Option<(String, crate::model::Generated)> = None;
        let mut regroup: Option<(&[ObjectId], String, crate::model::Generated)> = None;
        for e in &self.edits {
            match e {
                PlanEdit::Replace { id, shape } => {
                    if let Some(slot) = d.loops.iter_mut().find(|l| l.id == *id) {
                        became.replace(slot, shape.clone());
                        replaced.push(*id);
                    }
                }
                PlanEdit::Remove { id, to } => removed.push((*id, *to)),
                PlanEdit::Add { shape, from: f } => {
                    added.push(shape.clone());
                    from.push(f);
                }
                PlanEdit::Move { ids, dx, dy } => moves.push((ids.clone(), *dx, *dy)),
                PlanEdit::PlainText { group } => texts.push(*group),
                PlanEdit::Place(p) => places.push(p.clone()),
                PlanEdit::Nest(n) => {
                    let mut after = d.clone();
                    // that it works was seen when the plan was made
                    if n.apply(&mut after).is_ok() {
                        *d = after;
                    }
                }
                PlanEdit::OutsideCut { depth } => cut = Some(*depth),
                PlanEdit::Record { name, record: r } => record = Some((name.clone(), r.clone())),
                PlanEdit::Group {
                    members,
                    name,
                    record: r,
                } => regroup = Some((members, name.clone(), r.clone())),
            }
        }
        let gone: HashMap<ObjectId, Removed> = removed.into_iter().collect();
        for l in d.loops.iter().filter(|l| gone.contains_key(&l.id)) {
            let to = match gone[&l.id] {
                Removed::Into(id) => Became::Into(id),
                Removed::CopyOf(id) => Became::CopyOf(id),
                Removed::Joined | Removed::Remade | Removed::Gone => Became::Gone,
            };
            became.say(l.clone(), to);
        }
        let joined = joined::Joined::of(d, &gone);
        became.carry(d);
        if !moves.is_empty() {
            let changes = crate::commands::translate_each_changes(d, &moves);
            // moves of objects that exist are always valid; a refused batch leaves the copy as it was
            if crate::document::edit::apply(d, changes).is_err() {
                return (self.key.doc.selection.clone(), lift::Made::new());
            }
        }
        crate::commands::modify::place(d, &places);
        if !gone.is_empty() {
            d.loops.retain(|l| !gone.contains_key(&l.id));
        }
        crate::commands::drawing::unmake_texts(d, &texts);
        let start = d.loops.len();
        d.loops.extend(added);
        ids::normalize(d);
        joined.carry(d, start, &from);
        let mut cut_op = None;
        if let Some(depth) = cut {
            let new: Selection = d.loops[start..].iter().map(|l| l.id).collect();
            if crate::commands::generate::outside_cut(d, &new, depth)
                == crate::commands::generate::BoxCut::Added
            {
                cut_op = d.ops.last().map(|o| o.id);
            }
        }
        if let Some((name, mut r)) = record {
            let ids: Vec<ObjectId> = d.loops[start..].iter().map(|l| l.id).collect();
            r.remap(|h| {
                h.get()
                    .checked_sub(crate::ids::EXPANDED_ID)
                    .and_then(|k| ids.get(k as usize).copied())
                    .unwrap_or(ObjectId::NONE)
            });
            if let crate::model::Generated::Box(b) = &mut r {
                b.cut = cut_op;
            }
            let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0).max(0) + 1;
            for l in &mut d.loops[start..] {
                l.grp = Some(gid);
            }
            d.groups.push(crate::model::ShapeGroup {
                id: gid,
                name,
                locked: false,
                text: None,
                linked: None,
                generated: Some(r),
            });
        }
        if let Some((members, name, r)) = regroup {
            crate::commands::fit_joints::regroup(d, members, name, r);
        }
        let new = d.loops[start..].iter().map(|l| l.id);
        let made = new.zip(from.into_iter().map(<[_]>::to_vec)).collect();
        let select = match self.select {
            AfterSelect::Results => replaced
                .into_iter()
                .chain(d.loops[start..].iter().map(|l| l.id))
                .collect(),
            AfterSelect::Keep => self
                .key
                .doc
                .selection
                .iter()
                .copied()
                .filter(|id| {
                    d.loops.iter().any(|l| l.id == *id) || d.instances.iter().any(|i| i.id == *id)
                })
                .collect(),
        };
        (select, made)
    }
}

/// The object-safe tool contract the registry holds.
pub trait ShapeTool: Sync {
    fn descriptor(&self) -> &'static ToolDescriptor;
    /// `Ok` when the tool can run on `ctx`'s selection.
    fn available(&self, ctx: &ToolContext) -> Result<(), Unavailable>;
    /// The plan for `values` (which must be of this tool's form). Pure: the same context and values give the same plan.
    fn plan(&self, ctx: &ToolContext, values: &Values) -> Result<ToolPlan, ToolError>;
    /// The search that goes on from [`ShapeTool::plan`] until `stop` is set; `None` when the tool has one answer only.
    fn search(&self, _ctx: &ToolContext, _values: &Values, _stop: &StopFlag) -> Option<PlanSearch> {
        None
    }
}

/// A tool with typed parameters; [`Typed`] adapts it to [`ShapeTool`].
pub trait TypedTool: Sync {
    type Params;
    /// It works on the shapes of the selected groups, as if they were loose: `ctx` has them so. False for a tool that takes a group as
    /// a whole.
    const THROUGH_GROUPS: bool = false;
    fn descriptor() -> &'static ToolDescriptor;
    /// The typed parameters from validated values of the tool's form.
    fn params(values: &Values) -> Result<Self::Params, FieldError>;
    fn available(ctx: &ToolContext) -> Result<(), Unavailable>;
    /// The edits and notes for `params`; called only when [`TypedTool::available`] said yes.
    fn edits(ctx: &ToolContext, params: &Self::Params) -> Planned;
    /// For a tool that finds a better plan the longer it looks: what looks for it. Cheap; the work is in its rounds.
    fn search(
        _ctx: &ToolContext,
        _params: &Self::Params,
        _stop: &StopFlag,
    ) -> Option<Box<dyn Improve>> {
        None
    }
}

/// What [`TypedTool::edits`] returns: the edits, the notes, the undo label and what to select after.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub edits: Vec<PlanEdit>,
    pub notes: Vec<ToolNote>,
    /// The undo step's label (a translation key); `None` takes the tool's title.
    pub label: Option<&'static str>,
    pub select: AfterSelect,
    /// See [`ToolPlan::to_polyline`].
    pub to_polyline: Vec<ObjectId>,
    /// See [`ToolPlan::kept_native`].
    pub kept_native: Vec<ObjectId>,
}

impl Planned {
    /// Edits and notes that select their results, under the tool's title.
    pub fn results(edits: Vec<PlanEdit>, notes: Vec<ToolNote>) -> Planned {
        Planned {
            edits,
            notes,
            label: None,
            select: AfterSelect::Results,
            to_polyline: vec![],
            kept_native: vec![],
        }
    }

    /// Edits and notes that keep the selection, under the tool's title.
    pub fn keep(edits: Vec<PlanEdit>, notes: Vec<ToolNote>) -> Planned {
        Planned {
            select: AfterSelect::Keep,
            ..Planned::results(edits, notes)
        }
    }

    /// Nothing to do, and why.
    pub fn nothing(note: ToolNote) -> Planned {
        Planned::keep(vec![], vec![note])
    }
}

/// The adapter from [`TypedTool`] to [`ShapeTool`].
pub struct Typed<T>(PhantomData<fn() -> T>);

impl<T> Typed<T> {
    pub const fn new() -> Typed<T> {
        Typed(PhantomData)
    }
}

impl<T: TypedTool> Typed<T> {
    /// Whether the tool can run, with the shapes of the selected groups loose in `lifted`.
    fn available_on(
        ctx: &ToolContext,
        lifted: Option<Result<Arc<Lifted>, &'static str>>,
    ) -> Result<(), Unavailable> {
        match lifted {
            None => T::available(ctx),
            Some(Err(why)) => Err(Unavailable::Refused(why)),
            Some(Ok(l)) => T::available(&ctx.within(&l)),
        }
    }
}

impl<T> Default for Typed<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: TypedTool> ShapeTool for Typed<T> {
    fn descriptor(&self) -> &'static ToolDescriptor {
        T::descriptor()
    }
    fn available(&self, ctx: &ToolContext) -> Result<(), Unavailable> {
        Self::available_on(ctx, T::THROUGH_GROUPS.then(|| ctx.lifted()).flatten())
    }
    fn plan(&self, ctx: &ToolContext, values: &Values) -> Result<ToolPlan, ToolError> {
        let d = T::descriptor();
        if !same_form(values.form(), d.fields) {
            return Err(ToolError::WrongForm);
        }
        // a value is checked when it is set, but a cutter it names may have left the project since
        values
            .check(&FieldContext {
                tools: &ctx.data.tools,
            })
            .map_err(ToolError::Field)?;
        let params = T::params(values).map_err(ToolError::Field)?;
        let lifted = T::THROUGH_GROUPS.then(|| ctx.lifted()).flatten();
        Self::available_on(ctx, lifted).map_err(ToolError::Unavailable)?;
        let (lifted, left) = match T::THROUGH_GROUPS {
            true => ctx.reach(d.scope),
            false => (None, 0),
        };
        let p = match &lifted {
            Some(l) => T::edits(&ctx.within(l), &params),
            None => T::edits(ctx, &params),
        };
        let mut plan = ToolPlan::of(ctx.key(d.id, values), d, p);
        plan.lifted = lifted.map(|l| l.selection.clone());
        if let Some(shapes) = plan.lifted.as_ref().filter(|_| !plan.edits.is_empty()) {
            match plan.write_lifted(&mut ctx.data.clone(), shapes) {
                Ok((_, gone)) => plan.notes.extend(gone.iter().map(|name| {
                    let text = tr_f("{name} is empty now, so it is gone.", &[("name", name)]);
                    ToolNote::info(EMPTY_GROUP, text)
                })),
                Err(why) => {
                    plan.edits.clear();
                    plan.notes = vec![ToolNote::warning(NO_PLACE, tr(why))];
                }
            }
        }
        if left > 0 {
            plan.notes.push(ToolNote::info(
                LINKED_LEFT,
                tr_n(
                    left as u64,
                    "{n} shape in groups with linked copies or in a live array was left as it is: open such a group to change it.",
                    "{n} shapes in groups with linked copies or in a live array were left as they are: open such a group to change them.",
                ),
            ));
        }
        Ok(plan)
    }
    fn search(&self, ctx: &ToolContext, values: &Values, stop: &StopFlag) -> Option<PlanSearch> {
        let d = T::descriptor();
        if !same_form(values.form(), d.fields) || T::available(ctx).is_err() {
            return None;
        }
        let inner = T::search(ctx, &T::params(values).ok()?, stop)?;
        Some(PlanSearch::new(ctx.key(d.id, values), d, inner))
    }
}

/// A group is gone, because the tool left nothing in it.
pub const EMPTY_GROUP: &str = "groups.empty";
/// Nothing was selected, and the shapes of groups with linked copies were left out.
pub const LINKED_LEFT: &str = "groups.linked_left";
/// The result has no place among the groups the shapes are in, so nothing was done.
pub const NO_PLACE: &str = "groups.no_place";

/// The refusals every tool that reshapes the selected shapes shares: a linked result without its sources, a linked result at
/// all, a placed Part, or a locked shape.
pub fn reshape_refusal(d: &ProjectData, sel: &Selection) -> Option<&'static str> {
    crate::why::linked(d, sel)
        .or_else(|| crate::why::reshape_selection(d, sel))
        .or_else(|| {
            crate::document::sel_locked_in(d, sel).then_some(n_(
                "Some of the selected shapes are locked (their layer or drawing): unlock them first.",
            ))
        })
}

/// Every shape tool, in menu order.
pub static REGISTRY: &[&dyn ShapeTool] = &[
    &combine::COMBINE,
    &align::ALIGN,
    &corners::CORNERS_TOOL,
    &offset::OFFSET,
    &clean::CLEAN,
    &to_curve::TO_CURVE,
    &nest::NEST,
    &fingers::FINGERS,
    &fit_joints::FIT_JOINTS,
    &boxes::BOX,
];

/// The registered tool with id `id`.
pub fn find(id: ToolId) -> Option<&'static dyn ShapeTool> {
    REGISTRY.iter().copied().find(|t| t.descriptor().id == id)
}

/// Why a registry is malformed.
#[derive(Clone, Debug, PartialEq)]
pub enum RegistryError {
    DuplicateId(ToolId),
    /// Two tools share a key combination.
    ShortcutClash(ToolId, ToolId),
    /// A shortcut's key is not an upper-case ASCII letter or digit.
    BadShortcut(ToolId),
    /// The orders do not increase along the list.
    Order(ToolId),
    Form(ToolId, FormError),
}

/// Checks a registry: unique ids, increasing orders, well-formed and distinct shortcuts and sound forms.
pub fn check_registry(tools: &[&dyn ShapeTool]) -> Result<(), RegistryError> {
    for (i, t) in tools.iter().enumerate() {
        let d = t.descriptor();
        let before = &tools[..i];
        if before.iter().any(|o| o.descriptor().id == d.id) {
            return Err(RegistryError::DuplicateId(d.id));
        }
        if before
            .last()
            .is_some_and(|o| o.descriptor().order >= d.order)
        {
            return Err(RegistryError::Order(d.id));
        }
        if let Some(c) = d.shortcut {
            if !(c.key.is_ascii_uppercase() || c.key.is_ascii_digit()) {
                return Err(RegistryError::BadShortcut(d.id));
            }
            if let Some(o) = before.iter().find(|o| o.descriptor().shortcut == Some(c)) {
                return Err(RegistryError::ShortcutClash(o.descriptor().id, d.id));
            }
        }
        check_form(d.fields).map_err(|e| RegistryError::Form(d.id, e))?;
    }
    Ok(())
}
