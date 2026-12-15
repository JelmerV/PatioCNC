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
use std::marker::PhantomData;

use crate::document::Document;
use crate::i18n::{n_, tr, tr_n, tr_nf};
use crate::ids::{self, ObjectId};
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::settings::{check_form, same_form, FieldError, FieldSpec, FormError, Values};
use crate::shapes;
use crate::workflow::StepOf;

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
}

/// What a tool may read: the project, the selection and the document's edit version, never a way to write.
#[derive(Clone, Copy)]
pub struct ToolContext<'a> {
    pub data: &'a ProjectData,
    pub selection: &'a Selection,
    pub revision: u64,
}

impl<'a> ToolContext<'a> {
    pub fn of(doc: &'a Document) -> ToolContext<'a> {
        ToolContext {
            data: doc.data(),
            selection: doc.selection(),
            revision: doc.edit_ver(),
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
    /// The selection holds a linked result, or is locked: the reason is a translation key.
    Refused(&'static str),
}

impl Unavailable {
    /// The reason for the user, translated.
    pub fn message(self) -> &'static str {
        match self {
            Unavailable::NoSelection => tr("Select a shape first"),
            Unavailable::Refused(k) => tr(k),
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
    /// Open shapes left alone.
    OpenSkipped(usize),
    /// Shapes that vanish when shrunk by `distance_mm`.
    TooSmall { count: usize, distance_mm: f64 },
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
        }
    }
}

/// One change of a plan, to a top-level shape.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanEdit {
    /// Shape `id` becomes `shape` (keeping its id and its place in the list).
    Replace { id: ObjectId, shape: LoopData },
    /// Shape `id` goes, with its manual tabs.
    Remove { id: ObjectId },
    /// `shape` is added at the end; its id is a local handle, made a fresh document id when the plan is applied.
    Add { shape: LoopData },
}

/// What a tool would do: the exact edits, what it says about them, and what they were planned from.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolPlan {
    pub key: PlanKey,
    /// The undo step's label (a translation key).
    pub label: &'static str,
    pub edits: Vec<PlanEdit>,
    pub notes: Vec<ToolNote>,
}

impl ToolPlan {
    /// The notes as one sentence, translated; `None` when there are none.
    pub fn message(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let parts: Vec<String> = self.notes.iter().map(|n| n.message()).collect();
        Some(parts.join("; ") + ".")
    }

    /// The project as it would be after the plan, and the selection it would leave, computed on a copy.
    pub fn preview(&self, d: &ProjectData) -> (ProjectData, Selection) {
        let mut after = d.clone();
        let sel = self.apply_to(&mut after);
        (after, sel)
    }

    /// Writes the plan into `d` (a working copy) and returns the new selection: the replaced shapes and the added ones. Shared by
    /// [`ToolPlan::preview`] and the commit, so a preview shows exactly what Apply writes.
    pub(crate) fn apply_to(&self, d: &mut ProjectData) -> Selection {
        let mut replaced: Vec<ObjectId> = vec![];
        let mut removed: Vec<ObjectId> = vec![];
        let mut added: Vec<LoopData> = vec![];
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
            }
        }
        if !removed.is_empty() {
            let gone: std::collections::HashSet<ObjectId> = removed.iter().copied().collect();
            d.loops.retain(|l| !gone.contains(&l.id));
            shapes::tabs_drop(&mut d.ops, &removed);
        }
        let start = d.loops.len();
        d.loops.extend(added);
        ids::normalize(d);
        replaced
            .into_iter()
            .chain(d.loops[start..].iter().map(|l| l.id))
            .collect()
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
    fn edits(ctx: &ToolContext, params: &Self::Params) -> (Vec<PlanEdit>, Vec<ToolNote>);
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
        let (edits, notes) = T::edits(ctx, &params);
        Ok(ToolPlan {
            key: ctx.key(d.id, values),
            label: d.title,
            edits,
            notes,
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
pub static REGISTRY: &[&dyn ShapeTool] = &[&offset::OFFSET];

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
