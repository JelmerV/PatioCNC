//! Boxes around things that lie one after another, to find those near a point without looking at all of them.
use super::super::*;

pub(super) type Box4 = [f64; 4];

const NONE: Box4 = [
    f64::INFINITY,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
];

/// The box around each thing, around each two of those boxes, and so on: the boxes `2 k` and `2 k + 1` lie in box `k`, and box 1 has
/// everything.
pub(super) struct Boxes {
    all: Vec<Box4>,
    leaves: usize,
}

fn around(a: Box4, b: Box4) -> Box4 {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

impl Boxes {
    pub(super) fn of(things: impl ExactSizeIterator<Item = Box4>) -> Self {
        let leaves = things.len().max(1).next_power_of_two();
        let mut all = vec![NONE; 2 * leaves];
        for (k, b) in things.enumerate() {
            all[leaves + k] = b;
        }
        for k in (1..leaves).rev() {
            all[k] = around(all[2 * k], all[2 * k + 1]);
        }
        Boxes { all, leaves }
    }

    /// Calls `look` with each thing whose box meets that of thing `i`, and with how wide and high what both share is at least.
    pub(super) fn meet(&self, i: usize, mut look: impl FnMut(usize, f64)) {
        let a = self.all[self.leaves + i];
        self.visit(
            |b| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3],
            |j| {
                let b = self.all[self.leaves + j];
                let wide = a[2].min(b[2]) - a[0].max(b[0]);
                let high = a[3].min(b[3]) - a[1].max(b[1]);
                look(j, wide.min(high));
            },
        );
    }

    /// Calls `look` with each thing whose box comes within `by` of the point `p`, in order.
    pub(super) fn near(&self, p: Pt, by: f64, look: impl FnMut(usize)) {
        self.visit(
            |b| p[0] >= b[0] - by && p[1] >= b[1] - by && p[0] <= b[2] + by && p[1] <= b[3] + by,
            look,
        );
    }

    /// Calls `look` with each thing whose box, and every box around it, is `wanted`, in order.
    fn visit(&self, wanted: impl Fn(&Box4) -> bool, mut look: impl FnMut(usize)) {
        // two boxes for each halving, and there are no more than the bits of a number
        let mut open = [1; 2 * usize::BITS as usize];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let k = open[count];
            if !wanted(&self.all[k]) {
                continue;
            }
            match k.checked_sub(self.leaves) {
                Some(thing) => look(thing),
                None => {
                    (open[count], open[count + 1]) = (2 * k + 1, 2 * k);
                    count += 2;
                }
            }
        }
    }
}

/// A box that has the whole of the segment `s` from `from` in it.
pub(super) fn of_seg(from: Pt, s: &Seg) -> Box4 {
    let of = |points: &[Pt]| (points.iter()).fold(NONE, |b, p| around(b, [p[0], p[1], p[0], p[1]]));
    match *s {
        Seg::Line { to } => of(&[from, to]),
        Seg::Cubic { c1, c2, to } => of(&[from, c1, c2, to]),
        Seg::Arc { .. } => Contour::of(from, vec![*s], false).bounds(),
    }
}
