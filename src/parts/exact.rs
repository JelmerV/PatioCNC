//! Start points and manual tabs of shapes that become a Part, kept where they are to the last bit.
//!
//! Both are measured again on the placed shape (`shape_world`, `tab_on`), which can move them by a rounding error of some 1e-14 mm.
//! That is enough to change the program: a start in the middle of an edge with an odd length in 1/1000 mm lies halfway between two
//! numbers the program can hold, and the error decides which one it writes. So the values stored in the Part are the ones nearest to
//! the true ones that come out right when placed.
use super::{shape_world, tab_on, to_world};
use crate::model::{LoopData, PartDef, PartInstance};
use crate::shapes;

/// How many steps of rounding error the search goes to each side: for a start (one number), and for a tab (two).
const START_STEPS: i32 = 256;
const TAB_STEPS: i32 = 12;

/// `0, 1, -1, 2, -2, …` up to `n` steps to each side.
fn around(n: i32) -> impl Iterator<Item = f64> + Clone {
    std::iter::once(0.0).chain((1..=n).flat_map(|k| [f64::from(k), -f64::from(k)]))
}

/// Moves the start points and tabs of `part`, just made, by rounding errors until `inst` places them on `starts` (by shape) and
/// `tabs` (each a point and the direction of the outline there; none for a tab that is on no outline).
/// One for which there is no such value keeps the one it has, and the answer is false. That is common: with the Part's origin 64 mm or
/// more from a shape's points the numbers are too coarse to reach every place (150 of 400 random groups with starts and tabs).
pub(super) fn settle(
    inst: &PartInstance,
    part: &mut PartDef,
    starts: &[Option<[f64; 2]>],
    tabs: &[Option<([f64; 2], [f64; 2])>],
) -> bool {
    let mut all = true;
    for (l, want) in part.loops.iter_mut().zip(starts) {
        if let (Some(f), Some(want)) = (l.start, want) {
            let placed = shape_world(inst, l);
            let lands = |f: f64| {
                let p = shapes::point_at_fraction(l, f).map(|p| to_world(inst, p))?;
                let (f, _) = shapes::fraction_at(&placed, p)?;
                shapes::point_at_fraction(&placed, f)
            };
            let found = around(START_STEPS)
                .map(|k| f + k * f64::EPSILON / 4.0)
                .find(|f| lands(*f) == Some(*want));
            all &= found.is_some();
            l.start = found.or(l.start);
        }
    }
    let shape = |id| part.loops.iter().find(|l: &&LoopData| l.id == id);
    for (t, want) in part.tabs.iter_mut().zip(tabs) {
        let (Some(want), Some(placed)) = (want, shape(t.s).map(|l| shape_world(inst, l))) else {
            continue;
        };
        // a step the size of the error at this place
        let step = f64::EPSILON * (inst.x.abs().max(inst.y.abs()) + 1.0) / 4.0;
        let from = *t;
        let found = around(TAB_STEPS)
            .flat_map(|j| around(TAB_STEPS).map(move |k| (j, k)))
            .map(|(j, k)| {
                let mut t = from;
                t.x += j * step;
                t.y += k * step;
                t
            })
            .find(|t| {
                tab_on(inst, t, &placed)
                    .and_then(|a| shapes::tab_resolve(std::slice::from_ref(&placed), t.op, &a))
                    == Some(*want)
            });
        all &= found.is_some();
        *t = found.unwrap_or(from);
    }
    all
}
