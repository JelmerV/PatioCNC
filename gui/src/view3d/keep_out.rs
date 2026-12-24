//! The perspective camera stays outside the stock: from inside it, or from under it, there is nothing to see but a black screen.
use super::{State, V3};
use patiocnc_core::model::Stock;

/// How near the eye comes to the stock (mm): a view about 3 mm high.
const GAP: f32 = 5.0;

/// What the eye stays out of, its lower and upper corner: the uncut stock and everything under it.
fn bounds(stock: &Stock, gap: f32) -> (V3, V3) {
    (
        [-gap, -gap, f32::NEG_INFINITY],
        [stock.w as f32 + gap, stock.h as f32 + gap, gap],
    )
}

/// How much of the way `step` the eye can go before it is at the stock: 0 to 1. The whole way is looked at, so one long step does not
/// jump through a thin sheet.
pub(super) fn free_part(eye: V3, step: V3, stock: &Stock) -> f32 {
    // a hair inside the box `push_out` keeps, so that an eye on its surface can still go along it
    let (lo, hi) = bounds(stock, GAP - 0.001);
    let (mut enter, mut leave) = (0.0_f32, 1.0_f32);
    for i in 0..3 {
        if step[i] == 0.0 {
            if eye[i] <= lo[i] || eye[i] >= hi[i] {
                return 1.0;
            }
            continue;
        }
        let (a, b) = ((lo[i] - eye[i]) / step[i], (hi[i] - eye[i]) / step[i]);
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    if enter < leave {
        enter
    } else {
        1.0
    }
}

/// Moves the view the shortest way out when orbiting, panning or a glide has put the eye in the stock: up, or off one of the sides.
pub(super) fn push_out(st: &mut State, stock: &Stock) {
    if st.ortho {
        return;
    }
    let eye = st.eye();
    let (lo, hi) = bounds(stock, GAP);
    if (0..3).any(|i| eye[i] <= lo[i] || eye[i] >= hi[i]) {
        return;
    }
    let ways = [
        (2, hi[2] - eye[2]),
        (0, lo[0] - eye[0]),
        (0, hi[0] - eye[0]),
        (1, lo[1] - eye[1]),
        (1, hi[1] - eye[1]),
    ];
    if let Some((axis, by)) = ways
        .into_iter()
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    {
        st.target[axis] += by;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{dot, frame, sub, zoom_at};
    use super::*;
    use eframe::egui::{Pos2, Rect, Vec2};

    const RECT: Rect = Rect {
        min: Pos2::new(700.0, 40.0),
        max: Pos2::new(1500.0, 740.0),
    };

    fn sheet() -> Stock {
        let mut stock = crate::audit::project_for_tests().doc.data().stock.clone();
        (stock.w, stock.h, stock.t) = (1200.0, 800.0, 18.0);
        stock
    }

    fn outside(st: &State, stock: &Stock) -> bool {
        let (lo, hi) = bounds(stock, GAP - 0.1);
        let eye = st.eye();
        eye[2] >= hi[2] || (0..2).any(|i| eye[i] <= lo[i] || eye[i] >= hi[i])
    }

    /// Zooming in as far as it goes, from every side, at every place of the picture and with small and large steps, ends in front of the
    /// stock; more of it does not slide the view along; and zooming out goes back.
    #[test]
    fn zooming_in_stops_in_front_of_the_stock() {
        let stock = sheet();
        for pitch in [0.0, 0.3, 0.62, 1.2, 1.57] {
            for yaw in [-1.15, 0.0, 2.0] {
                for at in [
                    Vec2::ZERO,
                    Vec2::new(-150.0, 90.0),
                    Vec2::new(200.0, -120.0),
                ] {
                    for step in [0.97, 0.8, 0.2] {
                        let mut st = State::default();
                        frame(&mut st, &stock);
                        (st.pitch, st.yaw) = (pitch, yaw);
                        let far = st.dist;
                        let zoom = |st: &mut State, by: f32| {
                            let to = (st.dist * by).clamp(5.0, 20000.0);
                            zoom_at(st, RECT, RECT.center() + at, to, &stock);
                            push_out(st, &stock);
                        };
                        let case = format!("pitch {pitch} yaw {yaw} at {at:?} step {step}");
                        for _ in 0..300 {
                            zoom(&mut st, step);
                            assert!(outside(&st, &stock), "{case}: eye {:?}", st.eye());
                        }
                        let end = st.eye();
                        for _ in 0..20 {
                            zoom(&mut st, step);
                        }
                        let slid = sub(st.eye(), end);
                        assert!(dot(slid, slid).sqrt() < 0.1, "{case}: slid {slid:?}");
                        zoom(&mut st, 4.0);
                        assert!(st.dist > 15.0 && st.dist < far * 4.0, "{case}: {}", st.dist);
                    }
                }
            }
        }
    }

    /// Orbiting close to the surface lifts the view over the stock instead of going into it, without a jump.
    #[test]
    fn orbiting_close_by_stays_over_the_stock() {
        let stock = sheet();
        let mut st = State::default();
        frame(&mut st, &stock);
        st.pitch = 1.57;
        for _ in 0..100 {
            let to = (st.dist * 0.9).max(5.0);
            zoom_at(&mut st, RECT, RECT.center(), to, &stock);
        }
        let mut was = st.eye();
        while st.pitch > 0.0 {
            st.pitch = (st.pitch - 0.02).max(0.0);
            st.yaw += 0.01;
            push_out(&mut st, &stock);
            assert!(outside(&st, &stock), "pitch {}: {:?}", st.pitch, st.eye());
            let moved = sub(st.eye(), was);
            assert!(dot(moved, moved).sqrt() < 2.0, "jumped {moved:?}");
            was = st.eye();
        }
    }

    /// Orthographic pictures have no eye to keep out: the zoom is as asked.
    #[test]
    fn the_orthographic_zoom_is_not_limited() {
        let stock = sheet();
        let mut st = State::default();
        frame(&mut st, &stock);
        st.ortho = true;
        zoom_at(&mut st, RECT, RECT.center(), 5.0, &stock);
        assert_eq!(st.dist, 5.0);
    }
}
