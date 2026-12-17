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
//! order, then key: the order is deterministic) and refuses a cycle before anything runs. It regenerates each against the
//! staged project, which then includes what the earlier ones made, within [`Limits`], and either applies every plan or, on
//! cancellation, a cycle, a broken plan or a bound, none (the staged project is put back as it was). An instance that does
//! not fit keeps its shapes and says why ([`Finding`]). The application commands (`commands::regen`) stage the edit on a
//! working copy and commit the originating edit together with what followed as one undo step; undo and redo replay those
//! recorded changes and never run a generator. `Document` knows no generator.
//!
//! [`REGISTRY`] is the explicit ordered list of generators (no runtime discovery); [`check_registry`] rejects duplicate ids
//! and an order that does not increase. [`Mode::Explicit`] generators run only when asked for by key, never because a
//! dependency changed.
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};

mod coordinator;
pub mod fingers;
mod index;
#[cfg(test)]
pub(crate) mod testgen;
#[cfg(test)]
mod tests;

pub use coordinator::{follow, follow_edit, Limits, Regenerated};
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

/// One set of shapes a generator made: the generator and its own key for the set (a finger cut's id, a text group's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceKey {
    pub generator: GeneratorId,
    pub key: i64,
}

/// Something in the project a generated set reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dependency {
    /// The stock's thickness (`Stock::t`).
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

/// One set of shapes a generator made, as it is in a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub key: i64,
    pub dependencies: Vec<Dependency>,
    /// The shapes it made, by stable id: the only shapes its plan may replace or remove.
    pub members: Vec<ObjectId>,
}

/// What a generator reads while it regenerates: the staged project (the edit, and what earlier generators made of it) and
/// whether to stop.
pub struct GeneratorContext<'a> {
    pub data: &'a ProjectData,
    cancel: &'a AtomicBool,
}

impl<'a> GeneratorContext<'a> {
    pub fn new(data: &'a ProjectData, cancel: &'a AtomicBool) -> Self {
        Self { data, cancel }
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
    /// A new member, after the set's last one; its id is ignored and a fresh one allocated when the plan is applied.
    Add(LoopData),
    /// The member goes, with the manual tabs on it.
    Remove(ObjectId),
}

/// What a regeneration does: the members it changes (none: the set is up to date) and what it found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegenPlan {
    pub members: Vec<Member>,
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
    /// A staged plan was made for another edit version than the document's now (`commands::regen::commit_plan`).
    Stale {
        planned: u64,
        now: u64,
    },
}

/// Which bound of [`Limits`] an edit went past.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Instances(usize),
    Members(usize),
}

impl std::fmt::Display for CoordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::i18n::{tr, tr_f};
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
            CoordError::Stale { .. } => f.write_str(tr(
                "The project changed while this was being worked out. Nothing changed: try again.",
            )),
        }
    }
}

/// A generator: what it made in a project, what that depends on, and how to make it again.
pub trait DynGenerator: Sync {
    fn descriptor(&self) -> &GeneratorDescriptor;
    /// Every set of shapes this generator made in `d`, with its dependencies and members.
    fn instances(&self, d: &ProjectData) -> Vec<Instance>;
    /// The plan that brings set `key` up to date with `ctx.data`. Pure: the same staged project gives the same plan.
    fn regenerate(&self, ctx: &GeneratorContext, key: i64) -> Result<RegenPlan, RegenError>;
}

/// The generators, in order (no runtime discovery).
pub static REGISTRY: &[&dyn DynGenerator] = &[&fingers::FINGERS];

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
