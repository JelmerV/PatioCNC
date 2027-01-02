//! Which operations of a toolpath an edit has made out of date. The window keeps the last toolpath on screen while the new one is worked
//! out (so it does not blink off with every change); the operations listed here are drawn as "updating", the others are still exactly what
//! will be cut. Operations are named by their index in the project the toolpath was made from (`Move::op`).
//!
//! With several sheets each one has its own answer, because each has its own program: a part moved from sheet 1 to sheet 2 makes its
//! operations out of date there and leaves sheet 3 as it is.
use crate::model::{ProjectData, Units};
use crate::sheets::{self, Job};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// The operations out of date on each sheet of the project a toolpath was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stale(Vec<BTreeSet<usize>>);

impl Stale {
    /// Whether operation `op` is out of date on the sheet at `sheet` (its place in `sheets::all` of that project).
    pub fn has(&self, sheet: usize, op: usize) -> bool {
        self.0.get(sheet).is_some_and(|s| s.contains(&op))
    }

    /// The operations out of date on that sheet.
    pub fn on(&self, sheet: usize) -> BTreeSet<usize> {
        self.0.get(sheet).cloned().unwrap_or_default()
    }

    /// The operations out of date on any sheet.
    pub fn all(&self) -> BTreeSet<usize> {
        self.0.iter().flatten().copied().collect()
    }
}

/// The operations (indices into `made_from.ops`) whose cutting may differ in `now` on some sheet: [`by_sheet`] taken together.
pub fn stale_ops(made_from: &ProjectData, now: &ProjectData) -> BTreeSet<usize> {
    by_sheet(made_from, now).all()
}

/// The operations (indices into `made_from.ops`) whose cutting may differ in `now`, per sheet of `made_from`. On one sheet: everything,
/// when what all operations share changed (its stock, the job, the machine) or the sheet is gone; otherwise each operation whose
/// fingerprint ([`crate::toolpath::op_keys`]: its prepare and plan inputs, clamps included for a V-carve) or place in the order changed,
/// and every one that was removed. The fingerprints are made from the same resolved inputs the cache keys come from, so an operation is
/// never shown current after an edit that invalidates its cached prepare or plan (or the safety proof made with it).
///
/// With several sheets an operation that cuts nothing on a sheet, before and after, is never out of date there. A sheet's name, number
/// and place in the drawing are not in its toolpath.
pub fn by_sheet(made_from: &ProjectData, now: &ProjectData) -> Stale {
    let several = sheets::several(made_from) || sheets::several(now);
    let shared = made_from.job == now.job && made_from.machine == now.machine;
    let machine = crate::toolpath::input::machine_of(now);
    let after: Vec<_> = sheets::jobs(now).into_iter().map(as_cut).collect();
    let one = |was: Job| {
        let was = as_cut(was);
        let is = after.iter().find(|j| j.id == was.id);
        let Some(is) = is.filter(|is| {
            // a name is on the board, not in the program
            shared && sheets::unnamed(&was.data.stock) == sheets::unnamed(&is.data.stock)
        }) else {
            let cut = |k: &usize| !several || was.has(*k) || is.is_some_and(|is| is.has(*k));
            return (0..made_from.ops.len()).filter(cut).collect();
        };
        // each project is expanded and its operations resolved once (`toolpath::op_keys`), not once per operation
        let ka = crate::toolpath::op_keys(&was.data, &machine, Units::Metric);
        let kb = crate::toolpath::op_keys(&is.data, &machine, Units::Metric);
        let mut out = BTreeSet::new();
        for (k, o) in made_from.ops.iter().enumerate() {
            let j = now.ops.iter().position(|x| x.id == o.id);
            if several && !was.has(k) && !j.is_some_and(|j| is.has(j)) {
                continue;
            }
            if j != Some(k) || ka.get(k) != kb.get(k) {
                out.insert(k);
            }
        }
        out
    };
    Stale(sheets::jobs(made_from).into_iter().map(one).collect())
}

/// The job with its copies and placed Parts in it: the only sheet's is the project itself.
fn as_cut(mut job: Job) -> Job {
    if let Cow::Borrowed(d) = job.data {
        job.data = crate::expand::cutting(d);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    fn d() -> ProjectData {
        crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data
    }

    #[test]
    fn only_the_operations_an_edit_touches_are_out_of_date() {
        let a = d();
        assert!(stale_ops(&a, &a).is_empty());
        let mut b = a.clone();
        b.ops[1].p.depth += 1.0;
        assert_eq!(stale_ops(&a, &b), [1].into());
        let mut b = a.clone();
        let first = b
            .loops
            .iter()
            .position(|l| l.uses_operation(a.ops[0].id))
            .unwrap();
        shapes::translate(&mut b.loops[first], 3.0, 0.0);
        assert_eq!(
            stale_ops(&a, &b),
            [0].into(),
            "the shape of the first operation moved"
        );
        let mut b = a.clone();
        b.loops[first].name = "Pocket outline".into();
        b.loops[first].lock = true;
        assert!(
            stale_ops(&a, &b).is_empty(),
            "a name or a lock does not change what is cut"
        );
        let mut b = a.clone();
        b.loops[first].start = shapes::places::round(&b.loops[first], 0.5);
        assert_eq!(stale_ops(&a, &b), [0].into());
        let mut b = a.clone();
        b.stock.t += 1.0;
        assert_eq!(stale_ops(&a, &b), [0, 1].into(), "the stock is everyone's");
        let mut b = a.clone();
        b.ops.swap(0, 1);
        assert_eq!(stale_ops(&a, &b), [0, 1].into(), "the order changed");
        let mut b = a.clone();
        b.ops.remove(1);
        assert_eq!(
            stale_ops(&a, &b),
            [1].into(),
            "a removed operation's path goes"
        );
        let mut b = a.clone();
        let t = b.ops[0].p.tool.clone();
        b.tools.iter_mut().find(|x| x.id == t).unwrap().dia += 1.0;
        assert!(stale_ops(&a, &b).contains(&0));
    }

    #[test]
    fn live_array_edits_mark_only_affected_operations_stale() {
        let mut a = d();
        let first = a
            .loops
            .iter()
            .position(|l| l.uses_operation(a.ops[0].id))
            .unwrap();
        let g = crate::model::GridArray {
            cols: 2,
            rows: 1,
            sx: 5.0,
            sy: 5.0,
            ..Default::default()
        };
        crate::arrays::create(&mut a, &[first], g);
        assert!(stale_ops(&a, &a).is_empty());

        let mut b = a.clone();
        b.arrays[0].sx += 3.0;
        assert_eq!(
            stale_ops(&a, &b),
            [0].into(),
            "changing the live array spacing affects only op 0"
        );

        let cache = crate::toolpath::Cache::new();
        let out_a = crate::toolpath::generate_cached(
            &a,
            Units::Metric,
            &cache,
            &crate::toolpath::Cancel::never(),
        )
        .unwrap();
        let out_b_cached = crate::toolpath::generate_cached(
            &b,
            Units::Metric,
            &cache,
            &crate::toolpath::Cancel::never(),
        )
        .unwrap();
        let out_b_fresh = crate::toolpath::generate(&b, Units::Metric).unwrap();
        assert_ne!(out_a.gcode(), out_b_cached.gcode());
        assert_eq!(out_b_cached.gcode(), out_b_fresh.gcode());
    }
}
