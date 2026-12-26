//! What the operations of a job leave out, said of the whole program: the drill points that no Drill cuts, and holding tabs that a loose
//! part would need. After generation, so that it cannot change what is cut.
use super::note::{Note, NoteCode};
use super::strategy::{points_skipped_note, tabs_skipped_note};
use crate::checks::needs_tabs;
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::shapes::is_point;

/// Settles the notes about what is left out over the whole program `data` (expanded, `expand::cutting`), whose operations can also be in
/// other files than the notes are of.
pub(crate) fn settle_left_out(notes: &mut Vec<Note>, data: &ProjectData) {
    count_points_left_out(notes, data);
    judge_tabs_left_out(notes, data);
}

/// Warns of holding tabs that are left out only where something comes loose without them.
fn judge_tabs_left_out(notes: &mut [Note], data: &ProjectData) {
    for x in (notes.iter_mut()).filter(|x| x.code == NoteCode::TabsSkipped) {
        let Some(k) = x.op.filter(|k| *k < data.ops.len()) else {
            continue;
        };
        let value = |name| {
            let context = x.context();
            context
                .values
                .iter()
                .find(|v| v.name == name)
                .map(|v| v.value)
        };
        let (Some(height), Some(depth)) = (value("height"), value("depth")) else {
            continue;
        };
        let through = depth >= data.stock.t - 0.01;
        let new = tabs_skipped_note(k, height, depth, through, needs_tabs(data, k));
        (x.level, x.text) = (new.level, new.text);
    }
}

/// Counts the drill points of the notes [`NoteCode::PointsSkipped`]: a point that a Drill cuts is not left out. A Flute knows its flipped
/// paths by their place among its shapes, points included.
fn count_points_left_out(notes: &mut Vec<Note>, data: &ProjectData) {
    let drills: Vec<_> = (data.ops.iter())
        .filter(|o| o.p.kind == OpKind::Drill)
        .collect();
    notes.retain_mut(|x| {
        let op = x.op.filter(|_| x.code == NoteCode::PointsSkipped);
        let Some((k, o)) = op.and_then(|k| Some((k, data.ops.get(k)?))) else {
            return true;
        };
        let left = |l: &&LoopData| {
            is_point(l) && l.uses_operation(o.id) && !drills.iter().any(|d| l.uses_operation(d.id))
        };
        let n = data.loops.iter().filter(left).count();
        let new = points_skipped_note(k, &format!("Op {}: ", k + 1), n);
        x.text = new.text;
        if let (Some(c), Some(new)) = (x.ctx.as_deref_mut(), new.ctx) {
            c.values = new.values;
        }
        n > 0
    });
}
