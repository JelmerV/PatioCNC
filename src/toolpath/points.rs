//! The drill points that the operations of a job leave out.
use super::note::{Note, NoteCode};
use super::strategy::points_skipped_note;
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::shapes::is_point;

/// Counts the drill points of the notes [`NoteCode::PointsSkipped`] over the whole program `data` (expanded, `expand::cutting`): a point
/// that a Drill cuts is not left out, also when that Drill is in another file. After generation, so that it cannot change what is cut:
/// a Flute knows its flipped paths by their place among its shapes, points included.
pub(crate) fn count_points_left_out(notes: &mut Vec<Note>, data: &ProjectData) {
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
