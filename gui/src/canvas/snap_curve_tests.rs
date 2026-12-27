//! Snapping to native curve shapes (CV2d increment 3) through the whole canvas: the Line and Path tools jump to the
//! points of the contour (nodes, arc centres, midpoints, quadrants), never to a vertex of its flattened points, and the
//! marker shows the point that was used.
// in a cfg(test) module of its own, so the source lints read it as test code
#[cfg(test)]
mod cases {
    use super::super::*;
    use crate::osnap::Kind;
    use patiocnc_core::curve::Contour;

    struct Rig {
        app: App,
        ctx: egui::Context,
        t: f64,
    }

    /// Screen position of a point of the drawing: 2 px per mm, world (x, y) at screen (2x + 8, 708 - 2y).
    fn at(x: f64, y: f64) -> Pos2 {
        Pos2::new((2.0 * x + 8.0) as f32, (708.0 - 2.0 * y) as f32)
    }

    fn near(a: [f64; 2], b: [f64; 2], tol: f64) -> bool {
        (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() <= tol
    }

    /// A slot: a line along the bottom from (50, 50) to (250, 50), a half circle of radius 50 about (250, 100), a line back
    /// along the top and a half circle about (50, 100). Its flattening has many vertices along the arcs.
    fn slot() -> Contour {
        Contour::new([50.0, 50.0])
            .line([250.0, 50.0])
            .arc([250.0, 150.0], 1.0)
            .line([50.0, 150.0])
            .arc([50.0, 50.0], 1.0)
            .close()
            .expect("closes")
    }

    impl Rig {
        /// The slot as a native shape, object snap on, the 1 mm grid on, at 2 px per mm (reach 5 mm).
        fn new() -> Self {
            let mut app = App::new(None);
            app.edit(None, |d| {
                d.loops.clear();
                d.stock.w = 400.0;
                d.stock.h = 300.0;
            });
            app.add_contour(slot());
            app.doc.set_selection(Default::default());
            app.canvas.snap.snap_on = true;
            app.canvas.snap.snap_mm = 1.0;
            app.canvas.snap.osnap_on = true;
            app.canvas.fit_pending = false;
            app.canvas.view_touched = true;
            app.canvas.scale = 2.0;
            app.canvas.offset = Vec2::new(0.0, 700.0);
            Self {
                app,
                ctx: egui::Context::default(),
                t: 0.0,
            }
        }
        fn frame(&mut self, events: Vec<egui::Event>) {
            self.t += 0.1;
            let _ = crate::headless::run_ui(
                &self.ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    time: Some(self.t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| canvas(ui, &mut self.app));
                },
            );
        }
        fn hover(&mut self, p: Pos2) {
            self.frame(vec![egui::Event::PointerMoved(p)]);
            self.frame(vec![]);
        }
        fn click(&mut self, p: Pos2) {
            self.hover(p);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            self.frame(vec![]);
            self.t += 1.0;
        }
        /// What the marker shows with the pointer resting at (x, y).
        fn marker_at(&mut self, x: f64, y: f64) -> Option<crate::osnap::Hit> {
            self.hover(at(x, y));
            self.app.canvas.snap_hit.get()
        }
    }

    /// The Line tool's points land on a node, an arc's centre, a line's midpoint and an arc's quadrant, each with its marker.
    #[test]
    fn the_line_tool_snaps_to_the_points_of_a_curve() {
        let mut r = Rig::new();
        r.app.choose_tool(Mode::Line);
        for (pointer, want, kind) in [
            ([251.6, 98.7], [250.0, 100.0], Kind::Centre),
            ([248.8, 51.3], [250.0, 50.0], Kind::Node),
            ([151.4, 48.9], [150.0, 50.0], Kind::Midpoint),
            ([-1.3, 101.2], [0.0, 100.0], Kind::Midpoint),
        ] {
            let hit = r.marker_at(pointer[0], pointer[1]);
            assert!(
                hit.is_some_and(|h| h.kind == kind && near(h.p, want, 1e-9)),
                "{pointer:?}: {hit:?}"
            );
            r.click(at(pointer[0], pointer[1]));
            let last = *r.app.canvas.poly.last().expect("a point placed");
            assert!(near(last, want, 1e-9), "{pointer:?}: placed at {last:?}");
        }
        assert_eq!(r.app.canvas.poly.len(), 4);
    }

    /// The Measure tool lands on the arc itself, not on a chord of its flattened points.
    #[test]
    fn measuring_lands_on_the_arc() {
        let mut r = Rig::new();
        r.app.choose_tool(Mode::Measure);
        // 1 mm outside the right half circle (radius 50 about (250, 100)), away from its ends and its quadrant point
        for deg in [-50.0_f64, -31.7, 23.4, 58.9] {
            let (s, c) = deg.to_radians().sin_cos();
            let hit = r.marker_at(250.0 + 51.0 * c, 100.0 + 51.0 * s);
            assert!(
                hit.is_some_and(|h| h.kind == Kind::Edge
                    && ((h.p[0] - 250.0).hypot(h.p[1] - 100.0) - 50.0).abs() < 1e-9),
                "{deg}: {hit:?}"
            );
        }
    }

    /// Where an arc is furthest out (left, right, up or down) is offered as a quadrant point when it lies on the arc and is
    /// not one of its ends.
    #[test]
    fn an_arcs_quadrant_point_is_offered() {
        let mut r = Rig::new();
        // a three-quarter arc about (100, 250) from its bottom round by the right and the top to its left
        let b = (3.0 * std::f64::consts::PI / 8.0).tan();
        r.app
            .add_contour(Contour::new([100.0, 200.0]).arc([50.0, 250.0], b));
        r.app.doc.set_selection(Default::default());
        r.app.choose_tool(Mode::Line);
        let hit = r.marker_at(151.2, 249.0);
        assert!(
            hit.is_some_and(|h| h.kind == Kind::Quadrant && near(h.p, [150.0, 250.0], 1e-9)),
            "{hit:?}"
        );
        let hit = r.marker_at(99.0, 301.3);
        assert!(
            hit.is_some_and(|h| h.kind == Kind::Quadrant && near(h.p, [100.0, 300.0], 1e-9)),
            "{hit:?}"
        );
    }

    /// A vertex of the flattening between the curve's own points is not a snap point: the pointer near one goes to the grid,
    /// with no marker, and zoomed in no middle of the flattening's chords is offered either. (Before increment 3 those
    /// middles were offered as midpoints once the chords were three reaches long, and the slot's nodes, where a line meets
    /// an arc without turning, were not offered at all.)
    #[test]
    fn a_vertex_of_the_flattening_is_not_snapped_to() {
        let mut r = Rig::new();
        let l = r.app.doc.data().loops[0].clone();
        assert!(l.is_native());
        // the vertex of the flattening nearest 45° below the right arc's centre: far from every point of the contour
        let want = [250.0 + 50.0 * 0.5_f64.sqrt(), 100.0 - 50.0 * 0.5_f64.sqrt()];
        let pts: Vec<[f64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|c| [c[0] as f64 / shapes::S, c[1] as f64 / shapes::S])
            .collect();
        let d = |p: &[f64; 2]| (p[0] - want[0]).hypot(p[1] - want[1]);
        let k = (0..pts.len())
            .min_by(|&a, &b| d(&pts[a]).total_cmp(&d(&pts[b])))
            .expect("points");
        let (v, next) = (pts[k], pts[(k + 1) % pts.len()]);
        assert!(near(v, want, 1.0), "{v:?}");
        r.app.choose_tool(Mode::Line);
        let pointer = [v[0] + 0.3, v[1] + 0.2];
        assert!(
            r.marker_at(pointer[0], pointer[1]).is_none(),
            "no marker at a vertex of the flattening"
        );
        r.click(at(pointer[0], pointer[1]));
        let placed = r.app.canvas.poly[0];
        assert!(
            near(placed, [placed[0].round(), placed[1].round()], 1e-9),
            "on the grid, not on the vertex: {placed:?}"
        );
        // zoomed in to 40 px per mm (a reach of 0.25 mm), where the flattening's chords (about 1.4 mm) are long enough
        // that a polyline of the same points offers their middles: the curve offers none of them
        r.app.canvas.snap.tol_mm = 0.25;
        let chord_mid = [(v[0] + next[0]) / 2.0 + 0.05, (v[1] + next[1]) / 2.0];
        for p in [pointer, chord_mid] {
            assert!(
                r.app.object_snap(p).is_none(),
                "{p:?}: {:?}",
                r.app.object_snap(p)
            );
        }
        let mut legacy = l.clone();
        legacy.drop_native();
        assert!(!legacy.is_native());
        let hit = crate::osnap::find_in(
            [legacy].iter(),
            &[[0.0, 0.0, 400.0, 300.0]],
            chord_mid,
            0.25,
        );
        assert!(
            hit.is_some_and(|h| h.kind == Kind::Midpoint),
            "the polyline is unchanged: a chord's middle, {hit:?}"
        );
    }

    /// The Path tool places its nodes through the same snapping: on a curve's arc centre and node.
    #[test]
    fn the_path_tool_snaps_to_the_points_of_a_curve() {
        let mut r = Rig::new();
        r.app.choose_tool(Mode::Path);
        r.click(at(51.3, 98.6));
        r.click(at(48.7, 151.2));
        let nodes: Vec<[f64; 2]> = r.app.canvas.pen.nodes.iter().map(|n| n.p).collect();
        assert_eq!(nodes.len(), 2, "{nodes:?}");
        assert!(near(nodes[0], [50.0, 100.0], 1e-9), "{nodes:?}");
        assert!(near(nodes[1], [50.0, 150.0], 1e-9), "{nodes:?}");
        assert_eq!(
            r.app.canvas.snap_hit.get().map(|h| h.kind),
            Some(Kind::Node)
        );
    }
}
