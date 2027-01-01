//! Dependency-driven generators (Ext 5, editing plan phase 5): shapes a generator made from settings and from parts of the
//! project, kept up to date when what they depend on changes.
//!
//! A generator is a [`DynGenerator`]: a [`GeneratorDescriptor`] (stable id, translated name, order, [`Mode`]),
//! [`DynGenerator::instances`], which lists what it made in a project (one [`Instance`] per set of shapes, each with its typed
//! [`Dependency`]s and its member shapes), and [`DynGenerator::regenerate`], a pure function of a read-only
//! [`GeneratorContext`] that returns a [`RegenPlan`]: the members it replaces, adds or removes, matched by stable id, so a
//! member that stays keeps its id (and its tabs and operations). Generators never see the document or its history.
//!
//! The coordinator ([`follow`]) runs them for an edit: the [`DependencyIndex`] finds the instances whose dependencies the edit
//! touched ([`Touched::between`]), adds the instances that read their outputs, orders them topologically (ties by registry
//! order, then scope, then key: the order is deterministic) and refuses a cycle before anything runs. It regenerates each against the
//! staged project, which then includes what the earlier ones made, within [`Limits`], and either applies every plan or, on
//! cancellation, a cycle, a broken plan or a bound, none (the staged project is put back as it was). An instance that does
//! not fit keeps its shapes and says why ([`Finding`]). The application commands (`commands::regen`) stage the edit on a
//! working copy and commit the originating edit together with what followed as one undo step; undo and redo replay those
//! recorded changes and never run a generator. `Document` knows no generator.
//!
//! [`REGISTRY`] is the explicit ordered list of generators (no runtime discovery); [`check_registry`] rejects duplicate ids
//! and an order that does not increase. [`Mode::Explicit`] generators run only when asked for by key, never because a
//! dependency changed.
//!
//! The contract of Ext 5f: a set lives in the drawing or in one Part's definition ([`SetScope`]); a Part-scoped set's members
//! and plan are that Part's own shapes, so every instance of the Part follows. Besides its shapes a set may own operations,
//! its shape group (where its settings are saved) and the project's relief ([`Instance`]); its plan may change those and
//! nothing else. An explicit regeneration may carry new settings ([`Request`]), checked against the generator's form before
//! anything runs. Generators read fonts through [`Assets`], never from the system themselves, and may say that a set no
//! longer matches its inputs without running ([`DynGenerator::stale`]).
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData, Relief, ShapeGroup};
use crate::settings::{FieldSpec, Values};

mod assets;
pub mod boxes;
mod coordinator;
pub mod fingers;
pub mod fit_joints;
mod index;
pub mod relief;
#[cfg(test)]
pub(crate) mod testgen;
#[cfg(test)]
mod tests;
pub mod text;

pub use assets::{
    bundled_font, register_font, set_font_resolver, Assets, FontData, FontResolver, Fonts,
};
pub use coordinator::{follow, follow_edit, follow_ordinary_edit, Limits, Regenerated, Remade};
pub(crate) use coordinator::{follow_moves, follow_sheet};
pub use index::{DependencyIndex, Touched};

/// A generator's stable id: never translated, never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GeneratorId(pub &'static str);

/// When a generator runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// When one of an instance's dependencies changes, in the same step as the change.
    Automatic,
    /// Only when an instance is asked for by key ([`follow`]'s `requested`); a changed dependency leaves it alone.
    Explicit,
}

/// Everything known about a generator before it runs.
#[derive(Clone, Copy, Debug)]
pub struct GeneratorDescriptor {
    pub id: GeneratorId,
    /// What the app calls what it makes (a translation key).
    pub name: &'static str,
    /// Position in the registry: strictly increasing along [`REGISTRY`]; breaks ties in the run order.
    pub order: u16,
    pub mode: Mode,
}

/// Where a generated set lives: among the drawing's shapes, or among the shapes of one Part's definition (in the Part's own
/// coordinates, so every instance of the Part shows it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SetScope {
    #[default]
    Drawing,
    Part(ObjectId),
}

impl SetScope {
    /// The shapes of this scope in `d`; `None` for a Part that is not there.
    pub fn loops(self, d: &ProjectData) -> Option<&[LoopData]> {
        match self {
            SetScope::Drawing => Some(&d.loops),
            SetScope::Part(id) => d.parts.iter().find(|p| p.id == id).map(|p| &p.loops[..]),
        }
    }

    /// The shape groups of this scope in `d`.
    pub fn groups(self, d: &ProjectData) -> Option<&[ShapeGroup]> {
        match self {
            SetScope::Drawing => Some(&d.groups),
            SetScope::Part(id) => d.parts.iter().find(|p| p.id == id).map(|p| &p.groups[..]),
        }
    }

    /// Every scope of `d`: the drawing, then each Part in order.
    pub fn all(d: &ProjectData) -> impl Iterator<Item = SetScope> + '_ {
        std::iter::once(SetScope::Drawing).chain(d.parts.iter().map(|p| SetScope::Part(p.id)))
    }
}

/// One set of shapes a generator made: the generator, where the set lives and the generator's own key for it (a finger cut's
/// id, a text group's id). Keys are the generator's within one scope: a Part may hold a set with the key of one in the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceKey {
    pub generator: GeneratorId,
    pub scope: SetScope,
    pub key: i64,
}

impl InstanceKey {
    /// The set `key` of `generator` in the drawing.
    pub const fn drawing(generator: GeneratorId, key: i64) -> Self {
        Self {
            generator,
            scope: SetScope::Drawing,
            key,
        }
    }
}

/// An explicit regeneration: the set, and new settings for it (`None`: its saved ones).
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub key: InstanceKey,
    pub params: Option<Values>,
}

impl From<InstanceKey> for Request {
    fn from(key: InstanceKey) -> Self {
        Self { key, params: None }
    }
}

/// Something in the project a generated set reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dependency {
    /// The thickness of the sheet it lies on (`sheets::Boards`); of the stock, when that is the only one.
    StockThickness,
    /// The stock's width and height.
    StockSize,
    /// One shape, by stable id. A shape another generated set made orders that set first.
    Shape(ObjectId),
    /// A shape group (`ShapeGroup`, by id): its settings, not its shapes.
    Group(i64),
    /// One operation's settings.
    Operation(OperationId),
}

/// One set of shapes a generator made, as it is in a project (in the scope the generator was asked about).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Instance {
    pub key: i64,
    /// What it reads; shapes and groups in its own scope (a dependency never crosses scopes).
    pub dependencies: Vec<Dependency>,
    /// The shapes it made, by stable id: the only shapes its plan may replace or remove.
    pub members: Vec<ObjectId>,
    /// The operations it owns (a box's outside cut): the only ones its plan may replace.
    pub owned_ops: Vec<OperationId>,
    /// Its shape group, where its settings are saved: the only group its plan may replace.
    pub group: Option<i64>,
    /// Whether it owns the project's relief (a relief from shapes): only then may its plan replace it. Drawing sets only.
    pub owns_relief: bool,
}

/// What a generator reads while it regenerates: the staged project (the edit, and what earlier generators made of it), the
/// scope of the set, the fonts it may use and whether to stop.
pub struct GeneratorContext<'a> {
    pub data: &'a ProjectData,
    pub scope: SetScope,
    /// How thick the sheet under the set is, mm ([`GeneratorContext::thickness`]).
    board: Option<f64>,
    assets: &'a dyn Assets,
    cancel: &'a AtomicBool,
}

impl<'a> GeneratorContext<'a> {
    /// A context for a drawing set with the process's fonts ([`Fonts`]).
    pub fn new(data: &'a ProjectData, cancel: &'a AtomicBool) -> Self {
        Self::scoped(data, SetScope::Drawing, &Fonts, cancel)
    }

    pub fn scoped(
        data: &'a ProjectData,
        scope: SetScope,
        assets: &'a dyn Assets,
        cancel: &'a AtomicBool,
    ) -> Self {
        Self {
            data,
            scope,
            board: (!crate::sheets::several(data)).then_some(data.stock.t),
            assets,
            cancel,
        }
    }

    /// The context for a set on a sheet `board` mm thick; `None`: on no sheet, or on sheets of different thickness.
    pub(crate) fn on_board(self, board: Option<f64>) -> Self {
        Self { board, ..self }
    }

    /// How thick the material the set is cut from is, mm: its sheet's. A set that is on no sheet, or on sheets of different
    /// thickness, keeps the thickness it was made for, `made_for`.
    pub fn thickness(&self, made_for: f64) -> f64 {
        self.board.unwrap_or(made_for)
    }

    /// The shapes of the set's scope (empty for a Part that is gone).
    pub fn loops(&self) -> &'a [LoopData] {
        self.scope.loops(self.data).unwrap_or(&[])
    }

    /// The shape groups of the set's scope.
    pub fn groups(&self) -> &'a [ShapeGroup] {
        self.scope.groups(self.data).unwrap_or(&[])
    }

    /// The fonts the generator may set text in.
    pub fn assets(&self) -> &'a dyn Assets {
        self.assets
    }

    /// True once the work was cancelled: a long regeneration checks it and returns [`RegenError::Cancelled`].
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// One change to a generated set's shapes.
#[derive(Clone, Debug, PartialEq)]
pub enum Member {
    /// The member with this shape's id becomes this shape: it keeps its id, so its tabs and order stay.
    Replace(LoopData),
    /// A new member, after the set's last one; a fresh id is allocated when the plan is applied. Its id, when not 0, is a
    /// handle the plan's group record may name it by (`RegenPlan::group`): the record is pointed at the fresh id.
    Add(LoopData),
    /// The member goes, with the manual tabs on it.
    Remove(ObjectId),
}

/// What a regeneration does: the members it changes (none: the set is up to date), the things it owns besides them that it
/// replaces ([`Instance`]), and what it found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegenPlan {
    pub members: Vec<Member>,
    /// Replacements of owned operations, matched by id.
    pub operations: Vec<Operation>,
    /// A replacement of the set's own group (its saved settings), matched by id.
    pub group: Option<ShapeGroup>,
    /// A replacement of the project's relief, when the set owns it.
    pub relief: Option<Relief>,
    /// Something the person should know: a reason the set was detached, say. The plan is applied all the same.
    pub notes: Vec<String>,
}

/// Why a set was not regenerated.
#[derive(Clone, Debug, PartialEq)]
pub enum RegenError {
    /// The settings do not fit what the set depends on now: the set keeps its shapes (a [`Finding`] says why) and the edit goes ahead.
    Unfit(String),
    /// The work was cancelled: nothing is applied.
    Cancelled,
    /// Something unexpected: the whole edit is refused.
    Failed(String),
}

/// What the person is told about one set after an edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub instance: InstanceKey,
    pub kind: FindingKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FindingKind {
    /// [`RegenError::Unfit`]: the set kept its shapes.
    Unfit(String),
    /// A note of the applied plan ([`RegenPlan::notes`]).
    Note(String),
}

impl Finding {
    pub fn message(&self) -> &str {
        match &self.kind {
            FindingKind::Unfit(m) | FindingKind::Note(m) => m,
        }
    }
}

/// Why the coordinator applied nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum CoordError {
    /// These sets depend on each other's shapes in a loop (sorted).
    Cycle(Vec<InstanceKey>),
    /// More sets, or more member changes, than [`Limits`] allows.
    Bounds(Bound),
    Cancelled,
    /// A generator failed ([`RegenError::Failed`]).
    Failed {
        instance: InstanceKey,
        reason: String,
    },
    /// A plan changes a shape that is not its set's member, names one twice or names no shape: never applied, so a
    /// generator cannot take over an outline (and its tabs and operations) that is not its own.
    Invalid {
        instance: InstanceKey,
        id: ObjectId,
    },
    /// A plan replaces an operation, a group or the relief its set does not own.
    NotOwned {
        instance: InstanceKey,
        what: Owned,
    },
    /// The settings of an explicit regeneration do not fit the generator's form, or the generator takes none.
    Params {
        instance: InstanceKey,
        reason: String,
    },
    /// A staged plan was made for another edit version than the document's now (`commands::regen::commit_plan`).
    Stale {
        planned: u64,
        now: u64,
    },
}

/// Something besides shapes a plan may only change when its set owns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owned {
    Operation(OperationId),
    Group(i64),
    Relief,
}

/// Which bound of [`Limits`] an edit went past.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Instances(usize),
    Members(usize),
}

impl std::fmt::Display for CoordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::i18n::{n_, tr, tr_f};
        let name = |i: &InstanceKey| {
            REGISTRY
                .iter()
                .find(|g| g.descriptor().id == i.generator)
                .map_or(i.generator.0, |g| tr(g.descriptor().name))
        };
        match self {
            CoordError::Cycle(keys) => {
                let names: BTreeSet<&str> = keys.iter().map(name).collect();
                let names: Vec<&str> = names.into_iter().collect();
                f.write_str(&tr_f(
                    "These generated shapes depend on each other in a loop: {names}. Nothing changed.",
                    &[("names", &names.join(", "))],
                ))
            }
            CoordError::Bounds(_) => f.write_str(tr(
                "This change would make too many generated shapes follow it at once. Nothing changed.",
            )),
            CoordError::Cancelled => f.write_str(tr("Cancelled: nothing changed.")),
            CoordError::Failed { instance, reason } => f.write_str(&tr_f(
                "{name} could not follow this change ({reason}). Nothing changed.",
                &[("name", &name(instance)), ("reason", reason)],
            )),
            CoordError::Invalid { instance, .. } => f.write_str(&tr_f(
                "{name} tried to change a shape it did not make. Nothing changed.",
                &[("name", &name(instance))],
            )),
            CoordError::NotOwned { instance, what } => {
                let msg = match what {
                    Owned::Operation(_) => n_(
                        "{name} tried to change an operation that is not its own. Nothing changed.",
                    ),
                    Owned::Group(_) => n_(
                        "{name} tried to change a group of shapes that is not its own. Nothing changed.",
                    ),
                    Owned::Relief => n_(
                        "{name} tried to change the relief, which is not its own. Nothing changed.",
                    ),
                };
                f.write_str(&tr_f(msg, &[("name", &name(instance))]))
            }
            CoordError::Params { instance, reason } => f.write_str(&tr_f(
                "These settings do not fit {name} ({reason}). Nothing changed.",
                &[("name", &name(instance)), ("reason", reason)],
            )),
            CoordError::Stale { .. } => f.write_str(tr(
                "The project changed while this was being worked out. Nothing changed: try again.",
            )),
        }
    }
}

/// A generator: what it made in a project, what that depends on, and how to make it again.
pub trait DynGenerator: Sync {
    fn descriptor(&self) -> &GeneratorDescriptor;
    /// Every set of shapes this generator made in `scope` of `d` (the drawing, or one Part's definition), with its
    /// dependencies, members and what else it owns. A generator that makes nothing in Parts returns none for them.
    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance>;
    /// The plan that brings set `key` (in `ctx.scope`) up to date with `ctx.data`. Pure: the same staged project and settings
    /// give the same plan. `params` is `None` for a run with the saved settings, or new settings (already checked against
    /// [`DynGenerator::form`]) that the plan also saves.
    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError>;
    /// The settings an explicit regeneration may carry; `None`: it takes none.
    fn form(&self) -> Option<&'static [FieldSpec]> {
        None
    }
    /// Why set `key` in `scope` no longer matches its inputs, found without regenerating it (`None`: up to date, or the
    /// generator cannot tell cheaply). For explicit generators, whose sets wait to be asked.
    fn stale(&self, d: &ProjectData, scope: SetScope, key: i64) -> Option<String> {
        let _ = (d, scope, key);
        None
    }
}

/// Every set of `registry` in `d` that says it is out of date ([`DynGenerator::stale`]), with why.
pub fn stale_sets(registry: &[&dyn DynGenerator], d: &ProjectData) -> Vec<(InstanceKey, String)> {
    let mut out = Vec::new();
    for g in registry {
        for scope in SetScope::all(d) {
            for i in g.instances(d, scope) {
                if let Some(why) = g.stale(d, scope, i.key) {
                    out.push((
                        InstanceKey {
                            generator: g.descriptor().id,
                            scope,
                            key: i.key,
                        },
                        why,
                    ));
                }
            }
        }
    }
    out
}

/// Whether a set of `d` reads something an ordinary edit may change (a shape, a group, an operation or the stock's size, and with
/// several sheets, unless `moves` is false, the thickness of the one it lies on), so an edit has to be staged for them (`commands`). A new thickness itself is
/// followed by the stock commands.
pub fn reads_edits(registry: &[&dyn DynGenerator], d: &ProjectData, moves: bool) -> bool {
    let index = DependencyIndex::build(registry, d);
    index.reads_edits() || (moves && index.reads_thickness() && crate::sheets::several(d))
}

/// The generators, in order (no runtime discovery).
pub static REGISTRY: &[&dyn DynGenerator] = &[
    &fingers::FINGERS,
    &boxes::BOXES,
    &text::TEXTS,
    &relief::RELIEFS,
    &fit_joints::FIT_JOINTS,
];

/// What is wrong with a registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    DuplicateId(GeneratorId),
    /// The order of this generator does not exceed the one before it.
    Order(GeneratorId),
}

/// Rejects duplicate ids and an order that does not increase along the list.
pub fn check_registry(registry: &[&dyn DynGenerator]) -> Result<(), RegistryError> {
    let mut ids = BTreeSet::new();
    let mut last: Option<u16> = None;
    for g in registry {
        let d = g.descriptor();
        if !ids.insert(d.id) {
            return Err(RegistryError::DuplicateId(d.id));
        }
        if last.is_some_and(|o| d.order <= o) {
            return Err(RegistryError::Order(d.id));
        }
        last = Some(d.order);
    }
    Ok(())
}
