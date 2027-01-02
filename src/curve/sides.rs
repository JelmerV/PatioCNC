//! What each segment of an outline was made beside ([`super::recover`]), and so where the places of its source are on it: the edit knows
//! that, so a place is never looked for by where it lies.
use super::corners::seg_len;
use super::nodes::nearest_on;
use super::recover::Source;
use super::{Affine, Along, Contour, CurveError, Seg};

/// The contours an outline was made beside or along, and for each of its segments the part of them it came from.
#[derive(Clone, Debug)]
pub struct Sides {
    pub(crate) sources: Vec<Contour>,
    /// For each segment of the outline, in its order.
    pub(crate) of: Vec<Source>,
    /// How far (mm) it was made beside them.
    pub(crate) by: f64,
}

/// A contour measured along its length.
pub(crate) struct Measured<'a> {
    c: &'a Contour,
    /// How far along it each segment begins, and the whole length.
    starts: Vec<f64>,
}

impl<'a> Measured<'a> {
    pub(crate) fn of(c: &'a Contour) -> Self {
        let mut starts = vec![0.0];
        for (i, s) in c.segs.iter().enumerate() {
            starts.push(starts[i] + seg_len(c.seg_from(i), s, 1.0));
        }
        Self { c, starts }
    }

    fn at(&self, seg: usize, t: f64) -> f64 {
        self.starts[seg] + seg_len(self.c.seg_from(seg), &self.c.segs[seg], t.clamp(0.0, 1.0))
    }

    /// How far it is along the contour from `s` to the stretch from `a` to `b`, the short way round a closed one.
    fn away(&self, s: f64, [a, b]: [f64; 2]) -> f64 {
        let all = self.starts[self.starts.len() - 1];
        let to = |by: f64| (a + by - s).max(s - b - by).max(0.0);
        match self.c.closed {
            true => to(0.0).min(to(all)).min(to(-all)),
            false => to(0.0),
        }
    }
}

impl Sides {
    /// Where the place `at` of the source `contour` is on the outline `made`: beside it, and where that has nothing beside it, at the
    /// nearest along the source of what it has; and how far (mm) along the source that is. `None`: it has nothing of that source.
    pub(crate) fn place(&self, made: &Contour, contour: usize, at: Along) -> Option<(Along, f64)> {
        let source = Measured::of(self.sources.get(contour)?);
        let s = source.at(at.seg, at.t);
        let mut best: Option<(f64, bool, usize)> = None;
        for (k, of) in self.of.iter().enumerate() {
            let Source::Side {
                contour: c,
                seg,
                at: [a, b],
            } = *of
            else {
                continue;
            };
            if c != contour {
                continue;
            }
            let part = [source.at(seg, a.min(b)), source.at(seg, a.max(b))];
            let (off, other) = (source.away(s, part), seg != at.seg);
            let nearer = |&(o, x, _): &(f64, bool, usize)| (off, other) < (o, x);
            if best.as_ref().is_none_or(nearer) {
                best = Some((off, other, k));
            }
        }
        let (off, _, k) = best?;
        let Source::Side {
            seg, at: [a, b], ..
        } = self.of[k]
        else {
            return None;
        };
        // the end of the part that is nearer, when it is beside none of it
        let t = match seg == at.seg {
            true => at.t.clamp(a.min(b), a.max(b)),
            false => {
                let ends = [a, b].map(|t| source.away(s, [source.at(seg, t); 2]));
                if ends[0] <= ends[1] {
                    a
                } else {
                    b
                }
            }
        };
        let share = if a == b {
            0.0
        } else {
            ((t - a) / (b - a)).clamp(0.0, 1.0)
        };
        // (a cubic beside a cubic does not run as evenly as that does)
        let t = match (made.segs.get(k)?, source.c.eval(seg, t)) {
            (s @ Seg::Cubic { .. }, Some(p)) if share > 0.0 && share < 1.0 => {
                nearest_on(made.seg_from(k), s, p).0
            }
            _ => share,
        };
        Some((Along { seg: k, t }, off))
    }

    /// What it is when everything is mapped by `m`, which keeps angles, and then run through the other way from the same first node.
    pub(crate) fn moved(&self, m: &Affine, tol: f64, turned: bool) -> Result<Sides, CurveError> {
        let source = |c: &Contour| {
            let c = c.transformed(m, tol)?.0.contour;
            Ok(if turned { c.reversed().0 } else { c })
        };
        let sources = self
            .sources
            .iter()
            .map(source)
            .collect::<Result<Vec<_>, _>>()?;
        let turn = |of: &Source| match *of {
            Source::Side {
                contour,
                seg,
                at: [a, b],
            } => Source::Side {
                contour,
                seg: self.sources[contour].segs.len() - 1 - seg,
                at: [1.0 - b, 1.0 - a],
            },
            Source::Corner { contour, node } => Source::Corner {
                contour,
                node: turned_node(&self.sources[contour], node),
            },
        };
        Ok(Sides {
            sources,
            of: match turned {
                true => self.of.iter().rev().map(turn).collect(),
                false => self.of.clone(),
            },
            by: self.by * m.max_scale(),
        })
    }
}

/// Which node of `c` run through the other way its node `k` is.
fn turned_node(c: &Contour, k: usize) -> usize {
    let n = c.node_count();
    match c.closed {
        true => (n - k) % n,
        false => n - 1 - k,
    }
}
