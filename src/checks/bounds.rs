//! What does not fit: shapes beyond their stock, stock beyond the machine, and a safe height that is not above the stock.
use super::{Finding, Kind};
use crate::i18n::tr_f;
use crate::model::{ProjectData, Stock};
use crate::shapes::S;
use crate::sheets;

/// The shapes that reach beyond the stock (indices into `loops`): the generator's own test, which leaves out the shapes that only
/// surface operations use (they may run off the stock on purpose). With several sheets a shape is held to the one it lies on (one on
/// none: [`shapes_beside_sheets`]). Positions are in µm, as the loops store them.
pub fn shapes_outside_stock(d: &ProjectData) -> Vec<usize> {
    shapes_outside_stock_on(d, None)
}

/// [`shapes_outside_stock`] of one sheet (its place in `sheets::all`); `None`: of all.
pub fn shapes_outside_stock_on(d: &ProjectData, sheet: Option<usize>) -> Vec<usize> {
    (beyond_their_sheet(d).into_iter())
        .filter(|(_, on)| sheet.is_none_or(|k| k == *on))
        .map(|(i, _)| i)
        .collect()
}

/// [`shapes_outside_stock`], each with the sheet it is held to (its place in `sheets::all`).
pub(super) fn beyond_their_sheet(d: &ProjectData) -> Vec<(usize, usize)> {
    let rects: Vec<[f64; 4]> = (sheets::all(d).iter())
        .map(|s| s.rect().map(|v| v * S))
        .collect();
    let places = sheets::Places::new(d);
    let surfacing: Vec<_> = d.ops.iter().filter(|o| o.p.surf).map(|o| o.id).collect();
    let beyond = |l: &crate::model::LoopData, [x0, y0, x1, y1]: [f64; 4]| {
        l.pts.chunks_exact(2).any(|p| {
            let (x, y) = (p[0] as f64, p[1] as f64);
            x < x0 || y < y0 || x > x1 || y > y1
        })
    };
    d.loops
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            // a shape without an operation, or of one that is gone, is held to its sheet
            if !l.ops.is_empty() && l.ops.iter().all(|id| surfacing.contains(id)) {
                return None;
            }
            let on = crate::shapes::bbox(l).and_then(|b| places.of(b))?;
            rects.get(on).filter(|r| beyond(l, **r)).map(|_| (i, on))
        })
        .collect()
}

/// The shapes with an operation that lie on more than one sheet (indices into `loops`): each is cut from one only. One that only surface
/// operations use reaches beyond its sheet on purpose.
pub fn shapes_on_two_sheets(d: &ProjectData) -> Vec<usize> {
    if !sheets::several(d) {
        return vec![];
    }
    let places = sheets::Places::new(d);
    let cut =
        |l: &crate::model::LoopData| (d.ops.iter()).any(|o| !o.p.surf && l.uses_operation(o.id));
    (d.loops.iter().enumerate())
        .filter(|(_, l)| cut(l))
        .filter(|(_, l)| crate::shapes::bbox(l).is_some_and(|b| places.touched(b) > 1))
        .map(|(i, _)| i)
        .collect()
}

/// The shapes with an operation that are not cut because they lie on none of several sheets (indices into `loops`). One without an
/// operation may wait there.
pub fn shapes_beside_sheets(d: &ProjectData) -> Vec<usize> {
    if !sheets::several(d) {
        return vec![];
    }
    let places = sheets::Places::new(d);
    let cut = |l: &crate::model::LoopData| d.ops.iter().any(|o| l.uses_operation(o.id));
    (d.loops.iter().enumerate())
        .filter(|(_, l)| cut(l))
        .filter(|(_, l)| crate::shapes::bbox(l).is_some_and(|b| places.of(b).is_none()))
        .map(|(i, _)| i)
        .collect()
}

/// The stock is larger than the machine's work area in any direction: the generator's own test.
pub fn stock_exceeds_machine(st: &Stock, m: &crate::model::Machine) -> bool {
    st.w > m.x + 1e-6 || st.h > m.y + 1e-6 || st.t > m.z + 1e-6
}

/// A safe height on the stock's surface or below it.
pub(super) fn safe_height(d: &ProjectData) -> Option<Finding> {
    (d.job.safe <= 0.0).then(|| Finding {
        sheet: None,
        clamps: vec![],
        kind: Kind::Setting,
        op: None,
        mv: None,
        at: [0.0; 3],
        count: 1,
        msg: tr_f(
            "The safe height is {v} mm: between cuts the tool moves at full speed on the stock's surface or below it, and drags over it or hits a clamp. Set it to a few millimetres.",
            &[("v", &crate::toolpath::num(crate::toolpath::to_fixed(d.job.safe, 2)))],
        ),
    })
}
