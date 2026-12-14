//! Project-level commands (Ext 2b-1, 2b-2): the machine and cutter choices, operation presets, layers, notes and the inlay
//! pair. Each makes one step; the machine copy and cutter reassignment are typed changes of their own fields.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::{commit, run, update_operations, Outcome};
use crate::document::edit::{Change, EditError};
use crate::document::Document;
use crate::i18n::tr;
use crate::ids::{LayerId, OperationId};
use crate::model::Machine;
use crate::model::Tool;

/// The machine chosen for this project: its copy goes into the project, with its safe height (File → Machines).
pub fn set_machine(doc: &mut Document, m: &Machine) -> Result<Outcome<()>, EditError> {
    let d = doc.data();
    let c = crate::machines::project_copy(m);
    let mut changes = Vec::new();
    if let Some(s) = c.safe {
        if d.job.safe != s {
            let mut job = d.job.clone();
            job.safe = s;
            changes.push(Change::SetJob(job));
        }
    }
    if d.machine.as_ref() != Some(&c) {
        changes.push(Change::SetMachine(Box::new(Some(c))));
    }
    commit(doc, None, changes, false)
}

/// The machine `m`, keeping the post of `keep` (the project's own copy): the person chose to keep the project's post.
pub fn set_machine_keeping_post(
    doc: &mut Document,
    m: &Machine,
    keep: &Machine,
) -> Result<Outcome<()>, EditError> {
    let mut c = m.clone();
    c.post = keep.post.clone();
    c.post_props = keep.post_props.clone();
    c.post_package = keep.post_package.clone();
    set_machine(doc, &c)
}

/// Operations whose cutter is not in `tools` move to its first one; returns how many moved.
pub fn reassign_missing_tools(
    doc: &mut Document,
    tools: &[Tool],
) -> Result<Outcome<usize>, EditError> {
    let changes = update_operations(doc.data(), |o| {
        crate::toollib::reassign_missing(std::slice::from_mut(o), tools);
    });
    let n = changes.len();
    let o = commit(doc, None, changes, false)?;
    Ok(Outcome {
        value: n,
        changed: o.changed,
        revision: o.revision,
    })
}

/// Adds an operation from preset `p` for the selection; returns it.
pub fn apply_preset(
    doc: &mut Document,
    p: &crate::op_presets::Preset,
    sel: &Selection,
) -> Result<Outcome<Option<OperationId>>, EditError> {
    run(doc, None, |d| p.apply(d, sel))
}

/// Moves the objects `ids` to layer `target`; true when one moved.
pub fn move_to_layer(
    doc: &mut Document,
    ids: &[ObjectId],
    target: LayerId,
) -> Result<Outcome<bool>, EditError> {
    run(doc, Some(tr("Move to layer")), |d| {
        crate::objects::move_to_layer(d, ids, target)
    })
}

/// Deletes layer `id`; its objects go to another layer (`objects::delete_layer`).
pub fn delete_layer(doc: &mut Document, id: LayerId) -> Result<Outcome<bool>, EditError> {
    run(doc, Some(tr("Delete layer")), |d| {
        crate::objects::delete_layer(d, id)
    })
}

/// One frame of typing in the notes field: joins the open gesture, so a whole editing session is one step.
pub fn set_notes(doc: &mut Document, notes: String) -> Result<Outcome<()>, EditError> {
    let changes = if doc.data().notes != notes {
        vec![Change::SetNotes(notes)]
    } else {
        vec![]
    };
    commit(doc, Some(tr("Notes")), changes, true)
}

/// Adds the inlay pair (pocket and plug) for the selection.
pub fn add_inlay(doc: &mut Document, sel: &Selection) -> Result<Outcome<()>, EditError> {
    run(doc, None, |d| {
        crate::shapes::add_inlay(d, sel);
    })
}

/// Refits finger joints when `f` changed the stock thickness, in the same working copy: one undo puts the thickness and
/// the fingers back together (2b-3).
fn with_refit<R>(
    d: &mut crate::model::ProjectData,
    f: impl FnOnce(&mut crate::model::ProjectData) -> R,
) -> (R, Option<String>) {
    let t0 = d.stock.t;
    let r = f(d);
    let msg = if (d.stock.t - t0).abs() > 1e-12 {
        super::generate::refit_fingers(d, d.stock.t)
    } else {
        None
    };
    (r, msg)
}

/// The stock becomes `stock`, as one step or (`continuous`) a frame of the open gesture; finger joints follow a new
/// thickness in the same step. Returns a note when the fingers do not fit it.
pub fn set_stock(
    doc: &mut Document,
    stock: crate::model::Stock,
    continuous: bool,
) -> Result<Outcome<Option<String>>, EditError> {
    let f = |d: &mut crate::model::ProjectData| with_refit(d, |d| d.stock = stock).1;
    if continuous {
        super::run_continuous(doc, None, f)
    } else {
        run(doc, None, f)
    }
}

/// One frame of the project panel's cards (stock, clamps, operations, objects, imports): `f` draws them over a working
/// copy, and what they changed joins the open gesture (a field being typed in, a number being dragged), so one editing
/// session is one step. A new stock thickness refits finger joints in the same step; the note comes back with `f`'s value.
pub fn panel_frame<R>(
    doc: &mut Document,
    f: impl FnOnce(&mut crate::model::ProjectData) -> R,
) -> Result<Outcome<(R, Option<String>)>, EditError> {
    super::run_continuous(doc, None, |d| with_refit(d, f))
}

/// Links operation `id` to preset `name` (the preset was just saved from it).
pub fn link_preset(
    doc: &mut Document,
    id: OperationId,
    name: String,
) -> Result<Outcome<()>, EditError> {
    super::edit_operation(doc, None, id, false, |o| o.p.preset = Some(name.clone()))
}

/// Puts the plug of inlay `pocket`/`plug` on piece `pc` (`shapes::put_plug_on_piece`).
pub fn put_plug_on_piece(
    doc: &mut Document,
    pocket: OperationId,
    plug: OperationId,
    pc: Option<crate::model::PlugPiece>,
) -> Result<Outcome<()>, EditError> {
    run(doc, None, |d| {
        crate::shapes::put_plug_on_piece(d, pocket, plug, pc);
    })
}
