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

/// Gives every operation the replacements `swaps` (old tool id, new tool id), which are in `tools`: one step. Returns how many operations
/// changed.
pub fn replace_tools(
    doc: &mut Document,
    swaps: &[(String, String)],
    tools: &[Tool],
) -> Result<Outcome<usize>, EditError> {
    let changes = update_operations(doc.data(), |o| {
        crate::toolswap::replace(&mut o.p, swaps, tools);
    });
    let n = changes.len();
    let o = commit(doc, Some(tr("Replace tools")), changes, false)?;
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

/// The stock becomes `stock` on `d`, and the generated shapes that read it follow (`crate::generators`: finger joints cut
/// again for a new thickness; the plug pieces keep their Z zero with the main one), in the same working copy, so one undo puts the stock and the shapes back together. Returns a
/// note when a set does not fit the new stock (it keeps its shapes). When the generators refuse the change as a whole, the
/// stock stays as it was and the note says why: nothing changes. Only the thickness is followed: no registered generator
/// reads the stock's size, and the stock card sets a new size directly (`panel::Intent::changes`); a generator that reads
/// it needs both to follow it. With the note come the shapes that are not made any more, for `Document::taking_copies`.
pub(super) fn stock_following(
    d: &mut crate::model::ProjectData,
    stock: crate::model::Stock,
) -> (Option<String>, Vec<(ObjectId, ObjectId)>) {
    use crate::generators::{follow, Dependency, Limits, Touched, REGISTRY};
    let old = std::mem::replace(&mut d.stock, stock);
    let mut touched = Vec::new();
    if (d.stock.t - old.t).abs() > 1e-12 {
        touched.push(Dependency::StockThickness);
    }
    let never = std::sync::atomic::AtomicBool::new(false);
    match follow(
        REGISTRY,
        d,
        &Touched::of(touched),
        &[],
        &never,
        Limits::default(),
    ) {
        Ok(done) => {
            crate::pieces::follow_z_zero(d, &old);
            (done.note(), done.taken())
        }
        Err(e) => {
            d.stock = old;
            (Some(e.to_string()), vec![])
        }
    }
}

/// The stock becomes `stock`, as one step or (`continuous`) a frame of the open gesture; finger joints follow a new
/// thickness in the same step. Returns a note when the fingers do not fit it.
pub fn set_stock(
    doc: &mut Document,
    stock: crate::model::Stock,
    continuous: bool,
) -> Result<Outcome<Option<String>>, EditError> {
    let f = |d: &mut crate::model::ProjectData| stock_following(d, stock);
    super::on_working_copy(doc, None, continuous, f)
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

/// An inlay needs both halves. Direct the user to the existing paired command.
pub fn duplicate_operation_why(kind: crate::opkind::OpKind) -> Option<&'static str> {
    use crate::opkind::OpKind;
    matches!(kind, OpKind::Inlay | OpKind::Plug).then(|| {
        tr("Add an inlay: a pocket operation and a matching plug operation (a mirrored copy of the selection beside it)")
    })
}

/// Copy just the operation, directly after its source. Its parameters already include layer
/// links and manual tabs on top-level outlines. Explicit memberships and Part-local tabs are
/// stored on the geometry side, so add the new id there without materialising layer links.
fn duplicate_changes(
    d: &crate::model::ProjectData,
    source: OperationId,
) -> Option<(OperationId, Vec<Change>)> {
    use crate::document::edit::ListEdit;
    use crate::model::PartTabPt;

    let at = d.ops.iter().position(|o| o.id == source)?;
    let op = &d.ops[at];
    if duplicate_operation_why(op.p.kind).is_some() {
        return None;
    }
    let highest = d.ops.iter().map(|o| o.id.get()).max()?;
    let counter = d.oid.max(highest).max(0).checked_add(1)?;
    let id = OperationId::allocated(counter);
    let mut copy = op.clone();
    copy.id = id;
    let mut changes = vec![
        Change::Operation(Box::new(ListEdit::Insert {
            at: at + 1,
            value: copy,
        })),
        Change::SetOpCounter(counter),
    ];
    let members = d
        .loops
        .iter()
        .filter(|l| l.uses_operation(source))
        .map(|l| l.id)
        .collect();
    changes.extend(super::update_shapes(d, &members, |l| {
        l.add_operation(id);
    }));
    for part in &d.parts {
        if !part.loops.iter().any(|l| l.uses_operation(source))
            && !part.tabs.iter().any(|t| t.op == source)
        {
            continue;
        }
        let mut value = part.clone();
        for l in value.loops.iter_mut().filter(|l| l.uses_operation(source)) {
            l.add_operation(id);
        }
        value.tabs.extend(
            part.tabs
                .iter()
                .filter(|t| t.op == source)
                .map(|t| PartTabPt { op: id, ..*t }),
        );
        changes.push(Change::Part(ListEdit::Replace { id: part.id, value }));
    }
    changes.push(Change::SetActiveOperation(Some(id)));
    Some((id, changes))
}

/// Duplicate an operation as a single undo step. Missing operations, exhausted ids and
/// individual halves of an inlay leave both the project and its history unchanged.
pub fn duplicate_operation(
    doc: &mut Document,
    source: OperationId,
) -> Result<Outcome<Option<OperationId>>, EditError> {
    let Some((id, changes)) = duplicate_changes(doc.data(), source) else {
        return Ok(super::outcome(
            doc,
            None,
            crate::document::Changed::default(),
        ));
    };
    doc.end_continuous();
    let result = commit(doc, Some(tr("Duplicate")), changes, false)?;
    Ok(super::outcome(doc, Some(id), result.changed))
}

#[cfg(test)]
mod tests;
