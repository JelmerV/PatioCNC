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

/// Chooses the first of `ids` that tool setting `s` of operation `id` can use ([`tool_fits`](crate::opkind::edit::tool_fits));
/// `false`, with nothing changed, when there is none.
pub fn choose_tool(
    doc: &mut Document,
    id: OperationId,
    s: crate::opkind::Setting,
    ids: &[String],
) -> Result<Outcome<bool>, EditError> {
    use crate::opkind::edit;
    let tools = doc.data().tools.clone();
    let mut chosen = false;
    let changes = update_operations(doc.data(), |o| {
        if o.id != id {
            return;
        }
        let mut made = ids.iter().filter_map(|i| tools.iter().find(|t| t.id == *i));
        if let Some(t) = made.find(|t| edit::tool_fits(&o.p, s, t, &tools)) {
            let ctx = crate::settings::FieldContext { tools: &tools };
            let tool = crate::settings::FieldValue::Tool(Some(t.id.clone()));
            chosen = edit::set(&mut o.p, s, tool, &ctx).is_ok();
        }
    });
    let o = commit(doc, None, changes, false)?;
    Ok(Outcome {
        value: chosen,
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

/// The stock becomes `stock`, as one step or (`continuous`) a frame of the open gesture; finger joints follow a new
/// thickness in the same step, and other sheets make room for a larger one. Returns a note when the fingers do not fit it, or why
/// the stock stays as it is.
pub fn set_stock(
    doc: &mut Document,
    stock: crate::model::Stock,
    continuous: bool,
) -> Result<Outcome<Option<String>>, EditError> {
    let f = |d: &mut crate::model::ProjectData| crate::sheets::set_first_stock(d, stock);
    if continuous {
        super::run_continuous(doc, None, f)
    } else {
        run(doc, None, f)
    }
}

/// Links operation `id` to preset `name` (the preset was just saved from it).
pub fn link_preset(
    doc: &mut Document,
    id: OperationId,
    name: String,
) -> Result<Outcome<()>, EditError> {
    super::edit_operation(doc, None, id, false, |o| o.p.preset = Some(name.clone()))
}

/// Puts the plug of inlay `pocket`/`plug` beside its pocket or on a sheet (`shapes::put_plug_on_sheet`).
pub fn put_plug_on_sheet(
    doc: &mut Document,
    pocket: OperationId,
    plug: OperationId,
    place: &crate::sheets::PlugPlace,
) -> Result<Outcome<()>, EditError> {
    let o = run(doc, None, |d| {
        crate::shapes::put_plug_on_sheet(d, pocket, plug, place)
    })?;
    Ok(Outcome {
        value: o.value.map_err(EditError::Sheets)?,
        changed: o.changed,
        revision: o.revision,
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
