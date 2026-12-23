//! One ordinary project per sheet, and its programs.
use std::borrow::Cow;
use std::collections::HashSet;

use super::{all, several, Places};
use crate::i18n::tr;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData, Units};
use crate::opkind::OpKind;
use crate::pieces::{self, PartOutput};
use crate::shapes;
use crate::toolpath::{Cache, Cancel, GenError, NoteCode};

/// What is cut from one sheet, as a project of its own.
#[derive(Debug, Clone)]
pub struct Job<'a> {
    /// The sheet's place in `sheets::all`.
    pub index: usize,
    /// Its id, `ObjectId::NONE` for the first.
    pub id: ObjectId,
    /// One sheet at (0, 0) with its clamps and only what lies on it, moved to its corner. Every operation is there under its own number.
    pub data: Cow<'a, ProjectData>,
}

fn reads_relief(kind: OpKind) -> bool {
    matches!(kind, OpKind::Relief | OpKind::Photo)
}

impl Job<'_> {
    /// Whether operation `k` (its place in the list) has anything on this sheet.
    fn has(&self, k: usize) -> bool {
        let d = self.data.as_ref();
        d.ops.get(k).is_some_and(|o| {
            if reads_relief(o.p.kind) {
                d.relief.is_some()
            } else {
                d.loops.iter().any(|l| l.uses_operation(o.id))
            }
        })
    }

    /// Whether anything is cut from this sheet or a blank that goes with it. One without has no program.
    pub fn cuts(&self) -> bool {
        (0..self.data.ops.len()).any(|k| self.has(k))
    }

    /// Whether anything is cut from the sheet itself: a plug's own blank has a program of its own.
    fn cuts_board(&self) -> bool {
        (self.data.ops.iter().enumerate()).any(|(k, o)| !pieces::is_piece_op(o) && self.has(k))
    }
}

/// The project as one job per sheet, in order. With one sheet that is the project itself, unchanged. With several, array copies and
/// linked group copies are placed first and then each shape goes to the sheet it lies on ([`Places::of`]); one that lies on none is in
/// no job.
///
/// A plug with a blank of its own is not on a sheet yet (step MS2 of the plan): the blanks go with sheet 1, whose job
/// `pieces::split` splits further, and on another sheet such a plug operation has nothing.
pub fn jobs(data: &ProjectData) -> Vec<Job<'_>> {
    if !several(data) {
        return vec![Job {
            index: 0,
            id: ObjectId::NONE,
            data: Cow::Borrowed(data),
        }];
    }
    let places = Places::new(data);
    let sheets = all(data);
    let mut base = crate::expand::cutting(data).into_owned();
    base.sheets.clear();
    base.backdrop = None;
    for g in &mut base.groups {
        g.linked = None;
        g.generated = None;
    }
    let relief = base.relief.take();
    let relief_on = relief.as_ref().and_then(|r| {
        let (w, h) = r.size();
        places.of([r.x, r.y, r.x + w, r.y + h])
    });
    let blanks: HashSet<OperationId> = (base.ops.iter())
        .filter(|o| pieces::is_piece_op(o))
        .map(|o| o.id)
        .collect();
    let mut on: Vec<Vec<LoopData>> = vec![vec![]; sheets.len()];
    for l in std::mem::take(&mut base.loops) {
        let home = shapes::bbox(&l).and_then(|b| places.of(b));
        if home != Some(0) && l.ops.iter().any(|o| blanks.contains(o)) {
            let mut plug = l.clone();
            plug.ops.retain(|o| blanks.contains(o));
            on[0].push(plug);
        }
        if let Some(k) = home {
            on[k].push(l);
        }
    }
    (sheets.iter().zip(on).enumerate())
        .map(|(index, (sheet, loops))| {
            let mut d = base.clone();
            d.stock = sheet.stock.clone();
            d.clamps = sheet.clamps.to_vec();
            d.loops = loops;
            if index > 0 {
                for l in &mut d.loops {
                    shapes::translate(l, -sheet.x, -sheet.y);
                }
            }
            if relief_on == Some(index) {
                d.relief = relief.clone().map(|mut r| {
                    r.x -= sheet.x;
                    r.y -= sheet.y;
                    r
                });
            }
            let relief_gone = relief.is_some() && d.relief.is_none();
            own_operations(&mut d, index == 0, relief_gone);
            Job {
                index,
                id: sheet.id,
                data: Cow::Owned(d),
            }
        })
        .collect()
}

/// Leaves the job `d` only what is about its own sheet. Without the project's relief, which is elsewhere, a relief operation has nothing
/// to do here, and the shapes linked to it are not cut by it anywhere; neither has a plug whose blank goes with sheet 1. A shape
/// with only such operations is not in the job. Manual tabs and flipped paths go with their shapes.
fn own_operations(d: &mut ProjectData, first: bool, relief_gone: bool) {
    let idle: HashSet<OperationId> = (d.ops.iter())
        .filter(|o| (!first && pieces::is_piece_op(o)) || (relief_gone && reads_relief(o.p.kind)))
        .map(|o| o.id)
        .collect();
    d.loops.retain_mut(|l| {
        let had = !l.ops.is_empty();
        l.ops.retain(|o| !idle.contains(o));
        !(had && l.ops.is_empty())
    });
    let mut own: HashSet<(ObjectId, OperationId)> = HashSet::new();
    for l in &d.loops {
        own.extend(l.ops.iter().map(|&o| (l.id, o)));
    }
    for o in &mut d.ops {
        if let Some(tabs) = &mut o.p.tab_pts {
            tabs.retain(|t| own.contains(&(t.s, o.id)));
        }
        if let Some(f) = &mut o.p.flute {
            f.flip.retain(|s| own.contains(&(*s, o.id)));
            // their places among the operation's shapes are worked out again for this job when it is cut (`flute::project`)
            f.turned.clear();
        }
        if !first {
            o.p.piece = None;
        }
        if relief_gone && reads_relief(o.p.kind) {
            // it would refuse the program for want of a model; as this kind, with no shapes, it does nothing
            o.p.kind = OpKind::Online;
            o.p.pause = None;
        }
    }
}

/// The programs of one sheet: its own, when it cuts anything, and on sheet 1 one per blank.
#[derive(Debug, Clone)]
pub struct SheetOutput {
    /// The sheet's place in `sheets::all`.
    pub index: usize,
    /// Its id, `ObjectId::NONE` for the first.
    pub id: ObjectId,
    pub parts: Vec<PartOutput>,
}

/// [`jobs`], after the checks that need the whole project: a feature and what it is made from can lie on different sheets, so each
/// job alone no longer shows them.
pub fn prepare(data: &ProjectData) -> Result<Vec<Job<'_>>, GenError> {
    if several(data) {
        if let Some(e) = crate::parts::inlay_conflicts(data).into_iter().next() {
            return Err(GenError::failed(NoteCode::InlayPlacement, e));
        }
        shapes::linked::check_cutting(data)
            .map_err(|e| GenError::failed(NoteCode::LinkedShape, e))?;
    }
    Ok(jobs(data))
}

/// The programs of `jobs[k]`, so the caller chooses which sheet comes first. `None` for a sheet with nothing to cut. "No shapes" is
/// left out for an operation that cuts on another sheet, and said with the first program for one that cuts on none.
pub fn generate_job(
    jobs: &[Job<'_>],
    k: usize,
    units: Units,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Option<SheetOutput>, GenError> {
    let Some(job) = jobs.get(k) else {
        return Ok(None);
    };
    let alone = jobs.len() == 1;
    if !alone && !job.cuts() {
        return Ok(None);
    }
    let board = alone || job.cuts_board();
    let mut parts = pieces::generate_some(&job.data, units, cache, cancel, board)?;
    if !alone {
        let first = jobs.iter().position(Job::cuts_board) == Some(k);
        for p in &mut parts {
            p.out.notes.retain(|n| {
                let Some(op) = n.op.filter(|_| n.code == NoteCode::NoShapes) else {
                    return true;
                };
                job.has(op) || (first && !jobs.iter().any(|j| j.has(op)))
            });
        }
    }
    Ok(Some(SheetOutput {
        index: job.index,
        id: job.id,
        parts,
    }))
}

/// Every sheet's programs, in sheet order; a sheet with nothing to cut is left out. With one sheet, `pieces::generate_parts`.
pub fn generate(data: &ProjectData, units: Units) -> Result<Vec<SheetOutput>, String> {
    generate_cached(data, units, &Cache::new(), &Cancel::never()).map_err(|e| e.to_string())
}

/// [`generate`] with `cache` and `cancel` passed on to every sheet. The cache goes by content, so moving a sheet with everything on it
/// prepares nothing again.
pub fn generate_cached(
    data: &ProjectData,
    units: Units,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Vec<SheetOutput>, GenError> {
    let jobs = prepare(data)?;
    if jobs.len() > 1 && !jobs.iter().any(Job::cuts) {
        return Err(GenError::failed(
            NoteCode::NoToolpath,
            tr("No toolpath: no shape with an operation lies on a sheet."),
        ));
    }
    let mut out = Vec::new();
    for k in 0..jobs.len() {
        out.extend(generate_job(&jobs, k, units, cache, cancel)?);
    }
    Ok(out)
}
