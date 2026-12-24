//! The place of a plug that came out of a group (`turn_deg` of [`Feature::InlayPlug`]). The settings of a plug mirror its pocket left to
//! right on the stock. In a group turned by a quarter the plug is the mirror image top to bottom, and at any other angle its points are
//! rounded otherwise than the drawing would. So that it can stay linked where the group is broken up, its settings say how it is
//! turned, and its outlines are up to date when they are what that makes but for the rounding ([`super::kept`]).
use super::Feature;
use crate::clip::Path;
use crate::model::PartInstance;
use crate::parts::canonical_rot;

/// How far apart, in 1/1000 mm, the points of such a plug can be when it is made again: the pocket, the plug and the way back are
/// rounded once each, and the turn adds the error of one direction to the other.
const POINT: i64 = 4;
/// And its outlines, where that moves a corner further ([`alongside`]).
const ALONG: i64 = 12;

/// The directions `turn_deg` as a placement about the origin.
pub(super) fn turned(turn_deg: f64) -> PartInstance {
    PartInstance {
        rot_deg: turn_deg,
        ..Default::default()
    }
}

/// Whether `f` is a plug whose settings say that it came out of a group.
pub(super) fn is_placed(f: &Feature) -> bool {
    matches!(
        f,
        Feature::InlayPlug {
            turn_deg: Some(_),
            ..
        }
    )
}

/// Says in the settings of `f` that its outlines are rounded as a group had them.
pub(super) fn mark(f: &mut Feature) {
    if let Feature::InlayPlug { turn_deg, .. } = f {
        turn_deg.get_or_insert(0.0);
    }
}

/// The setting of the plug `f`, which is beside its pocket, taken out of a group as `inst` places it (`out`) or into one.
pub(super) fn carry(f: &mut Feature, inst: &PartInstance, out: bool) {
    let Feature::InlayPlug {
        center_mm,
        turn_deg,
        ..
    } = f
    else {
        return;
    };
    let was = turn_deg.unwrap_or(0.0);
    let [mut x, mut y] = *center_mm;
    let turn = match (inst.mirror, out) {
        // a mirrored turn goes the other way
        (true, _) => {
            x = -x;
            inst.rot_deg - was
        }
        (false, true) => was + inst.rot_deg,
        (false, false) => was - inst.rot_deg,
    };
    let mut turn = canonical_rot(turn);
    // half a turn mirrors the same way
    if turn > 180.0 - 1e-9 {
        turn = canonical_rot(turn - 180.0);
        (x, y) = (-x, -y);
    }
    // no -0
    *center_mm = [x + 0.0, y + 0.0];
    *turn_deg = (turn_deg.is_some() || turn != 0.0).then_some(turn);
}

impl Feature {
    /// The centre of a plug as its window shows it: on a blank from its lower-left corner, else from the pocket's centre, in the
    /// directions of the drawing. None for another feature.
    pub fn plug_center(&self) -> Option<[f64; 2]> {
        match self {
            Feature::InlayPlug {
                center_mm,
                turn_deg: Some(turn),
                ..
            } => Some(crate::parts::to_world(&turned(*turn), *center_mm)),
            Feature::InlayPlug { center_mm, .. } => Some(*center_mm),
            _ => None,
        }
    }

    /// Gives the plug another centre, told as [`Feature::plug_center`] does.
    pub fn set_plug_center(&mut self, to: [f64; 2]) {
        if self.plug_center() == Some(to) {
            return;
        }
        if let Feature::InlayPlug {
            center_mm,
            turn_deg,
            ..
        } = self
        {
            // it is made again there: only a turn is left to say
            *turn_deg = turn_deg.filter(|t| *t != 0.0);
            *center_mm = match turn_deg {
                Some(turn) => crate::parts::to_local(&turned(*turn), to),
                None => to,
            };
        }
    }
}

/// Whether the closed outlines `a` and `b` (1/1000 mm) run along each other, nowhere more than `off` apart. Where two pockets overlap at
/// a small angle, the rounding moves the corner between them further along both, and a point can come or go.
fn alongside(a: &[[i64; 2]], b: &[[i64; 2]], off: i64) -> bool {
    let far = (off * off) as f64;
    let on = |p: &[i64; 2], outline: &[[i64; 2]]| {
        (0..outline.len()).any(|k| {
            let (s, e) = (outline[k], outline[(k + 1) % outline.len()]);
            // cheap first: most sides are nowhere near
            if (0..2).any(|i| p[i] < s[i].min(e[i]) - off || p[i] > s[i].max(e[i]) + off) {
                return false;
            }
            let v = [(e[0] - s[0]) as f64, (e[1] - s[1]) as f64];
            let w = [(p[0] - s[0]) as f64, (p[1] - s[1]) as f64];
            let len = v[0] * v[0] + v[1] * v[1];
            let t = match len > 0.0 {
                true => ((w[0] * v[0] + w[1] * v[1]) / len).clamp(0.0, 1.0),
                false => 0.0,
            };
            let (dx, dy) = (w[0] - t * v[0], w[1] - t * v[1]);
            dx * dx + dy * dy <= far
        })
    };
    a.iter().all(|p| on(p, b)) && b.iter().all(|p| on(p, a))
}

/// Whether each point of `a` is that of `b`, but for the rounding.
fn point_for_point(a: &[[i64; 2]], b: &[[i64; 2]]) -> bool {
    let near = |(p, q): (&[i64; 2], &[i64; 2])| (0..2).all(|i| (p[i] - q[i]).abs() <= POINT);
    a.len() == b.len() && a.iter().zip(b).all(near)
}

/// Which of the outlines `own` each of the outlines `made` is, but for the rounding of a plug that came out of a group. None when they
/// are not the same outlines.
pub(super) fn pairs(made: &[Path], own: &[Path]) -> Option<Vec<usize>> {
    if made.len() != own.len() {
        return None;
    }
    let mut left: Vec<usize> = (0..own.len()).collect();
    (made.iter())
        .map(|m| {
            let k = (left.iter().position(|&k| point_for_point(m, &own[k])))
                .or_else(|| left.iter().position(|&k| alongside(m, &own[k], ALONG)))?;
            Some(left.remove(k))
        })
        .collect()
}
