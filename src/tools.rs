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
//! host window (`gui/src/toolhost.rs`) draws every registered tool, so a new tool adds a module here and a registry entry, not
//! fields to `App` or branches to the frame. Tools write the typed vocabulary of [`crate::settings`]; [`TypedTool`] turns a
//! tool with typed parameters into the object-safe contract.
use std::collections::BTreeSet;
use std::marker::PhantomData;

use crate::document::Document;
use crate::i18n::{n_, tr, tr_f, tr_n, tr_nf};
use crate::ids::{self, ObjectId};
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::settings::{check_form, same_form, FieldError, FieldSpec, FormError, Values};
use crate::shapes;
use crate::workflow::StepOf;

pub mod align;
pub mod clean;
pub mod combine;
pub mod corners;
pub mod offset;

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
    /// Menu and palette label (a translation key, with "…" when it opens a window).
    pub name: &'static str,
    /// Window title and undo step label (a translation key).
    pub title: &'static str,
    /// What the window's help button says (a translation key).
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
    /// Whether the window stays open after a change ([`Finish::Repeat`]) or closes ([`Finish::Once`]).
    pub finish: Finish,
    /// What the button that commits says (a translation key): "Apply", "OK", "Clean up"...
    pub apply: &'static str,
    /// What the tool works on.
    pub scope: Scope,
    /// True when it works on the picked points while a shape's points are edited ([`ToolContext::points`]).
    pub points: bool,
    /// What its button in the drawing palette says on hover (a translation key); `None` for a tool without one.
    pub button: Option<&'static str>,
}

/// The window's lifecycle after a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// Apply and Close: the window stays open, to go again.
    Repeat,
    /// OK and Cancel: the window closes once the tool changed something (it stays open with the note when nothing changed).
    Once,
}

/// What a tool works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The selected shapes.
    Selection,
    /// The selected shapes, or every shape when nothing is selected.
    SelectionOrAll,
}

/// The points picked in the shape whose points are being edited: a tool may work on those instead of on whole shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Points<'a> {
    pub shape: ObjectId,
    /// Point indices of that shape.
    pub picked: &'a BTreeSet<usize>,
}

/// What a tool may read: the project, the selection, the document's edit version and the points picked while a shape's points
/// are edited, never a way to write.
#[derive(Clone, Copy)]
pub struct ToolContext<'a> {
    pub data: &'a ProjectData,
    pub selection: &'a Selection,
    pub revision: u64,
    pub points: Option<Points<'a>>,
}

impl<'a> ToolContext<'a> {
    pub fn of(doc: &'a Document) -> ToolContext<'a> {
        ToolContext {
            data: doc.data(),
            selection: doc.selection(),
            revision: doc.edit_ver(),
            points: None,
        }
    }

    /// The same context while the points `points` of a shape are being edited.
    pub fn with_points(self, points: Option<Points<'a>>) -> ToolContext<'a> {
        ToolContext { points, ..self }
    }

    /// The shapes a tool of scope `scope` works on, as list positions in order.
    pub fn positions(&self, scope: Scope) -> Vec<usize> {
        if scope == Scope::SelectionOrAll && self.selection.is_empty() {
            (0..self.data.loops.len()).collect()
        } else {
            ids::positions(self.data, self.selection)
        }
    }

    /// The document's side of a plan's inputs: edit version, selection and the selected shapes.
    pub fn state(&self) -> DocState {
        use std::hash::{Hash, Hasher};
        // the selected shapes themselves, too: a scratch or Part-edit document can share an edit version with another one
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.data.loops.len().hash(&mut h);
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

    /// The inputs a plan of tool `tool` with `values` depends on.
    pub fn key(&self, tool: ToolId, values: &Values) -> PlanKey {
        PlanKey {
            tool,
            values: values.fingerprint(),
            doc: self.state(),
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
}

/// Why a tool cannot run on the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// Nothing is selected.
    NoSelection,
    /// The selection holds a linked result, or is locked: the reason is a translation key. The window opens and says it.
    Refused(&'static str),
    /// The selection lacks what the tool works on (two closed outlines, a corner...): the reason is a translation key. Like
    /// [`Unavailable::NoSelection`], it keeps the window shut and greys out the action.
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

/// Something a plan has to say about its result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolNote {
    /// Offset: open shapes left alone.
    OpenSkipped(usize),
    /// Offset: shapes that vanish when shrunk by `distance_mm`.
    TooSmall { count: usize, distance_mm: f64 },
    /// Combine: fewer than two closed shapes.
    NeedTwoClosed,
    /// Combine: the result is empty.
    NothingLeft,
    /// Combine: open shapes left out.
    OpenLeftOut(usize),
    /// Fillet and chamfer: no sharp corner in the selection.
    NoCorners,
    /// Fillet and chamfer: corners too tight for the size, made as large as fits.
    CornersLimited(usize),
    /// Texts whose letters change become plain outlines.
    TextOutlines,
    /// Dogbones: no closed shape selected.
    NoClosed,
    /// Dogbones: no inside corner needs a relief for the cutter.
    NoReliefCorners,
    /// Dogbones: reliefs made (T-bones when `tbone`).
    Reliefs { count: usize, tbone: bool },
    /// Dogbones: the reliefs follow the operation's tool, but the shapes are in no operation with one: `dia_mm` is used.
    NoOperationTool { dia_mm: f64 },
    /// Dogbones work on whole shapes, not on picked points.
    DogbonePoints,
    /// Picked points: none of them is a sharp corner.
    PointsNotCorners,
    /// Picked points: `count` corners rounded (or bevelled when `chamfer`), `limited` of them made smaller than asked.
    PointsDone {
        count: usize,
        chamfer: bool,
        limited: usize,
    },
    /// Clean up: every shape in reach is locked, hidden or a linked result.
    NothingInReach,
    /// Clean up: nothing would change.
    NothingToClean,
    /// Clean up: what it does.
    Cleaned {
        joined: usize,
        closed: usize,
        duplicates: usize,
        tiny: usize,
        simplified: usize,
        open_left: usize,
    },
    /// Align to each other needs two objects.
    AlignNeedsTwo,
    /// Distribute needs three objects.
    DistributeNeedsThree,
}

impl ToolNote {
    pub fn message(self) -> String {
        match self {
            ToolNote::OpenSkipped(n) => tr_n(
                n as u64,
                "{n} open shape cannot be offset",
                "{n} open shapes cannot be offset",
            ),
            ToolNote::TooSmall { count, distance_mm } => tr_nf(
                count as u64,
                "{n} shape is too small to shrink by {d} mm",
                "{n} shapes are too small to shrink by {d} mm",
                &[("d", &distance_mm)],
            ),
            ToolNote::NeedTwoClosed => tr("Select at least two closed shapes.").into(),
            ToolNote::NothingLeft => {
                tr("Nothing is left: the shapes do not overlap that way.").into()
            }
            ToolNote::OpenLeftOut(n) => tr_n(
                n as u64,
                "{n} open shape was left out.",
                "{n} open shapes were left out.",
            ),
            ToolNote::NoCorners => tr("There are no sharp corners in the selection.").into(),
            ToolNote::CornersLimited(n) => tr_n(
                n as u64,
                "{n} corner was too tight for that size and got the largest that fits.",
                "{n} corners were too tight for that size and got the largest that fits.",
            ),
            ToolNote::TextOutlines => {
                tr("The text is now plain outlines, so it can no longer be edited as text.").into()
            }
            ToolNote::NoClosed => tr("Select one or more closed shapes.").into(),
            ToolNote::NoReliefCorners => {
                tr("There are no sharp inside corners that need a relief for this cutter.").into()
            }
            ToolNote::Reliefs { count, tbone } => {
                if tbone {
                    tr_n(count as u64, "{n} T-bone added.", "{n} T-bones added.")
                } else {
                    tr_n(count as u64, "{n} dogbone added.", "{n} dogbones added.")
                }
            }
            ToolNote::NoOperationTool { dia_mm } => tr_f(
                "Not in an operation with a cutter yet: using {d} mm.",
                &[("d", &dia_mm)],
            ),
            ToolNote::DogbonePoints => {
                tr("Dogbones work on whole shapes: stop editing points first.").into()
            }
            ToolNote::PointsNotCorners => tr("The selected points are not sharp corners.").into(),
            ToolNote::PointsDone {
                count,
                chamfer,
                limited,
            } => {
                let what = if chamfer {
                    tr_n(
                        count as u64,
                        "Chamfered {n} corner",
                        "Chamfered {n} corners",
                    )
                } else {
                    tr_n(count as u64, "Rounded {n} corner", "Rounded {n} corners")
                };
                let lim = if limited > 0 {
                    tr_f(
                        " ({n} too tight, made as large as fits)",
                        &[("n", &limited)],
                    )
                } else {
                    String::new()
                };
                format!("{what}{lim}.")
            }
            ToolNote::NothingInReach => {
                tr("Nothing to clean up: the shapes are locked or hidden.").into()
            }
            ToolNote::NothingToClean => tr("Nothing to clean up.").into(),
            ToolNote::Cleaned {
                joined,
                closed,
                duplicates,
                tiny,
                simplified,
                open_left,
            } => cleaned_message(joined, closed, duplicates, tiny, simplified, open_left),
            ToolNote::AlignNeedsTwo => {
                tr("Select two or more objects to align to each other").into()
            }
            ToolNote::DistributeNeedsThree => {
                tr("Select three or more objects to distribute").into()
            }
        }
    }

    /// True for a note that tells what went wrong or was left out; false for one that only says what the tool does.
    pub fn warning(self) -> bool {
        !matches!(
            self,
            ToolNote::Reliefs { .. } | ToolNote::PointsDone { .. } | ToolNote::Cleaned { .. }
        )
    }

    /// True when the message is a fragment, joined to the others with "; " and closed with a full stop (Offset's notes).
    fn fragment(self) -> bool {
        matches!(self, ToolNote::OpenSkipped(_) | ToolNote::TooSmall { .. })
    }
}

/// What Clean up reports: "Joined 2 pieces, removed 1 duplicate." and the open contours left.
fn cleaned_message(
    joined: usize,
    closed: usize,
    duplicates: usize,
    tiny: usize,
    simplified: usize,
    open_left: usize,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if joined > 0 {
        parts.push(tr_n(joined as u64, "joined {n} piece", "joined {n} pieces"));
    }
    if closed > 0 {
        parts.push(tr_n(
            closed as u64,
            "closed {n} outline",
            "closed {n} outlines",
        ));
    }
    if duplicates > 0 {
        parts.push(tr_n(
            duplicates as u64,
            "removed {n} duplicate",
            "removed {n} duplicates",
        ));
    }
    if tiny > 0 {
        parts.push(tr_n(
            tiny as u64,
            "removed {n} empty shape",
            "removed {n} empty shapes",
        ));
    }
    if simplified > 0 {
        parts.push(tr_n(
            simplified as u64,
            "simplified outlines ({n} point removed)",
            "simplified outlines ({n} points removed)",
        ));
    }
    let mut m = parts.join(", ");
    if let Some(c) = m.chars().next() {
        m = c.to_uppercase().collect::<String>() + &m[c.len_utf8()..];
    }
    m.push('.');
    if open_left > 0 {
        m.push(' ');
        m.push_str(&tr_n(
            open_left as u64,
            "{n} open contour left.",
            "{n} open contours left.",
        ));
    }
    m
}

/// One change of a plan, to a top-level object.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanEdit {
    /// Shape `id` becomes `shape` (keeping its id and its place in the list).
    Replace { id: ObjectId, shape: LoopData },
    /// Shape `id` goes, with its manual tabs.
    Remove { id: ObjectId },
    /// `shape` is added at the end; its id is a local handle, made a fresh document id when the plan is applied.
    Add { shape: LoopData },
    /// The objects `ids` (shapes and Part instances) move by `(dx, dy)` mm, as `commands::translate_each` moves them.
    Move { ids: Selection, dx: f64, dy: f64 },
    /// The placed text of group `group` becomes plain outlines: its shapes leave the group and the group goes.
    PlainText { group: i64 },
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
}

impl ToolPlan {
    /// The notes as one text, translated; `None` when there are none.
    pub fn message(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let frags: Vec<String> = self
            .notes
            .iter()
            .filter(|n| n.fragment())
            .map(|n| n.message())
            .collect();
        let mut out: Vec<String> = vec![];
        if !frags.is_empty() {
            out.push(frags.join("; ") + ".");
        }
        out.extend(
            self.notes
                .iter()
                .filter(|n| !n.fragment())
                .map(|n| n.message()),
        );
        Some(out.join(" "))
    }

    /// True when a note tells what went wrong or was left out.
    pub fn warns(&self) -> bool {
        self.notes.iter().any(|n| n.warning())
    }

    /// The project as it would be after the plan, and the selection it would leave, computed on a copy.
    pub fn preview(&self, d: &ProjectData) -> (ProjectData, Selection) {
        let mut after = d.clone();
        let sel = self.apply_to(&mut after);
        (after, sel)
    }

    /// Writes the plan into `d` (a working copy) and returns the new selection ([`AfterSelect`]). Shared by
    /// [`ToolPlan::preview`] and the commit, so a preview shows exactly what Apply writes.
    pub(crate) fn apply_to(&self, d: &mut ProjectData) -> Selection {
        let mut replaced: Vec<ObjectId> = vec![];
        let mut removed: Vec<ObjectId> = vec![];
        let mut added: Vec<LoopData> = vec![];
        let mut texts: Vec<i64> = vec![];
        let mut moves: Vec<(Selection, f64, f64)> = vec![];
        for e in &self.edits {
            match e {
                PlanEdit::Replace { id, shape } => {
                    if let Some(slot) = d.loops.iter_mut().find(|l| l.id == *id) {
                        *slot = shape.clone();
                        slot.id = *id;
                        replaced.push(*id);
                    }
                }
                PlanEdit::Remove { id } => removed.push(*id),
                PlanEdit::Add { shape } => added.push(shape.clone()),
                PlanEdit::Move { ids, dx, dy } => moves.push((ids.clone(), *dx, *dy)),
                PlanEdit::PlainText { group } => texts.push(*group),
            }
        }
        if !moves.is_empty() {
            let changes = crate::commands::translate_each_changes(d, &moves);
            // moves of objects that exist are always valid; a refused batch leaves the copy as it was
            if crate::document::edit::apply(d, changes).is_err() {
                return self.key.doc.selection.clone();
            }
        }
        if !removed.is_empty() {
            let gone: std::collections::HashSet<ObjectId> = removed.iter().copied().collect();
            d.loops.retain(|l| !gone.contains(&l.id));
            shapes::tabs_drop(&mut d.ops, &removed);
        }
        crate::commands::drawing::unmake_texts(d, &texts);
        let start = d.loops.len();
        d.loops.extend(added);
        ids::normalize(d);
        match self.select {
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
        }
    }
}

/// The object-safe tool contract the registry holds.
pub trait ShapeTool: Sync {
    fn descriptor(&self) -> &'static ToolDescriptor;
    /// `Ok` when the tool can run on `ctx`'s selection.
    fn available(&self, ctx: &ToolContext) -> Result<(), Unavailable>;
    /// The plan for `values` (which must be of this tool's form). Pure: the same context and values give the same plan.
    fn plan(&self, ctx: &ToolContext, values: &Values) -> Result<ToolPlan, ToolError>;
}

/// A tool with typed parameters; [`Typed`] adapts it to [`ShapeTool`].
pub trait TypedTool: Sync {
    type Params;
    fn descriptor() -> &'static ToolDescriptor;
    /// The typed parameters from validated values of the tool's form.
    fn params(values: &Values) -> Result<Self::Params, FieldError>;
    fn available(ctx: &ToolContext) -> Result<(), Unavailable>;
    /// The edits and notes for `params`; called only when [`TypedTool::available`] said yes.
    fn edits(ctx: &ToolContext, params: &Self::Params) -> Planned;
}

/// What [`TypedTool::edits`] returns: the edits, the notes, the undo label and what to select after.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub edits: Vec<PlanEdit>,
    pub notes: Vec<ToolNote>,
    /// The undo step's label (a translation key); `None` takes the tool's title.
    pub label: Option<&'static str>,
    pub select: AfterSelect,
}

impl Planned {
    /// Edits and notes that select their results, under the tool's title.
    pub fn results(edits: Vec<PlanEdit>, notes: Vec<ToolNote>) -> Planned {
        Planned {
            edits,
            notes,
            label: None,
            select: AfterSelect::Results,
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
        T::available(ctx)
    }
    fn plan(&self, ctx: &ToolContext, values: &Values) -> Result<ToolPlan, ToolError> {
        let d = T::descriptor();
        if !same_form(values.form(), d.fields) {
            return Err(ToolError::WrongForm);
        }
        let params = T::params(values).map_err(ToolError::Field)?;
        T::available(ctx).map_err(ToolError::Unavailable)?;
        let p = T::edits(ctx, &params);
        Ok(ToolPlan {
            key: ctx.key(d.id, values),
            label: p.label.unwrap_or(d.title),
            edits: p.edits,
            notes: p.notes,
            select: p.select,
        })
    }
}

/// The refusals every tool that reshapes the selected shapes shares: a linked result without its sources, a linked result at
/// all, or a locked shape.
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
