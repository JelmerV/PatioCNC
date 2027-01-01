//! What does not fit: shapes beyond their stock, stock beyond the machine, and a safe height that is not above the stock.
use super::clamps::park;
use super::{kind::numbers, Finding, Kind};
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::{Machine, ProjectData, Stock};
use crate::shapes::S;
use crate::sheets;
use crate::toolpath::{num, to_fixed, Output};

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

/// How far below the stock a cut that goes through it may end, mm: what is advised for *Cut through*, for a clean lower edge.
pub const THROUGH_SLACK: f64 = 0.3;

/// Whether a cut `depth` mm below the top of a stock of `stock` mm goes into the table under it. The figure is allowed as inches
/// round it (0.012 in).
pub fn into_table(depth: f64, stock: f64) -> bool {
    depth > stock + THROUGH_SLACK + 0.005
}

/// Says that a stock is larger than the machine, when it is.
pub(super) fn too_large(st: &Stock, machine: &Machine) -> Option<String> {
    if !stock_exceeds_machine(st, machine) {
        return None;
    }
    let f = |v: f64| num(to_fixed(v, 1));
    let args: [(&str, &dyn std::fmt::Display); 6] = [
        ("w", &f(st.w)),
        ("h", &f(st.h)),
        ("t", &f(st.t)),
        ("x", &f(machine.x)),
        ("y", &f(machine.y)),
        ("z", &f(machine.z)),
    ];
    Some(tr_f("The stock ({w} × {h} × {t} mm) is larger than the machine's work area ({x} × {y} × {z} mm). Check both sizes.", &args))
}

/// The stock with the highest that the program lifts above it (the safe height, an air cut's height with that, or the parking height at
/// the end, which is not among the moves), when it is more than the machine's Z travel: with what brings it back within that.
pub(super) fn z_travel(d: &ProjectData, out: &Output, mc: &Machine) -> Option<Finding> {
    let (t, safe) = (d.stock.t, d.job.safe);
    let beyond = |lift: f64| mc.z > 0.0 && t + lift > mc.z + 1e-6;
    let parked = park(d, out).map_or(0.0, |p| p[2]);
    let mut lift = safe.max(parked);
    // the air cuts that are too high, also with a lower safe height
    let mut air: Vec<usize> = vec![];
    for (op, o) in d.ops.iter().enumerate() {
        let own = out.moves.iter().filter(|m| m.op == op);
        let top = own.flat_map(|m| [m.from[2], m.to[2]]).fold(0.0, f64::max);
        lift = lift.max(top);
        if o.p.air && beyond(if beyond(safe) { top - safe } else { top }) {
            air.push(op);
        }
    }
    if !beyond(lift) {
        return None;
    }
    // the machine's parking height, or the post's where that is above the last lift: else the program parks at that lift
    let last = out.moves.last().map_or(0.0, |m| m.to[2]);
    let own = Some(parked).filter(|z| *z > last + 1e-6);
    let park = mc.park.or(own).unwrap_or(0.0);
    let mut advice: Vec<String> = vec![];
    if t >= mc.z {
        advice.push(tr("Use a thinner stock.").into());
    } else {
        match (beyond(safe), beyond(park)) {
            (true, true) => {
                advice.push(tr("Lower the safe height and the parking height.").into());
            }
            (false, true) => advice.push(tr("Lower the parking height.").into()),
            (false, false) if !air.is_empty() => {}
            _ => advice.push(tr("Lower the safe height.").into()),
        }
        if !air.is_empty() {
            advice.push(tr_nf(
                air.len() as u64,
                "Turn off the air cut of operation {list}.",
                "Turn off the air cut of operations {list}.",
                &[("list", &numbers(&air))],
            ));
        }
    }
    let mut msg = tr_f(
        "The tool lifts {lift} mm above the {t} mm stock: together more than the machine's Z travel ({z} mm).",
        &[
            ("t", &format!("{t:.1}")),
            ("lift", &format!("{lift:.1}")),
            ("z", &format!("{:.1}", mc.z)),
        ],
    );
    for a in advice {
        msg = format!("{msg} {a}");
    }
    Some(Finding {
        sheet: None,
        remedy: None,
        clamps: vec![],
        kind: Kind::ZTravel,
        op: None,
        mv: None,
        at: [0.0; 3],
        count: 1,
        msg,
    })
}

/// A safe height on the stock's surface or below it.
pub(super) fn safe_height(d: &ProjectData) -> Option<Finding> {
    (d.job.safe <= 0.0).then(|| Finding { sheet: None, remedy: Some(crate::toolpath::note::Remedy::Machine),
        clamps: vec![],
        kind: Kind::SafeHeight,
        op: None,
        mv: None,
        at: [0.0; 3],
        count: 1,
        msg: tr_f(
            "The safe height is {v} mm: between cuts the tool does not lift clear of the stock, and can drag over it or hit a clamp. Set it to a few millimetres.",
            &[("v", &num(to_fixed(d.job.safe, 2)))],
        ),
    })
}
