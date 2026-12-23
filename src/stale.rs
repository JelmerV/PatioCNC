//! Which operations of a toolpath an edit has made out of date. The window keeps the last toolpath on screen while the new one is worked
//! out (so it does not blink off with every change); the operations listed here are drawn as "updating", the others are still exactly what
//! will be cut. Operations are named by their index in the project the toolpath was made from (`Move::op`).
use crate::model::{ProjectData, Units};
use std::collections::BTreeSet;

/// The operations (indices into `made_from.ops`) whose cutting may differ in `now`. Everything, when what all operations share changed
/// (a sheet, job, machine); otherwise each operation whose fingerprint ([`crate::toolpath::op_keys`]: its prepare and plan inputs,
/// clamps included for a V-carve) or place in the order changed, and every one that was removed. The fingerprints are made from the
/// same resolved inputs the cache keys come from, so an operation is never shown current after an edit that invalidates its cached
/// prepare or plan (or the safety proof made with it).
pub fn stale_ops(made_from: &ProjectData, now: &ProjectData) -> BTreeSet<usize> {
    let all = || (0..made_from.ops.len()).collect();
    // a name is on the board, not in the program
    if !crate::sheets::same_boards(made_from, now)
        || made_from.job != now.job
        || made_from.machine != now.machine
    {
        return all();
    }
    let machine = crate::toolpath::input::machine_of(now);
    // each project is expanded and its operations resolved once (`toolpath::op_keys`), not once per operation
    let ka = crate::toolpath::op_keys(made_from, &machine, Units::Metric);
    let kb = crate::toolpath::op_keys(now, &machine, Units::Metric);
    let mut out = BTreeSet::new();
    for (k, o) in made_from.ops.iter().enumerate() {
        let Some((j, _)) = now.ops.iter().enumerate().find(|(_, x)| x.id == o.id) else {
            out.insert(k);
            continue;
        };
        if j != k {
            out.insert(k);
            continue;
        }
        if ka.get(k) != kb.get(j) {
            out.insert(k);
        }
    }
    out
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
        b.loops[first].start = Some(0.5);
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
