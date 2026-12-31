//! The primitive record of a native shape (`pr`, [`Primitive`]): how a shape gets, changes and loses it, and its wire form.
//!
//! On disk it stands beside `cv`: `{"k":"rect","at":[x,y],"w":…,"h":…}` with, only when they say something, `a` (the turn in
//! degrees), `m` (mirrored), `d` (the outline runs the other way round), `r` (a rectangle's radius), `n` (corners) and `q` (a star's
//! ratio). The contour is written too: a reader needs no record to cut the shape, and a contour that is not what its record builds is
//! refused, never put right ([`Primitive::matches`]).
use super::{LoopData, NativeError};
use crate::curve::primitive::{Form, Place, Primitive};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Rect,
    Ellipse,
    Polygon,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// A record on the wire. A key it does not know is refused: it would say something about the shape that this version cannot keep.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireRecord {
    k: Kind,
    at: [f64; 2],
    w: f64,
    h: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    a: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    m: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    d: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    r: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    n: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    q: Option<f64>,
}

impl WireRecord {
    pub(super) fn of(p: &Primitive) -> Self {
        let (at, [w, h]) = (p.place(), p.axes());
        let (k, r, n, q) = match p.form() {
            Form::Rect { radius } => (Kind::Rect, (radius > 0.0).then_some(radius), None, None),
            Form::Ellipse => (Kind::Ellipse, None, None, None),
            Form::Polygon { corners, ratio } => (Kind::Polygon, None, Some(corners), ratio),
        };
        Self {
            k,
            at: at.centre,
            w,
            h,
            a: at.turn_deg,
            m: at.mirrored,
            d: at.reversed,
            r,
            n,
            q,
        }
    }

    pub(super) fn read(self) -> Result<Primitive, NativeError> {
        let form = match (self.k, self.r, self.n, self.q) {
            (Kind::Rect, r, None, None) => Form::Rect {
                radius: r.unwrap_or(0.0),
            },
            (Kind::Ellipse, None, None, None) => Form::Ellipse,
            (Kind::Polygon, None, Some(corners), ratio) => Form::Polygon { corners, ratio },
            _ => return Err(NativeError::BadRecord),
        };
        let at = Place {
            centre: self.at,
            turn_deg: self.a,
            mirrored: self.m,
            reversed: self.d,
        };
        Primitive::placed(form, [self.w, self.h], at).map_err(|_| NativeError::BadRecord)
    }
}

impl LoopData {
    /// The primitive this shape is, when it is a current native shape with a record.
    pub fn primitive(&self) -> Option<&Primitive> {
        self.native().and_then(super::Native::primitive)
    }

    /// Make this the native shape that `p` builds, with `p` as its record. Everything else about the shape stays. Nothing changes on
    /// an error. The nodes keep their numbers when they still are the same ones, of another size or place. A polygon or star with other
    /// corners keeps only that of the first: what is on it goes to the same share of the way round from there. Else all are new.
    pub fn set_primitive(&mut self, p: Primitive) -> Result<(), NativeError> {
        let (mut c, ce) = p
            .build()
            .map_err(|e| NativeError::Geometry(e.to_string()))?;
        if let Some(n) = self.native() {
            let was = n.contour();
            let (before, after) = (was.node_count(), c.node_count());
            let is = |p: &Primitive| matches!(p.form(), Form::Polygon { .. });
            let turned = (n.primitive()).is_some_and(|q| q.place().reversed != p.place().reversed);
            let to = |k: usize| if turned { (after - k) % after } else { k };
            c.renumber(match n.primitive() {
                Some(q) if q.same_nodes(&p) && before == after => {
                    let kept =
                        (was.numbers()).carried(before, after, (0..after).map(|k| (k, to(k))));
                    if turned {
                        kept.turned()
                    } else {
                        kept
                    }
                }
                Some(q) if is(q) && is(&p) => {
                    (was.numbers()).made_again(before, after, [(0, 0)], turned)
                }
                _ => was.numbers().replaced(before, after),
            });
        }
        self.set_native(c, ce)?;
        self.keep_record(p);
        Ok(())
    }

    /// Give the native shape as it is the record `p`, when `p` builds its contour.
    pub(super) fn attach_primitive(&mut self, p: Primitive) -> Result<(), NativeError> {
        let n = self.native().ok_or(NativeError::BadRecord)?;
        if !p.matches(n.contour(), n.error_bound()) {
            return Err(NativeError::RecordMismatch);
        }
        self.keep_record(p);
        Ok(())
    }

    fn keep_record(&mut self, p: Primitive) {
        if let Some(n) = &mut self.cv {
            n.pr = Some(p);
        }
    }

    /// Forget the primitive record; the outline stays as it is. Returns whether there was one.
    pub fn drop_primitive(&mut self) -> bool {
        let had = self.primitive().is_some();
        if let Some(n) = &mut self.cv {
            n.pr = None;
        }
        had
    }
}

#[cfg(test)]
mod tests;
