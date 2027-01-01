//! One ordinary project per sheet, and its programs.
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use super::{all, layout, names, several, Places};
use crate::i18n::{tr, tr_n};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData, Units};
use crate::opkind::OpKind;
use crate::shapes;
use crate::toolpath::{self, Cache, Cancel, GenError, NoteCode, Output};

/// What is cut from one sheet, as a project of its own.
#[derive(Debug, Clone)]
pub struct Job<'a> {
    /// The sheet's place in `sheets::all`.
    pub index: usize,
    /// Its id, `ObjectId::NONE` for the first.
    pub id: ObjectId,
    /// One sheet at (0, 0) with its clamps and only what lies on it, moved to its corner. Every operation is there under its own number.
    pub data: Cow<'a, ProjectData>,
    /// What of the project lies on no sheet, so that no job has it.
    pub beside: Beside,
}

/// What has an operation and is not cut, because it lies on none of several sheets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Beside {
    /// How many shapes.
    pub shapes: usize,
    /// The operations (their places in the list) that carve the relief, when it is what lies there.
    pub carving: Vec<usize>,
    /// Those operations carve a picture, not a 3D model.
    picture: bool,
}

impl Beside {
    /// The relief alone, when it lies on no sheet and something is to carve it.
    pub(crate) fn relief(d: &ProjectData) -> Self {
        let there = || layout::relief_box(d).is_some_and(|b| Places::new(d).of(b).is_none());
        if !several(d) || !there() {
            return Self::default();
        }
        let reads = |k: &usize| reads_relief(d.ops[*k].p.kind);
        let carving: Vec<usize> = (0..d.ops.len()).filter(reads).collect();
        Self {
            shapes: 0,
            picture: carving.iter().all(|k| d.ops[*k].p.kind.is_photo()),
            carving,
        }
    }

    /// How many things there are: the shapes, and one for the relief.
    pub fn count(&self) -> usize {
        self.shapes + usize::from(!self.carving.is_empty())
    }

    /// Says that they are not cut. `None` when there is nothing.
    pub(crate) fn text(&self) -> Option<String> {
        let shapes = (self.shapes > 0).then(|| beside_text(self.shapes));
        let relief = (!self.carving.is_empty()).then(|| relief_text(self.picture).to_owned());
        let said: Vec<String> = shapes.into_iter().chain(relief).collect();
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// Says that `n` shapes are not cut because they lie on none of the sheets.
pub(crate) fn beside_text(n: usize) -> String {
    tr_n(
        n as u64,
        "{n} shape with an operation lies beside the sheets, so it is not cut.",
        "{n} shapes with an operation lie beside the sheets, so they are not cut.",
    )
}

fn relief_text(picture: bool) -> &'static str {
    match picture {
        true => tr("The picture lies on no sheet, so it is not carved."),
        false => tr("The relief lies on no sheet, so it is not carved."),
    }
}

/// That the relief, or the picture when only photo carves use it, is not carved, because it lies on none of several sheets.
pub fn relief_not_carved(d: &ProjectData) -> &'static str {
    let mut on = (d.ops.iter().map(|o| o.p.kind)).filter(|k| reads_relief(*k));
    relief_text(on.next().is_some_and(OpKind::is_photo) && on.all(OpKind::is_photo))
}

/// The box round the relief, mm, when it lies on none of several sheets and an operation is to carve it.
pub fn relief_beside(d: &ProjectData) -> Option<[f64; 4]> {
    let there = !Beside::relief(d).carving.is_empty();
    layout::relief_box(d).filter(|_| there)
}

/// A sheet that nothing is cut from: the project with that one board, its clamps, and no shapes. `None` when it has no such sheet.
pub fn bare(d: &ProjectData, id: ObjectId) -> Option<ProjectData> {
    let sheets = all(d);
    let sheet = sheets.iter().find(|s| s.id == id)?;
    Some(ProjectData {
        stock: sheet.stock.clone(),
        clamps: sheet.clamps.to_vec(),
        loops: vec![],
        parts: vec![],
        instances: vec![],
        groups: vec![],
        sheets: vec![],
        relief: None,
        backdrop: None,
        ..d.clone()
    })
}

pub(super) fn reads_relief(kind: OpKind) -> bool {
    matches!(kind, OpKind::Relief | OpKind::Photo)
}

/// Whether operation `k` of a job as it is cut has a shape, or the relief it carves.
pub(crate) fn cuts_with(d: &ProjectData, k: usize) -> bool {
    d.ops.get(k).is_some_and(|o| {
        if reads_relief(o.p.kind) {
            d.relief.is_some()
        } else {
            d.loops.iter().any(|l| l.uses_operation(o.id))
        }
    })
}

impl Job<'_> {
    /// Whether operation `k` (its place in the list) has anything on this sheet.
    pub fn has(&self, k: usize) -> bool {
        cuts_with(&self.data, k)
    }

    /// Whether anything is cut from this sheet. One without has no program.
    pub fn cuts(&self) -> bool {
        (0..self.data.ops.len()).any(|k| self.has(k))
    }
}

/// The project as one job per sheet, in order. With one sheet that is the project itself, unchanged. With several, array copies and
/// linked group copies are placed first and then each shape goes to the sheet it lies on ([`Places::of`]); one that lies on none is in
/// no job.
pub fn jobs(data: &ProjectData) -> Vec<Job<'_>> {
    if !several(data) {
        return vec![Job {
            index: 0,
            id: ObjectId::NONE,
            data: Cow::Borrowed(data),
            beside: Beside::default(),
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
    for o in &mut base.ops {
        o.p.sheet = None;
    }
    let relief = base.relief.take();
    let relief_on = relief.as_ref().and_then(|r| {
        let (w, h) = r.size();
        places.of([r.x, r.y, r.x + w, r.y + h])
    });
    let mut on: Vec<Vec<LoopData>> = vec![vec![]; sheets.len()];
    let mut beside = Beside::relief(data);
    for l in std::mem::take(&mut base.loops) {
        match shapes::bbox(&l).map(|b| places.of(b)) {
            Some(Some(k)) => on[k].push(l),
            Some(None) => {
                beside.shapes += usize::from(base.ops.iter().any(|o| l.uses_operation(o.id)));
            }
            None => {}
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
            own_operations(&mut d, relief_gone);
            Job {
                index,
                id: sheet.id,
                data: Cow::Owned(d),
                beside: beside.clone(),
            }
        })
        .collect()
}

/// Leaves the job `d` only what is about its own sheet. Without the project's relief, which is elsewhere, a relief operation has nothing
/// to do here, and the shapes linked to it are not cut by it anywhere. A shape with only such operations is not in the job. Manual
/// tabs and flipped paths go with their shapes.
fn own_operations(d: &mut ProjectData, relief_gone: bool) {
    let idle: HashSet<OperationId> = (d.ops.iter())
        .filter(|o| relief_gone && reads_relief(o.p.kind))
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
        if relief_gone && reads_relief(o.p.kind) {
            // it would refuse the program for want of a model; as this kind, with no shapes, it does nothing
            o.p.kind = OpKind::Online;
            o.p.pause = None;
        }
    }
}

/// The program of one sheet.
#[derive(Debug, Clone)]
pub struct SheetOutput {
    /// The sheet's place in `sheets::all`.
    pub index: usize,
    /// Its id, `ObjectId::NONE` for the first.
    pub id: ObjectId,
    /// What the program was made from: a one-sheet project in the sheet's own coordinates, every operation under its own number.
    pub data: Arc<ProjectData>,
    pub out: Output,
}

/// The checks that need the whole project, before anything of it is cut.
pub(crate) fn check_cutting(data: &ProjectData) -> Result<(), GenError> {
    // an inlay on a repeated Part or live array has no one placement: refused before anything is expanded
    toolpath::inlays_placed_once(data)?;
    shapes::linked::check_cutting(data).map_err(|e| GenError::failed(NoteCode::LinkedShape, e))
}

/// [`jobs`] as they are generated: expanded, and after the checks that need the whole project, because a feature and what it is made
/// from can lie on different sheets, so each job alone no longer shows them.
pub fn prepare(data: &ProjectData) -> Result<Vec<Job<'_>>, GenError> {
    check_cutting(data)?;
    let mut jobs = jobs(data);
    if let [only] = jobs.as_mut_slice() {
        only.data = crate::expand::cutting(data);
        if only.data.groups.iter().any(|g| g.linked.is_some()) {
            for g in &mut only.data.to_mut().groups {
                g.linked = None;
            }
        }
    }
    Ok(jobs)
}

/// Puts in a job's first program what of the project is in none of its programs.
pub(crate) fn say_beside(out: &mut Output, beside: &Beside) {
    if let Some(said) = beside.text() {
        let note = toolpath::Note::warning(format!("⚠ {said}"));
        out.notes.insert(0, note.code(NoteCode::BesideSheets));
    }
}

/// The program of `jobs[k]`, so the caller chooses which sheet comes first. `None` for a sheet with nothing to cut, unless it is the only
/// one: then the generator says why there is no program. "No shapes" is left out for an operation that cuts on another sheet, and said
/// with the first program for one that cuts on none. The first program also says what lies on no sheet ([`say_beside`]).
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
    let first = jobs.iter().position(Job::cuts) == Some(k);
    generate_one(jobs, job, first, units, cache, cancel)
}

/// [`generate_job`] of `job`. `first`: its program says what no other one does.
fn generate_one(
    jobs: &[Job<'_>],
    job: &Job<'_>,
    first: bool,
    units: Units,
    cache: &Cache,
    cancel: &Cancel,
) -> Result<Option<SheetOutput>, GenError> {
    let alone = jobs.len() == 1;
    if !alone && !job.cuts() {
        return Ok(None);
    }
    let made = toolpath::generate_cached(&job.data, units, cache, cancel);
    let mut out = made.map_err(|e| match e {
        GenError::Failed(mut n) if !alone && n.code == NoteCode::NoToolpath => {
            n.text = format!(
                "{}: {}",
                names::with_number(job.index, &job.data.stock.name),
                n.text
            );
            GenError::Failed(n)
        }
        e => e,
    })?;
    if !alone {
        out.notes.retain(|n| {
            let Some(op) = n.op.filter(|_| n.code == NoteCode::NoShapes) else {
                return true;
            };
            let relief_beside = job.beside.carving.contains(&op);
            job.has(op) || (first && !relief_beside && !jobs.iter().any(|j| j.has(op)))
        });
        if first {
            say_beside(&mut out, &job.beside);
        }
        names::name_program(&mut out.lines, job.index, &job.data.stock.name);
    }
    // the summary reads the whole program again: it looks at the cancellation as it goes
    let stop = || cancel.is_cancelled();
    if !crate::summary::add_header_until(&mut out, &job.data, units, &stop) {
        return Err(GenError::Cancelled);
    }
    Ok(Some(SheetOutput {
        index: job.index,
        id: job.id,
        data: Arc::new(job.data.as_ref().clone()),
        out,
    }))
}

/// Every sheet's program, in sheet order; a sheet with nothing to cut is left out. There is always one: a project that cuts nothing is an
/// error.
pub fn generate(data: &ProjectData, units: Units) -> Result<Vec<SheetOutput>, String> {
    generate_cached(data, units, &Cache::new(), &Cancel::never()).map_err(|e| e.to_string())
}

/// An error when nothing is cut from any of several sheets.
pub(crate) fn some_cut(jobs: &[&Job<'_>]) -> Result<(), GenError> {
    if jobs.len() < 2 || jobs.iter().any(|j| j.cuts()) {
        return Ok(());
    }
    let mut why = tr("No toolpath: no shape with an operation lies on a sheet.").to_owned();
    if let Some(j) = jobs.first().filter(|j| !j.beside.carving.is_empty()) {
        why = format!("{why} {}", relief_text(j.beside.picture));
    }
    Err(GenError::failed(NoteCode::NoToolpath, why))
}

/// The program of sheet `k` alone (its place in `sheets::all`), as [`generate`] makes it; `None` when nothing is cut from it. Its notes
/// always say what lies on no sheet and which operations cut nothing, because no other program is there to say it.
pub fn generate_sheet(
    data: &ProjectData,
    k: usize,
    units: Units,
) -> Result<Option<SheetOutput>, String> {
    let made = prepare(data).and_then(|jobs| match jobs.get(k) {
        Some(job) => generate_one(&jobs, job, true, units, &Cache::new(), &Cancel::never()),
        None => Ok(None),
    });
    made.map_err(|e| e.to_string())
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
    some_cut(&jobs.iter().collect::<Vec<_>>())?;
    let mut out = Vec::new();
    for k in 0..jobs.len() {
        out.extend(generate_job(&jobs, k, units, cache, cancel)?);
    }
    Ok(out)
}
