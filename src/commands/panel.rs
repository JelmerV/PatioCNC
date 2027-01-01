//! The project panel's edits (Ext 2b-1). A card draws from the project as it is and returns what the person asked for as
//! an [`Intent`]; [`apply`] makes it. Nothing here takes a closure, and a frame in which nobody touched a control makes
//! no call at all.
//!
//! An intent that sets a value (a field being typed in, a number being dragged) is a typed batch on the entities it names.
//! One that restructures the project (remove an operation, convert a drawing to a Part) runs its project helper on the
//! document's working copy, like the other structural commands. A value joins the open gesture, so typing or dragging it is
//! one undo step; a button (add, remove, reorder, lock, hide) is a step of its own ([`Intent::is_gesture`]).

use crate::backdrop::Backdrop;
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::generators::Remade;
use crate::i18n::tr_f;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{Clamp, Layer, Operation, ProjectData, Relief, Stock};
use crate::multiop;
use crate::op_presets::Preset;
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes::{self, Membership};

use super::{outcome, update_operations, Outcome};

/// What a card of the project panel asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// The stock becomes this; finger joints follow a new thickness in the same step.
    Stock(Stock),
    /// The board of the sheet with this id becomes this (`commands::sheets::set_stock`).
    Sheet(ObjectId, Stock),
    /// The clamps the sheet with this id is cut with become these: its own, or those it shares with the other sheets.
    Clamps(ObjectId, Vec<Clamp>),
    /// The sheet with this id gets clamps of its own, which start as the shared ones, or shares them again.
    OwnClamps(ObjectId, bool),
    /// A new operation of this kind for the selection (Inlay adds its pair).
    AddOperation(Selection, OpKind),
    /// A new operation of this kind for everything on the layer, also what is drawn on it later.
    AddLayerOperation(LayerId, OpKind),
    /// The operation with this id becomes this value: its card's settings.
    Operation(Box<Operation>),
    /// One shared setting on several operations (the multi-operation card).
    Operations(Vec<OperationId>, multiop::Edit),
    /// The operation the panels show as current.
    ActivateOperation(OperationId),
    /// Drag an operation to a slot of the list (`shapes::reorder_operation`).
    ReorderOperation(OperationId, usize),
    /// Move an operation one place up (`-1`) or down (`1`).
    ShiftOperation(OperationId, i32),
    RemoveOperation(OperationId),
    /// Attach the selected shapes to an operation or detach them from it.
    UseShapes(Selection, OperationId, Membership),
    /// The manual tabs the Parts hold for an operation: cleared, then seeded with this many per shape.
    PartTabs(OperationId, Option<usize>),
    /// Put a preset's settings back on the operation linked to it.
    ReapplyPreset(OperationId, Box<Preset>),
    UnlinkPreset(OperationId),
    /// A new layer, which becomes the one new shapes go on.
    AddLayer,
    /// The layer with this id becomes this value: its name, colour, lock and eye.
    Layer(Layer),
    /// The layer new shapes go on.
    ActivateLayer(LayerId),
    /// Hide (or show) objects of the object list.
    Hidden(Vec<ObjectId>, bool),
    /// Lock (or unlock) objects of the object list.
    Locked(Vec<ObjectId>, bool),
    /// Leave Part instances out of the cut (or cut them again).
    Skip(Vec<ObjectId>, bool),
    /// Name the object made of these shapes.
    Name(Vec<ObjectId>, String),
    RenamePart(ObjectId, String),
    /// The backdrop picture becomes this (its place, size, opacity, lock and eye).
    Backdrop(Backdrop),
    /// The 3D model or picture becomes this (its place and size).
    Relief(Relief),
}

impl Intent {
    /// Whether the intent is one frame of a value being typed or dragged (a field of a card), which joins the frames before
    /// it into one undo step. The others are a button or a drop: one step each.
    pub fn is_gesture(&self) -> bool {
        match self {
            Intent::Stock(_)
            | Intent::Sheet(..)
            | Intent::Clamps(..)
            | Intent::Operation(_)
            | Intent::Operations(..)
            | Intent::Layer(_)
            | Intent::Name(..)
            | Intent::RenamePart(..)
            | Intent::Backdrop(_)
            | Intent::Relief(_) => true,
            Intent::OwnClamps(..)
            | Intent::AddOperation(..)
            | Intent::AddLayerOperation(..)
            | Intent::ActivateOperation(_)
            | Intent::ReorderOperation(..)
            | Intent::ShiftOperation(..)
            | Intent::RemoveOperation(_)
            | Intent::UseShapes(..)
            | Intent::PartTabs(..)
            | Intent::ReapplyPreset(..)
            | Intent::UnlinkPreset(_)
            | Intent::AddLayer
            | Intent::ActivateLayer(_)
            | Intent::Hidden(..)
            | Intent::Locked(..)
            | Intent::Skip(..) => false,
        }
    }
}

/// What an intent has to tell the person.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// The finger joints (or other generated shapes) do not fit the new stock, or could not follow it at all: the sentence
    /// that says so.
    Fingers(String),
    /// Why the sheet stays as it was.
    Sheet(String),
    /// One of several sheets has another board now.
    Reboard(super::sheets::Reboard),
    /// The new operation reuses geometry other operations cut; they keep their links.
    GeometryReused,
}

/// Whether `id` names a layer: the first one always exists.
fn layer_exists(d: &ProjectData, id: LayerId) -> bool {
    id == LayerId::FIRST || d.layers.iter().any(|l| l.id == id)
}

/// The reference repairs of an edit (`shapes::repair_refs`) for one operation whose settings became `o` (from `cur`):
/// its manual tabs stay on shapes it cuts and it cuts only layers that exist. Only what the card changed is looked at.
fn settle(d: &ProjectData, cur: &Operation, o: &mut Operation) {
    if o.p.tab_pts != cur.p.tab_pts {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.retain(|t| {
                t.s.is_real()
                    && d.loops
                        .iter()
                        .any(|l| l.id == t.s && l.uses_operation(o.id))
            });
        }
    }
    if o.p.layers != cur.p.layers {
        o.p.layers.retain(|id| layer_exists(d, *id));
    }
}

impl Intent {
    /// Makes the intent on a detached project, with the project helper that decides it; the reference repairs of an
    /// edit are the caller's. This is what [`apply`] runs on the working copy for an intent it has no typed batch for,
    /// and what the typed batches are tested against.
    pub fn apply_to(&self, d: &mut ProjectData) -> Option<Note> {
        self.making(d).0
    }

    /// [`Intent::apply_to`], with what was made again, for `Document::remaking`.
    fn making(&self, d: &mut ProjectData) -> (Option<Note>, Remade) {
        match self {
            Intent::Stock(s) => Self::reboard(d, ObjectId::NONE, s),
            Intent::Sheet(id, s) => Self::reboard(d, *id, s),
            _ => (self.carry_out(d), Remade::default()),
        }
    }

    fn carry_out(&self, d: &mut ProjectData) -> Option<Note> {
        match self {
            // (`making`)
            Intent::Stock(_) | Intent::Sheet(..) => {}
            Intent::Clamps(id, v) => {
                let own = (d.sheets.iter_mut()).find(|s| id.is_real() && s.id == *id);
                match own {
                    Some(s) if s.clamps.is_some() => s.clamps = Some(v.clone()),
                    None if id.is_real() => {}
                    _ => d.clamps = v.clone(),
                }
            }
            Intent::OwnClamps(id, own) => {
                let shared = d.clamps.clone();
                let sheet = (d.sheets.iter_mut()).find(|s| id.is_real() && s.id == *id);
                if let Some(s) = sheet.filter(|s| s.clamps.is_some() != *own) {
                    s.clamps = own.then_some(shared);
                }
            }
            Intent::AddOperation(sel, kind) => {
                if shapes::tool_missing(d, *kind).is_some() {
                    return None;
                }
                let had = d.ops.len();
                let from = shapes::add_operation(d, sel, *kind);
                for o in d.ops.iter_mut().skip(had) {
                    crate::flute::unflipped(&mut o.p);
                }
                return from
                    .is_some_and(|f| !f.is_empty())
                    .then_some(Note::GeometryReused);
            }
            Intent::Operation(o) => {
                if let Some(x) = d.ops.iter_mut().find(|x| x.id == o.id) {
                    *x = (**o).clone();
                }
            }
            Intent::Operations(ids, e) => {
                multiop::apply(d, ids, e);
            }
            Intent::ActivateOperation(id) => {
                if d.ops.iter().any(|o| o.id == *id) {
                    d.act = Some(*id);
                }
            }
            Intent::ReorderOperation(id, slot) => {
                shapes::reorder_operation(d, *id, *slot);
            }
            Intent::ShiftOperation(id, by) => {
                if let Some(i) = d.ops.iter().position(|o| o.id == *id) {
                    let j = i as i64 + i64::from(*by);
                    if j >= 0 && (j as usize) < d.ops.len() {
                        d.ops.swap(i, j as usize);
                    }
                }
            }
            Intent::RemoveOperation(id) => {
                shapes::remove_operation(d, *id);
            }
            Intent::UseShapes(sel, id, how) => {
                shapes::edit_operation_shapes(d, sel, *id, *how);
            }
            Intent::PartTabs(id, seed) => {
                crate::parts::clear_part_tabs(d, *id);
                if let Some(n) = seed {
                    crate::parts::seed_part_tabs(d, *id, *n);
                }
            }
            Intent::ReapplyPreset(id, preset) => {
                preset.reapply(d, *id);
            }
            Intent::UnlinkPreset(id) => {
                if let Some(o) = d.ops.iter_mut().find(|o| o.id == *id) {
                    o.p.preset = None;
                }
            }
            Intent::AddLayer => {
                let n = d.layers.len().max(1) + 1;
                d.active_layer = d.add_layer(&tr_f("Layer {n}", &[("n", &n)]));
            }
            Intent::Layer(l) => {
                // the first layer is not stored until something about it is set
                if d.all_layers().iter().any(|x| x.id == l.id && x != l) {
                    if let Some(x) = d.layer_mut(l.id) {
                        *x = l.clone();
                    }
                }
            }
            Intent::ActivateLayer(id) => {
                if layer_exists(d, *id) {
                    d.active_layer = *id;
                }
            }
            Intent::AddLayerOperation(layer, kind) => {
                crate::objects::add_layer_operation(d, *layer, *kind);
            }
            Intent::Hidden(ids, hidden) => {
                crate::objects::set_hidden(d, ids, *hidden);
            }
            Intent::Locked(ids, locked) => {
                crate::objects::set_locked(d, ids, *locked);
            }
            Intent::Skip(ids, skip) => {
                crate::parts::set_skip(d, &ids.iter().copied().collect(), *skip);
            }
            Intent::Name(ids, name) => {
                crate::objects::set_name(d, ids, name);
            }
            Intent::RenamePart(id, name) => {
                crate::objects::rename_part(d, *id, name);
            }
            Intent::Backdrop(b) => {
                if d.backdrop.is_some() {
                    d.backdrop = Some(b.clone());
                }
            }
            Intent::Relief(r) => {
                if d.relief.is_some() {
                    d.relief = Some(r.clone());
                }
            }
        }
        None
    }

    fn reboard(d: &mut ProjectData, id: ObjectId, stock: &Stock) -> (Option<Note>, Remade) {
        let several = !d.sheets.is_empty();
        let (done, remade) = match super::sheets::restock(d, id, stock.clone()) {
            Ok((done, remade)) => (Ok(done), remade),
            Err(e) => (Err(e), Remade::default()),
        };
        let note = match done {
            // what is made for its thickness could not follow, so it stays as it was
            Ok(done) if several && crate::sheets::or_first(d, id).stock.t != stock.t => {
                done.note.map(Note::Sheet)
            }
            Ok(done) if several => Some(Note::Reboard(done)),
            Ok(done) => done.note.map(Note::Fingers),
            Err(e) => Some(Note::Sheet(e.to_string())),
        };
        (note, remade)
    }

    /// The typed batch that makes the intent on `d`, with its note, for the intents that have one: those that set a value
    /// on entities they name. Empty when the project already is as asked. `None`: the intent restructures the project and
    /// its helper decides ([`Intent::apply_to`]).
    pub fn changes(&self, d: &ProjectData) -> Option<(Vec<Change>, Option<Note>)> {
        let one = |differs: bool, change: Change| if differs { vec![change] } else { vec![] };
        let batch = match self {
            // a new thickness refits the finger joints, and other sheets may have to make room or take the new Z zero: the helper decides
            Intent::Stock(s)
                if *s != d.stock && (!d.sheets.is_empty() || crate::sheets::keep_size(d)) =>
            {
                return None
            }
            Intent::Stock(s) if (s.t - d.stock.t).abs() > 1e-12 => return None,
            Intent::Stock(s) => one(*s != d.stock, Change::SetStock(s.clone())),
            Intent::Sheet(id, s) => {
                let k = crate::sheets::index_of(d, *id);
                let same = k.is_some_and(|k| *crate::sheets::all(d)[k].stock == *s);
                if same {
                    vec![]
                } else {
                    // the other sheets may have to make room
                    return None;
                }
            }
            Intent::Clamps(id, v) => super::sheets::clamp_changes(d, *id, v.clone()),
            Intent::AddOperation(sel, kind) => {
                if shapes::tool_missing(d, *kind).is_some() {
                    return Some((vec![], None));
                }
                let (changes, _, from) = super::add_operation_changes(d, sel, *kind)?;
                let note = (!from.is_empty()).then_some(Note::GeometryReused);
                return Some((changes, note));
            }
            Intent::Operation(o) => match d.ops.iter().find(|x| x.id == o.id) {
                Some(cur) => {
                    let mut v = (**o).clone();
                    settle(d, cur, &mut v);
                    one(
                        v != *cur,
                        Change::Operation(Box::new(ListEdit::Replace { id: v.id, value: v })),
                    )
                }
                None => vec![],
            },
            Intent::Operations(ids, e) => {
                let ctx = crate::settings::FieldContext { tools: &d.tools };
                update_operations(d, |o| {
                    if ids.contains(&o.id) {
                        // a value an operation refuses leaves it as it was
                        let _ = e.apply(&mut o.p, &ctx);
                    }
                })
            }
            Intent::ActivateOperation(id) => one(
                d.ops.iter().any(|o| o.id == *id) && d.act != Some(*id),
                Change::SetActiveOperation(Some(*id)),
            ),
            Intent::UnlinkPreset(id) => update_operations(d, |o| {
                if o.id == *id {
                    o.p.preset = None;
                }
            }),
            Intent::Layer(l) => match d.layers.iter().find(|x| x.id == l.id) {
                Some(x) => one(
                    x != l,
                    Change::Layer(ListEdit::Replace {
                        id: l.id,
                        value: l.clone(),
                    }),
                ),
                None => one(
                    d.all_layers().iter().any(|x| x.id == l.id && x != l),
                    Change::Layer(ListEdit::Insert {
                        at: 0,
                        value: l.clone(),
                    }),
                ),
            },
            Intent::ActivateLayer(id) => one(
                layer_exists(d, *id) && d.active_layer != *id,
                Change::SetActiveLayer(*id),
            ),
            Intent::Backdrop(b) => one(
                d.backdrop.as_ref().is_some_and(|x| x != b),
                Change::SetBackdrop(Some(b.clone())),
            ),
            Intent::Relief(r) => one(
                d.relief.as_ref().is_some_and(|x| x != r),
                Change::SetRelief(Some(r.clone())),
            ),
            Intent::OwnClamps(..)
            | Intent::ReorderOperation(..)
            | Intent::ShiftOperation(..)
            | Intent::RemoveOperation(_)
            | Intent::UseShapes(..)
            | Intent::PartTabs(..)
            | Intent::ReapplyPreset(..)
            | Intent::AddLayer
            | Intent::AddLayerOperation(..)
            | Intent::Hidden(..)
            | Intent::Locked(..)
            | Intent::Skip(..)
            | Intent::Name(..)
            | Intent::RenamePart(..) => return None,
        };
        Some((batch, None))
    }
}

/// Makes one intent of the project panel. A value being typed or dragged ([`Intent::is_gesture`]) is a frame of the open
/// gesture (opening one when none is), closed by [`Document::end_continuous`] when the pointer is up and no field has the
/// keyboard: one undo step for the value. A button's intent is a step of its own: it closes the open gesture first, so a
/// value typed just before the click (the field loses the focus in the same frame) is undone apart from it.
pub fn apply(doc: &mut Document, intent: &Intent) -> Result<Outcome<Option<Note>>, EditError> {
    let gesture = intent.is_gesture();
    if !gesture {
        // unless it asks for what is there already: that must not close a gesture
        if matches!(intent.changes(doc.data()), Some((ref c, _)) if c.is_empty()) {
            return Ok(outcome(doc, None, crate::document::Changed::default()));
        }
        doc.end_continuous();
    }
    match intent.changes(doc.data()) {
        Some((changes, note)) => {
            let changed = if gesture {
                doc.apply_continuous(None, changes)?
            } else if changes.is_empty() {
                // asking for what is there must not close a gesture either
                crate::document::Changed::default()
            } else {
                doc.apply(None, changes)?
            };
            Ok(outcome(doc, note, changed))
        }
        None => super::on_working_copy(doc, None, gesture, |d| intent.making(d)),
    }
}
