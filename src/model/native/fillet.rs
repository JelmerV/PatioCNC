//! The fillet record of a native shape ([`Fillet`]): the outline whose corners it rounds, the radius and which corners, so all of it can
//! be changed later. How a shape gets it, how it goes along with a move, and its wire form.
//!
//! On disk it is the key `fillet` beside `cv`: the contour it was made from in the same form (`s`, `g`, `n`, with `ids` and `ce`),
//! `radius`, and `corners`, the numbers of the nodes that are rounded, when it is not every corner. Open or closed is the shape's `c`.
//! As with the primitive record, the outline is written too, and one that is not what its record makes is refused.
use super::wire::{
    read_contour, read_numbers, serialize_segs, WireContour, WireContourRef, WireSeg,
};
use super::{LoopData, NativeError, TRANSFORM_TOL_MM};
use crate::curve::{dist, Affine, Contour, CornerCut, Cornered, Pt, Seg};
use serde::{Deserialize, Serialize};

/// How far (mm) the outline of a shape may lie from what its fillet makes: the same numbers make the same arcs, but where the sides
/// hardly part, the last digit of a computer's sine moves the widest circle between them along.
const SAME_MM: f64 = 1e-4;

/// What an outline with rounded corners was made from.
#[derive(Debug, Clone, PartialEq)]
pub struct Fillet {
    source: Contour,
    ce: Option<f64>,
    radius: f64,
    corners: Option<Vec<u32>>,
}

impl Fillet {
    /// The corners `corners` (by the numbers of their nodes; none = every corner) of the native shape `l` with the radius `radius` (mm).
    /// `None` when it is not native.
    pub fn of(l: &LoopData, radius: f64, corners: Option<Vec<u32>>) -> Option<Self> {
        let n = l.native()?;
        Some(Fillet {
            source: n.contour().clone(),
            ce: n.error_bound(),
            radius,
            corners,
        })
    }

    /// The outline with its corners.
    pub fn source(&self) -> &Contour {
        &self.source
    }

    /// The bound of `source` ([`super::Native::error_bound`]).
    pub fn error_bound(&self) -> Option<f64> {
        self.ce
    }

    /// The radius that was asked for (mm); a corner too tight for it has a smaller one.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// The nodes of `source` that are rounded, by number; none = every corner.
    pub fn corners(&self) -> Option<&[u32]> {
        self.corners.as_deref()
    }

    /// The outline it makes; `None` when it has no corner to round.
    pub fn build(&self) -> Option<Cornered> {
        let numbers = self.source.numbers();
        let chosen = |n: usize| (self.corners.as_ref()).is_none_or(|c| c.contains(&numbers.at(n)));
        self.source
            .with_corners(CornerCut::Round, self.radius, chosen)
    }

    /// The same with another radius, for the shape `now` that it made: a node made anew gets a number that `now` has on no node.
    pub(crate) fn resized(&self, now: &Contour, radius: f64) -> Self {
        let mut out = Fillet {
            radius,
            ..self.clone()
        };
        let numbers = self.source.numbers().clone();
        (out.source).renumber(numbers.above(now.numbers(), now.node_count()));
        out
    }

    /// The outline it makes, beginning where `c` does, when that is `c`.
    pub(crate) fn built_as(&self, c: &Contour) -> Option<Cornered> {
        let made = self.build()?;
        let count = made.contour.node_count();
        if made.contour.closed != c.closed || made.contour.segs.len() != c.segs.len() {
            return None;
        }
        // turned round, an outline that begins in a corner begins at the other end of its arc; more than one node can lie there
        let here = |k: &usize| {
            let p = made.contour.node(*k);
            p.is_some_and(|p| dist(p, c.start) <= SAME_MM) && (*k == 0 || c.closed)
        };
        let mut begun = (0..count).filter(here).map(|k| made.clone().begun_at(k));
        begun.find(|made| {
            let b = &made.contour;
            let (mut p, mut q) = (b.start, c.start);
            (b.segs.iter().zip(&c.segs)).all(|(s, t)| {
                let same = same_seg(p, s, q, t);
                (p, q) = (s.to(), t.to());
                same
            })
        })
    }

    /// The record after the map `m`, when its arcs stay arcs. `reverse`: run through the other way.
    fn transformed(&self, m: &Affine, reverse: bool) -> Option<Self> {
        if !m.is_similarity() {
            return None;
        }
        let (t, _) = self.source.transformed(m, TRANSFORM_TOL_MM).ok()?;
        let source = if reverse {
            t.contour.reversed().0
        } else {
            t.contour
        };
        Some(Fillet {
            source,
            ce: self.ce.map(|e| e * m.max_scale()),
            // a turn or a mirror leaves the value that was typed
            radius: match m.max_scale() {
                by if (by - 1.0).abs() < 1e-12 => self.radius,
                by => self.radius * by,
            },
            corners: self.corners.clone(),
        })
    }

    /// The memory it holds besides itself.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.source.segs.capacity() * size_of::<Seg>()
            + self.source.numbers().heap_bytes()
            + self.source.types().len()
            + (self.corners.as_ref()).map_or(0, |c| c.capacity() * size_of::<u32>())
    }
}

/// Whether two segments, from `p` and from `q`, are the same.
fn same_seg(p: Pt, s: &Seg, q: Pt, t: &Seg) -> bool {
    let near = |a: Pt, b: Pt| dist(a, b) <= SAME_MM;
    let ends = near(p, q) && near(s.to(), t.to());
    ends && match (s, t) {
        (Seg::Line { .. }, Seg::Line { .. }) => true,
        // how high it rises over its chord
        (Seg::Arc { to, bulge: a }, Seg::Arc { bulge: b, .. }) => {
            (a - b).abs() * dist(p, *to) / 2.0 <= SAME_MM
        }
        (Seg::Cubic { c1, c2, .. }, Seg::Cubic { c1: d1, c2: d2, .. }) => {
            near(*c1, *d1) && near(*c2, *d2)
        }
        _ => false,
    }
}

impl LoopData {
    /// What the corners of this shape were rounded with, when it is a current native shape that still has them as they were made.
    pub fn fillet(&self) -> Option<&Fillet> {
        self.native().and_then(|n| n.fillet.as_deref())
    }

    /// Make this the native shape that `f` makes, with `f` as its record. Everything else about the shape stays. `Ok(None)`, changing
    /// nothing, when it has no corner to round.
    pub fn set_fillet(&mut self, f: Fillet) -> Result<Option<Cornered>, NativeError> {
        let Some(made) = f.build() else {
            return Ok(None);
        };
        self.set_native(made.contour.clone(), f.ce)?;
        self.keep_fillet(f);
        Ok(Some(made))
    }

    /// After `c`, the outline of `f` as this shape has it moved or turned round: `f` is its record, and the outline what it makes now.
    /// Without one the outline is a plain path.
    pub(super) fn set_with_fillet(
        &mut self,
        c: Contour,
        ce: Option<f64>,
        f: Option<Fillet>,
    ) -> Result<(), NativeError> {
        let made = f.and_then(|f| Some((f.built_as(&c)?.contour, f)));
        let Some((mut made, f)) = made else {
            return self.set_native(c, ce);
        };
        made.renumber(c.numbers().clone());
        self.set_native(made, ce)?;
        self.keep_fillet(f);
        Ok(())
    }

    /// The fillet after the map `m`.
    pub(super) fn fillet_moved(&self, m: &Affine, reverse: bool) -> Option<Fillet> {
        self.fillet()?.transformed(m, reverse)
    }

    /// Give the native shape as it is the record `f`, when `f` makes its outline with the same numbers on the nodes that stayed.
    pub(super) fn attach_fillet(&mut self, mut f: Fillet) -> Result<(), NativeError> {
        let n = self.native().ok_or(NativeError::BadRecord)?;
        let c = n.contour();
        let made = f.built_as(c).filter(|_| same_bound(n.error_bound(), f.ce));
        let made = made.ok_or(NativeError::RecordMismatch)?;
        let (source, own, count) = (f.source.numbers(), c.numbers(), f.source.node_count());
        let same = made.from.iter().enumerate().all(|(k, o)| match o.n {
            0 => own.at(k) == source.at(o.node),
            _ => source.find(own.at(k), count).is_none(),
        });
        let there = |n: &u32| source.find(*n, count).is_some();
        if !same || !(f.corners.iter().flatten()).all(there) {
            return Err(NativeError::NodeNumbers);
        }
        // a file does not say that they are of one outline, which they are
        let numbers = own.clone().of_outline(source);
        f.source.renumber(source.clone());
        if let Some(n) = &mut self.cv {
            n.contour.renumber(numbers);
        }
        self.keep_fillet(f);
        Ok(())
    }

    fn keep_fillet(&mut self, f: Fillet) {
        if let Some(n) = &mut self.cv {
            n.fillet = Some(Box::new(f));
        }
    }

    /// Forget the fillet record; the outline stays as it is. Returns whether there was one.
    pub fn drop_fillet(&mut self) -> bool {
        let had = self.fillet().is_some();
        if let Some(n) = &mut self.cv {
            n.fillet = None;
        }
        had
    }
}

fn same_bound(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() <= 1e-9,
        _ => false,
    }
}

/// A [`Fillet`] as it is read. A key it does not know is refused, as in the primitive record.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FilletWire {
    s: [f64; 2],
    g: Vec<WireSeg>,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    ids: Option<Vec<u32>>,
    #[serde(default)]
    ce: Option<f64>,
    radius: f64,
    #[serde(default)]
    corners: Option<Vec<u32>>,
}

impl FilletWire {
    /// The fillet of a shape that is closed or not, when its values can be those of one.
    pub(super) fn read(self, closed: bool) -> Result<Fillet, NativeError> {
        let (s, g, n) = (self.s, self.g, self.n);
        let mut source = read_contour(WireContour { s, g, n }, closed)?;
        source.renumber(read_numbers(self.ids, source.node_count())?);
        super::check_bound(self.ce)?;
        let radius = self.radius;
        if !(radius.is_finite() && radius > 0.0) {
            return Err(NativeError::BadRecord);
        }
        Ok(Fillet {
            source,
            ce: self.ce,
            radius,
            corners: self.corners,
        })
    }
}

/// A [`Fillet`] as it is written.
#[derive(Serialize)]
pub(super) struct FilletWireRef<'a> {
    s: [f64; 2],
    #[serde(serialize_with = "serialize_segs")]
    g: &'a [Seg],
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ids: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ce: Option<f64>,
    radius: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    corners: Option<&'a [u32]>,
}

impl<'a> FilletWireRef<'a> {
    pub(super) fn of(f: &'a Fillet) -> Self {
        let WireContourRef { s, g, n } = WireContourRef::of(&f.source);
        FilletWireRef {
            s,
            g,
            n,
            ids: f.source.numbers().runs(),
            ce: f.ce,
            radius: f.radius,
            corners: f.corners(),
        }
    }
}

#[cfg(test)]
mod tests;
