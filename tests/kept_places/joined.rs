//! The judge of an edit that runs outlines into each other, as reliefs of shapes that overlap do: the shapes go, and new ones have
//! what lay on the stretches that are left. Worked out from the outlines alone.
use super::judge::{Fault, What, Wrong, CHANGED};
use super::seen::{far, Seen, P};
use patiocnc_core::ids::OperationId;

/// Nearer than this (mm) to a new outline a place was surely on what is left: that is a polyline of it on whole 1/1000 mm.
const ON_IT: f64 = 0.02;
/// And it is there when it is no farther than this from where it was: right beside what was cut away it goes to the end of the rest.
const NEAR: f64 = 2.0 * CHANGED;

/// The faults of the new shapes `new` in the place of the shapes `gone`. `said`: the edit said something.
pub fn joined(gone: &[&Seen], new: &[&Seen], said: bool) -> Vec<Fault> {
    let mut bad = vec![];
    let mut fault = |what, wrong, p: P, of: &Seen| {
        let text = format!("{:?} joined: at {p:.3?}", of.shape);
        let made = None;
        bad.push(Fault {
            what,
            wrong,
            made,
            text,
        });
    };
    let mut judge = |what,
                     of: &Seen,
                     p: P,
                     takes: &dyn Fn(&Seen) -> bool,
                     has: &dyn Fn(&Seen) -> Option<f64>| {
        let here = |a: &&&Seen| a.line.on(p).1 < ON_IT && takes(a);
        let there = new
            .iter()
            .filter_map(|a| has(a))
            .fold(f64::INFINITY, f64::min);
        match new.iter().any(|a| here(&a)) {
            _ if there < NEAR => {}
            true => fault(what, Wrong::Lost, p, of),
            false if !said => fault(what, Wrong::Silent, p, of),
            false => {}
        }
    };
    for b in gone {
        for (op, p) in &b.tabs {
            let has = |a: &Seen| -> Option<f64> {
                let own = a.tabs.iter().filter(|t| t.0 == *op);
                own.map(|t| far(t.1, *p)).min_by(f64::total_cmp)
            };
            judge(What::Tab, b, *p, &|a| a.linked.contains(op), &has);
        }
        if let Some(p) = b.start {
            // (of two starts on one shape only one stays, and that is said)
            let has = |a: &Seen| {
                let there = |q: &P| far(p, *q) < NEAR || said && a.line.on(p).1 < ON_IT;
                a.start.filter(there).map(|_| 0.0)
            };
            judge(What::Start, b, p, &|_| true, &has);
        }
    }
    let of = |op: Option<OperationId>, p: P| {
        gone.iter().any(|b| match op {
            Some(op) => b.tabs.iter().any(|t| t.0 == op && far(t.1, p) < NEAR),
            None => b.start.is_some_and(|q| far(p, q) < NEAR),
        })
    };
    for a in new {
        for (_, p) in a.tabs.iter().filter(|t| !of(Some(t.0), t.1)) {
            fault(What::Tab, Wrong::Extra, *p, a);
        }
        if let Some(p) = a.start.filter(|p| !of(None, *p)) {
            fault(What::Start, Wrong::Extra, p, a);
        }
    }
    bad
}
