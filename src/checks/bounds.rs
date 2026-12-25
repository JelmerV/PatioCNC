//! What does not fit: shapes beyond their stock, stock beyond the machine, and a safe height that is not above the stock.
use super::{Finding, Kind};
use crate::i18n::tr_f;
use crate::model::{ProjectData, Stock};
use crate::shapes::S;

/// The shapes that reach beyond the stock (indices into `loops`): the generator's own test, which leaves out the shapes that only
/// surface operations use (they may run off the stock on purpose). An inlay plug on a separate piece is held to that piece, which is
/// drawn beside the stock. Positions are in µm, as the loops store them.
pub fn shapes_outside_stock(d: &ProjectData) -> Vec<usize> {
    let s = S;
    let main = [0.0, 0.0, d.stock.w * s, d.stock.h * s];
    // what each operation cuts from, as `[x0, y0, x1, y1]`; `None`: anywhere
    let from: Vec<_> = d
        .ops
        .iter()
        .map(|o| {
            let piece = o.p.piece.as_ref().filter(|_| crate::pieces::is_piece_op(o));
            let of = piece.map(|p| p.effective(&d.stock)).map_or(main, |p| {
                [p.x * s, p.y * s, (p.x + p.w) * s, (p.y + p.h) * s]
            });
            (o.id, (!o.p.surf).then_some(of))
        })
        .collect();
    let beyond = |l: &crate::model::LoopData, [x0, y0, x1, y1]: [f64; 4]| {
        l.pts.chunks_exact(2).any(|p| {
            let (x, y) = (p[0] as f64, p[1] as f64);
            x < x0 || y < y0 || x > x1 || y > y1
        })
    };
    d.loops
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            // a shape without an operation, or of one that is gone, is held to the stock
            let of = |id| from.iter().find(|f| f.0 == id).map_or(Some(main), |f| f.1);
            if l.ops.is_empty() {
                beyond(l, main)
            } else {
                l.ops.iter().filter_map(|id| of(*id)).any(|r| beyond(l, r))
            }
        })
        .map(|(i, _)| i)
        .collect()
}

/// The stock is larger than the machine's work area in any direction: the generator's own test.
pub fn stock_exceeds_machine(st: &Stock, m: &crate::model::Machine) -> bool {
    st.w > m.x + 1e-6 || st.h > m.y + 1e-6 || st.t > m.z + 1e-6
}

/// A safe height on the stock's surface or below it.
pub(super) fn safe_height(d: &ProjectData) -> Option<Finding> {
    (d.job.safe <= 0.0).then(|| Finding { remedy: Some(crate::toolpath::note::Remedy::Machine),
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
