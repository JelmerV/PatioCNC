//! Boxes round the pieces of a side, and round two of them, and two of those, so that the piece nearest to a point is found without
//! looking at all of them: a side of a polyline can have thousands.
use crate::curve::Pt;

type Box = [f64; 4];

/// The boxes in rows: first one for each piece, and each row after it has one for every two of the row before. The last has one.
pub(super) struct Boxes(Vec<Vec<Box>>);

impl Boxes {
    pub fn new(pieces: Vec<Box>) -> Self {
        let mut rows = vec![pieces];
        while let Some(row) = rows.last().filter(|r| r.len() > 1) {
            let round = |two: &[Box]| {
                let more = |a: Box, b: &Box| {
                    [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ]
                };
                two[1..].iter().fold(two[0], more)
            };
            rows.push(row.chunks(2).map(round).collect());
        }
        Boxes(rows)
    }

    /// Calls `look` with the number of each piece that can be as near to `c` as what it last answered, the distance (mm) of the
    /// nearest piece so far.
    pub fn near(&self, c: Pt, mut look: impl FnMut(usize) -> f64) {
        let off = |row: usize, k: usize| {
            let b = self.0[row][k];
            let beside = |i: usize| (b[i] - c[i]).max(c[i] - b[i + 2]).max(0.0);
            beside(0).hypot(beside(1))
        };
        let top = self.0.len() - 1;
        let mut best = f64::INFINITY;
        let mut todo: Vec<(usize, usize, f64)> = vec![];
        todo.extend((!self.0[top].is_empty()).then(|| (top, 0, off(top, 0))));
        while let Some((row, k, least)) = todo.pop() {
            // (the slack is for the rounding of both distances)
            if least > best + 1e-9 + 1e-12 * best {
                continue;
            }
            if row == 0 {
                best = look(k);
                continue;
            }
            let below = (2 * k..self.0[row - 1].len().min(2 * k + 2)).map(|j| (row - 1, j));
            let at = todo.len();
            todo.extend(below.map(|(row, j)| (row, j, off(row, j))));
            // the nearer one first
            todo[at..].sort_by(|a, b| b.2.total_cmp(&a.2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_of_many_is_found_with_few_looks() {
        let n = 5000;
        let at = |k: usize| [k as f64 * 0.1, (k as f64 / 40.0).sin() * 20.0];
        let boxes = (0..n).map(|k| {
            let [x, y] = at(k);
            [x, y, x, y]
        });
        let boxes = Boxes::new(boxes.collect());
        for c in [[0.0, 0.0], [250.0, 3.0], [700.0, -90.0], [123.4, 20.0]] {
            let off = |k: usize| (at(k)[0] - c[0]).hypot(at(k)[1] - c[1]);
            let (mut best, mut looks) = ((f64::INFINITY, 0), 0);
            boxes.near(c, |k| {
                looks += 1;
                best = if off(k) < best.0 { (off(k), k) } else { best };
                best.0
            });
            let all = (0..n).map(off).fold(f64::INFINITY, f64::min);
            assert_eq!(best.0, all, "{c:?}");
            assert!(looks < 400, "{c:?}: {looks}");
        }
    }
}
