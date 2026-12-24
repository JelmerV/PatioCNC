//! How a pointer position becomes the point a canvas tool uses: one reading of the modifier keys per frame, and one resolver for
//! snapping and for the Shift constraint, shared by the drawing tools, the drags and the snap marker.
//!
//! The rules (see `docs/features/drawing.md`, the Snapping entries):
//! - without a key a point jumps to the nearest object snap point within reach, else to the grid, else stays where it is;
//! - Shift constrains a moving point to the horizontal, the vertical or a 45° diagonal through its anchor (the raw offset picks the
//!   direction; then only the coordinate that is still free follows the grid, so the snap never pulls the point off its line);
//! - Alt or Ctrl (Cmd on a Mac) suspends the optional snapping. Where Alt already means "from the centre" (rectangle and ellipse
//!   drawing, resizing the selection) only Ctrl suspends it.
//!
//! Nothing here changes the snap settings: a held key only changes the current gesture.
use super::*;
use crate::osnap::Hit;
use patiocnc_core::alignment::{self, DragAxis};

/// The modifier keys that change a gesture. `ctrl` is the physical Control key or egui's `command` (Cmd on a Mac).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Keys {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Keys {
    pub(crate) fn of(m: Modifiers) -> Self {
        Keys {
            shift: m.shift,
            alt: m.alt,
            ctrl: m.ctrl || m.command,
        }
    }
    /// Shift: a straight line (or a square, or 15° turns, depending on the gesture).
    pub(crate) fn constrain(self) -> bool {
        self.shift
    }
    /// Alt or Ctrl: no optional snapping, for a gesture where Alt has no other meaning.
    pub(crate) fn free(self) -> bool {
        self.alt || self.ctrl
    }
    /// Whether the optional snapping is suspended under `policy`.
    pub(crate) fn bypass(self, policy: Policy) -> bool {
        match policy {
            Policy::Point => self.free(),
            Policy::CentreBox => self.ctrl,
        }
    }
}

/// Which keys suspend snapping for a gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    /// Alt or Ctrl suspends snapping (points, lines, radial shapes, moves).
    Point,
    /// Alt draws or resizes from the centre and keeps snapping; only Ctrl suspends it (rectangle, ellipse, selection resize).
    CentreBox,
}

/// A resolved point and the object snap point it is on, if it jumped to one (None for the grid or a free point).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Resolved {
    pub p: [f64; 2],
    pub hit: Option<Hit>,
}

impl Resolved {
    pub(crate) fn raw(p: [f64; 2]) -> Self {
        Resolved { p, hit: None }
    }
}

/// An unconstrained point: the object snap point within reach, else the grid, else the point itself. `bypass` leaves it raw.
pub(crate) fn resolve_point(app: &App, raw: [f64; 2], bypass: bool) -> Resolved {
    if bypass {
        return Resolved::raw(raw);
    }
    if let Some(h) = app.object_snap(raw) {
        return Resolved {
            p: h.p,
            hit: Some(h),
        };
    }
    Resolved::raw(app.grid_snap(raw))
}

/// The point on an edge of a shape or of the stock within reach of `p`, if object snap is on: the nearest one or, with `held` (0 for
/// X, 1 for Y), the one where the line that keeps that coordinate crosses the edge. For the Measure tool, after [`resolve_point`]
/// found no snap point: drawing onto any point of an edge would take the grid away near every shape.
pub(crate) fn edge_snap(app: &App, p: [f64; 2], held: Option<usize>) -> Option<Hit> {
    let snap = &app.canvas.snap;
    if !snap.osnap_on {
        return None;
    }
    let loops = app.snap_shapes([p[0], p[1], p[0], p[1]]).into_iter();
    let st = &app.doc.data().stock;
    let stock = (st.w, st.h);
    match held {
        None => crate::osnap::edge(loops, stock, p, snap.tol_mm),
        Some(held) => crate::osnap::edge_across(loops, stock, p, held, snap.tol_mm),
    }
}

/// A point constrained by Shift to the nearest of eight directions through `anchor`. The direction is chosen from the raw offset;
/// then only the free coordinate follows the grid (horizontal and vertical keep the fixed coordinate exactly, a diagonal keeps its
/// slope of ±1). Object snap points off the line are not used, so no marker is claimed.
pub(crate) fn resolve_directional(
    app: &App,
    anchor: [f64; 2],
    raw: [f64; 2],
    bypass: bool,
) -> Resolved {
    let (d, axis) = alignment::constrain([raw[0] - anchor[0], raw[1] - anchor[1]]);
    let t = [anchor[0] + d[0], anchor[1] + d[1]];
    if bypass {
        return Resolved::raw(t);
    }
    Resolved::raw(constrained_grid(app, t, axis))
}

/// A point already on a constrained line, moved along it onto the grid: only the coordinate that moves snaps.
pub(crate) fn constrained_grid(app: &App, t: [f64; 2], axis: DragAxis) -> [f64; 2] {
    let g = app.grid_snap(t);
    match axis {
        DragAxis::Horizontal => [g[0], t[1]],
        DragAxis::Vertical => [t[0], g[1]],
        DragAxis::Diagonal => {
            let m = g[0] - t[0];
            [g[0], t[1] + m]
        }
        DragAxis::AntiDiagonal => {
            let m = g[0] - t[0];
            [g[0], t[1] - m]
        }
    }
}

/// A moved reference point (a clamp's corner, the model's corner, the backdrop's corner, the rotation centre): it keeps the offset
/// at which it was grabbed. Shift keeps it on a straight line through where it started; Alt or Ctrl moves it freely.
pub(crate) fn resolve_translation(
    app: &App,
    orig: [f64; 2],
    start: [f64; 2],
    cur: [f64; 2],
    keys: Keys,
) -> Resolved {
    let raw = [orig[0] + cur[0] - start[0], orig[1] + cur[1] - start[1]];
    if keys.constrain() {
        resolve_directional(app, orig, raw, keys.free())
    } else {
        resolve_point(app, raw, keys.free())
    }
}

/// Whether two points are the same within the precision the drawing is stored at.
pub(crate) fn same_point(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// A pointer position in the drawing and the keys held with it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub w: [f64; 2],
    pub keys: Keys,
}

/// The pointer and the keys of one frame of the canvas.
///
/// - `press`: where the primary button went down and the keys held then. egui reports a drag only once the pointer has moved a few
///   pixels, often frames later; the anchor of a gesture is resolved from this sample, not from the keys at that later frame.
/// - `keys`: the keys for this frame: those of a primary button event in it, else the keys held now. On the frame of the release they
///   are the release event's keys, so a key let go in the same frame does not change the shape that was previewed.
/// - `pointer`: the pointer position, on the frame of the release where the button came up. `mods` are the same keys as egui reports them, for the shortcuts that are not about
///   snapping (Ctrl-click cycles overlapping shapes, which is the physical Control key only).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameInput {
    pub press: Option<Sample>,
    pub keys: Keys,
    pub mods: Modifiers,
    pub pointer: Option<[f64; 2]>,
}

impl FrameInput {
    /// Reads the frame's input; keeps the press sample in `app.canvas.press` until the button is up again.
    pub(crate) fn read(ctx: &egui::Context, app: &mut App, view: &View, rect: Rect) -> Self {
        let (press_ev, release_ev, frame_mods, latest, primary_down) = ctx.input(|i| {
            let mut press = None;
            let mut release = None;
            for e in &i.events {
                if let egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                } = e
                {
                    if *pressed {
                        press = Some((*pos, *modifiers));
                    } else {
                        release = Some((*pos, *modifiers));
                    }
                }
            }
            (
                press,
                release,
                i.modifiers,
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
            )
        });
        if let Some((pos, m)) = press_ev.filter(|(pos, _)| rect.contains(*pos)) {
            app.canvas.press = Some((view.s2w(pos), m));
        }
        let press = app.canvas.press.map(|(w, m)| Sample {
            w,
            keys: Keys::of(m),
        });
        let release = release_ev.map(|(pos, m)| Sample {
            w: view.s2w(pos),
            keys: Keys::of(m),
        });
        // the keys of the last primary button event of the frame win over the keys held now (a key-up can arrive with the mouse-up)
        let event_mods = release_ev.map(|r| r.1).or(press_ev.map(|p| p.1));
        let mods = event_mods.unwrap_or(frame_mods);
        let keys = Keys::of(mods);
        let pointer = release.map(|r| r.w).or_else(|| latest.map(|p| view.s2w(p)));
        // nothing is held any more (released, or the button went up outside the window): forget the press
        if release_ev.is_some() || (!primary_down && press_ev.is_none()) {
            app.canvas.press = None;
        }
        FrameInput {
            press,
            keys,
            mods,
            pointer,
        }
    }

    /// The anchor sample of a drag that egui reports as started in this frame: the stored press, else the press origin with the
    /// current keys.
    pub(crate) fn drag_origin(&self, ctx: &egui::Context, view: &View) -> Option<Sample> {
        self.press.or_else(|| {
            ctx.input(|i| i.pointer.press_origin()).map(|p| Sample {
                w: view.s2w(p),
                keys: self.keys,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with(grid: Option<f64>, osnap: bool) -> App {
        let mut a = App::new(None);
        a.edit(None, |d| d.loops.clear());
        a.canvas.snap.snap_on = grid.is_some();
        a.canvas.snap.snap_mm = grid.unwrap_or(1.0);
        a.canvas.snap.osnap_on = osnap;
        a.canvas.snap.tol_mm = 0.5;
        a
    }
    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn the_keys_decode_the_same_way_everywhere() {
        let k = Keys::of(Modifiers::SHIFT);
        assert!(k.constrain() && !k.free());
        for m in [
            Modifiers::ALT,
            Modifiers::CTRL,
            Modifiers::COMMAND,
            Modifiers::MAC_CMD | Modifiers::COMMAND,
            Modifiers::ALT | Modifiers::CTRL,
        ] {
            assert!(Keys::of(m).free(), "{m:?}");
            assert!(Keys::of(m).bypass(Policy::Point), "{m:?}");
        }
        assert!(!Keys::of(Modifiers::NONE).free());
        // where Alt means "from the centre", only Ctrl suspends snapping
        assert!(!Keys::of(Modifiers::ALT).bypass(Policy::CentreBox));
        assert!(!Keys::of(Modifiers::ALT | Modifiers::SHIFT).bypass(Policy::CentreBox));
        assert!(Keys::of(Modifiers::ALT | Modifiers::CTRL).bypass(Policy::CentreBox));
        assert!(Keys::of(Modifiers::COMMAND).bypass(Policy::CentreBox));
    }

    // S01-S04
    #[test]
    fn a_point_snaps_to_an_object_then_the_grid_and_the_keys_leave_it_raw() {
        let raw = [107.4, 104.2];
        let a = app_with(Some(1.0), false);
        let r = resolve_point(&a, raw, false);
        assert!(near(r.p, [107.0, 104.0]) && r.hit.is_none(), "{r:?}");
        // an off-grid drill point within reach beats the grid
        let mut a = app_with(Some(1.0), true);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_point([107.35, 104.15], None)]
        });
        let r = resolve_point(&a, raw, false);
        assert!(near(r.p, [107.35, 104.15]), "{r:?}");
        assert!(r
            .hit
            .is_some_and(|h| near(h.p, r.p) && h.kind == crate::osnap::Kind::Centre));
        // the toggles are independent
        a.canvas.snap.snap_on = false;
        assert!(near(resolve_point(&a, raw, false).p, [107.35, 104.15]));
        a.canvas.snap.osnap_on = false;
        assert!(near(resolve_point(&a, raw, false).p, raw));
        a.canvas.snap.snap_on = true;
        assert!(near(resolve_point(&a, raw, false).p, [107.0, 104.0]));
        // Alt, Ctrl, Cmd: the raw point and no marker; the settings are unchanged
        a.canvas.snap.osnap_on = true;
        for m in [
            Modifiers::ALT,
            Modifiers::CTRL,
            Modifiers::COMMAND,
            Modifiers::ALT | Modifiers::CTRL,
        ] {
            let r = resolve_point(&a, raw, Keys::of(m).free());
            assert!(near(r.p, raw) && r.hit.is_none(), "{m:?}");
        }
        assert!(a.canvas.snap.snap_on && a.canvas.snap.osnap_on);
    }

    // S05-S08
    #[test]
    fn shift_holds_the_line_and_only_the_free_coordinate_follows_the_grid() {
        let a = app_with(Some(1.0), false);
        let anchor = [100.2, 100.3];
        let r = resolve_directional(&a, anchor, [109.9, 101.4], false);
        assert!(near(r.p, [110.0, 100.3]), "{r:?}");
        let r = resolve_directional(&a, anchor, [109.9, 101.4], true);
        assert!(near(r.p, [109.9, 100.3]) && r.hit.is_none(), "{r:?}");
        // every sector, both signs, and the 22.5° boundary: the direction is the one `alignment::constrain` picks, and the grid never
        // breaks the slope or the fixed coordinate
        for k in 0..32 {
            let ang = k as f64 * std::f64::consts::TAU / 32.0 + 0.01;
            let raw = [anchor[0] + 7.3 * ang.cos(), anchor[1] + 7.3 * ang.sin()];
            let (d, axis) = alignment::constrain([raw[0] - anchor[0], raw[1] - anchor[1]]);
            let r = resolve_directional(&a, anchor, raw, false);
            let (dx, dy) = (r.p[0] - anchor[0], r.p[1] - anchor[1]);
            match axis {
                DragAxis::Horizontal => {
                    assert!(dy.abs() < 1e-9 && (r.p[0] - r.p[0].round()).abs() < 1e-9)
                }
                DragAxis::Vertical => {
                    assert!(dx.abs() < 1e-9 && (r.p[1] - r.p[1].round()).abs() < 1e-9)
                }
                DragAxis::Diagonal => assert!((dx - dy).abs() < 1e-9),
                DragAxis::AntiDiagonal => assert!((dx + dy).abs() < 1e-9),
            }
            // the same side of the anchor as the unsnapped constrained point
            assert!(dx * d[0] >= -1.0 && dy * d[1] >= -1.0, "{k}: {r:?} {d:?}");
        }
        // a zero offset stays on the anchor's line
        let r = resolve_directional(&a, anchor, anchor, false);
        assert!((r.p[1] - anchor[1]).abs() < 1e-9);
        // an object snap point off the line is not claimed
        let mut a = app_with(Some(1.0), true);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_point([109.9, 101.4], None)]
        });
        let r = resolve_directional(&a, anchor, [109.9, 101.4], false);
        assert!(
            r.hit.is_none() && (r.p[1] - anchor[1]).abs() < 1e-9,
            "{r:?}"
        );
    }

    // S11
    #[test]
    fn inch_grids_custom_grids_and_negative_coordinates() {
        let a = app_with(Some(25.4 / 32.0), false);
        let r = resolve_point(&a, [-3.0, 10.0], false);
        assert!(
            (r.p[0] / (25.4 / 32.0) - (r.p[0] / (25.4 / 32.0)).round()).abs() < 1e-9
                && r.p[0] < 0.0
        );
        let a = app_with(Some(2.5), false);
        assert!(near(resolve_point(&a, [-3.6, 4.0], false).p, [-2.5, 5.0]));
    }

    #[test]
    fn a_translation_keeps_the_grab_offset() {
        let a = app_with(Some(1.0), false);
        // the corner is at (10.3, 20.6) and was grabbed 5 mm to its right
        let r = resolve_translation(
            &a,
            [10.3, 20.6],
            [15.3, 20.6],
            [20.0, 23.9],
            Keys::default(),
        );
        assert!(near(r.p, [15.0, 24.0]), "{r:?}");
        let r = resolve_translation(
            &a,
            [10.3, 20.6],
            [15.3, 20.6],
            [20.0, 21.9],
            Keys::of(Modifiers::SHIFT),
        );
        assert!(near(r.p, [15.0, 20.6]), "{r:?}");
        let r = resolve_translation(
            &a,
            [10.3, 20.6],
            [15.3, 20.6],
            [20.0, 21.9],
            Keys::of(Modifiers::SHIFT | Modifiers::ALT),
        );
        assert!(
            near(r.p, [15.0, 20.6]) && (r.p[0] - 15.0).abs() < 1e-9,
            "{r:?}"
        );
        let r = resolve_translation(
            &a,
            [10.3, 20.6],
            [15.3, 20.6],
            [20.04, 23.9],
            Keys::of(Modifiers::CTRL),
        );
        assert!(near(r.p, [15.04, 23.9]), "{r:?}");
    }
}
