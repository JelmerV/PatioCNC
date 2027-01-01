//! Snapping and the drag keys through the whole canvas: frames of pointer and key events in, shapes and markers out.
//! The ids in the comments (P01, S04, ...) are the cases of the canvas snapping specification.
// in a cfg(test) module of its own, so the source lints read it as test code
#[cfg(test)]
mod cases {
    use super::super::snap::*;
    use super::super::*;
    use crate::app::DrawKind;

    struct Rig {
        app: App,
        ctx: egui::Context,
        t: f64,
    }

    /// Screen position of a point of the drawing: 2 px per mm, world (x, y) at screen (2x + 8, 708 - 2y) (the panel's 8 px margin).
    fn at(x: f64, y: f64) -> Pos2 {
        Pos2::new((2.0 * x + 8.0) as f32, (708.0 - 2.0 * y) as f32)
    }
    fn near(a: [f64; 2], b: [f64; 2], tol: f64) -> bool {
        (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() <= tol
    }
    const NONE: Modifiers = Modifiers::NONE;

    impl Rig {
        /// Snapping to the 1 mm grid, object snap off, the drawing empty.
        fn new() -> Self {
            let mut app = App::new(None);
            app.edit(None, |d| d.loops.clear());
            app.canvas.snap.snap_on = true;
            app.canvas.snap.snap_mm = 1.0;
            app.canvas.snap.osnap_on = false;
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
        fn frame(&mut self, events: Vec<egui::Event>, modifiers: Modifiers) {
            self.t += 0.1;
            let _ = crate::headless::run_ui(
                &self.ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    time: Some(self.t),
                    events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                        .chain(events)
                        .collect(),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| canvas(ui, &mut self.app));
                },
            );
        }
        fn press(&mut self, p: Pos2, m: Modifiers) {
            self.frame(vec![egui::Event::PointerMoved(p)], m);
            self.frame(
                vec![egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: m,
                }],
                m,
            );
        }
        fn moved(&mut self, p: Pos2, m: Modifiers) {
            self.frame(vec![egui::Event::PointerMoved(p)], m);
        }
        /// The pointer resting at `p` (two frames: egui knows what is hovered from the frame before).
        fn hover(&mut self, p: Pos2, m: Modifiers) {
            self.moved(p, m);
            self.frame(vec![], m);
        }
        /// The button comes up at `p` with the keys `m` in the release event, while the frame itself already has the keys up.
        fn release(&mut self, p: Pos2, m: Modifiers) {
            self.frame(
                vec![egui::Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: m,
                }],
                NONE,
            );
            self.frame(vec![], NONE);
        }
        /// A drag with the same keys throughout.
        fn drag(&mut self, a: Pos2, b: Pos2, m: Modifiers) {
            self.press(a, m);
            self.moved(a + (b - a) * 0.5, m);
            self.moved(b, m);
            self.release(b, m);
        }
        fn click(&mut self, p: Pos2, m: Modifiers) {
            self.press(p, m);
            self.release(p, m);
            // past the double-click time
            self.t += 1.0;
        }
        fn centres(&self) -> Vec<[f64; 2]> {
            self.app
                .doc
                .data()
                .loops
                .iter()
                .filter_map(draw::point_centre)
                .collect()
        }
        fn bolt_circle(&mut self, n: f64) {
            self.app.canvas.mode = Mode::Point;
            self.app.canvas.shapes.point_ring = true;
            self.app.canvas.shapes.point_grid = false;
            self.app.canvas.shapes.point_count = n;
            self.app.canvas.shapes.point_sweep = 360.0;
        }
    }

    // P01
    #[test]
    fn the_first_hole_of_a_bolt_circle_is_on_the_snapped_end_point() {
        let mut r = Rig::new();
        r.bolt_circle(6.0);
        r.drag(at(100.0, 100.0), at(107.4, 104.2), NONE);
        let c = r.centres();
        assert_eq!(c.len(), 6, "six holes");
        assert!(
            near(c[0], [107.0, 104.0], 1e-3),
            "first hole on the grid point: {:?}",
            c[0]
        );
        for (k, p) in c.iter().enumerate() {
            let (dx, dy) = (p[0] - 100.0, p[1] - 100.0);
            assert!(
                (dx.hypot(dy) - 65f64.sqrt()).abs() < 2e-3,
                "radius sqrt(65): {k} {p:?}"
            );
            let a = dy.atan2(dx) - 4f64.atan2(7.0);
            let step = (a.to_degrees() / 60.0).rem_euclid(6.0);
            assert!((step - step.round()).abs() < 1e-3, "60° apart: {k} {step}");
        }
        assert!(
            r.app.doc.selection().is_empty() && r.app.canvas.mode == Mode::Point,
            "the point tool stays"
        );
        // one undo takes the whole ring away
        r.app.do_undo();
        assert!(r.app.doc.data().loops.is_empty());
    }

    // P02
    #[test]
    fn a_bolt_circle_snaps_its_centre_and_first_hole_to_objects() {
        let mut r = Rig::new();
        r.app.canvas.snap.osnap_on = true;
        r.app.edit(None, |d| {
            d.loops = vec![
                shapes::new_point([80.33, 90.27], None),
                shapes::new_point([95.61, 97.12], None),
            ]
        });
        r.bolt_circle(4.0);
        r.drag(at(80.5, 90.5), at(95.5, 97.0), NONE);
        let c: Vec<_> = r.centres().into_iter().skip(2).collect();
        assert_eq!(c.len(), 4);
        assert!(
            near(c[0], [95.61, 97.12], 2e-3),
            "first hole on the drill point: {:?}",
            c[0]
        );
        let mid = [(c[0][0] + c[2][0]) / 2.0, (c[0][1] + c[2][1]) / 2.0];
        assert!(
            near(mid, [80.33, 90.27], 2e-3),
            "centre on the other drill point: {mid:?}"
        );
    }

    // P03, S04
    #[test]
    fn alt_or_ctrl_draws_a_bolt_circle_off_the_grid() {
        for m in [Modifiers::ALT, Modifiers::CTRL, Modifiers::COMMAND] {
            let mut r = Rig::new();
            r.bolt_circle(6.0);
            r.drag(at(100.0, 100.0), at(107.4, 104.2), m);
            let c = r.centres();
            assert_eq!(c.len(), 6);
            assert!(
                near(c[0], [107.4, 104.2], 2e-3),
                "{m:?}: first hole where the pointer is: {:?}",
                c[0]
            );
            assert!(r.app.canvas.snap.snap_on, "the setting is not touched");
        }
    }

    // P04
    #[test]
    fn shift_puts_the_first_hole_on_one_of_eight_directions_not_straight_up() {
        for (end, want) in [
            ((110.3, 101.9), [110.0, 100.0]),
            ((101.2, 92.6), [100.0, 93.0]),
            ((106.2, 105.9), [106.0, 106.0]),
            ((94.1, 105.8), [94.0, 106.0]),
        ] {
            let mut r = Rig::new();
            r.bolt_circle(3.0);
            r.drag(at(100.0, 100.0), at(end.0, end.1), Modifiers::SHIFT);
            let c = r.centres();
            assert!(
                near(c[0], want, 2e-3),
                "{end:?}: first hole {:?}, want {want:?}",
                c[0]
            );
        }
        // with Alt as well: still on the line, off the grid
        let mut r = Rig::new();
        r.bolt_circle(3.0);
        r.drag(
            at(100.0, 100.0),
            at(110.3, 101.9),
            Modifiers::SHIFT | Modifiers::ALT,
        );
        assert!(
            near(r.centres()[0], [110.3, 100.0], 2e-3),
            "{:?}",
            r.centres()[0]
        );
    }

    // P04: the preview, the readout and the commit agree
    #[test]
    fn the_preview_and_the_shape_made_are_one_reading_of_the_drag() {
        let mut r = Rig::new();
        r.bolt_circle(5.0);
        r.press(at(100.0, 100.0), NONE);
        r.moved(at(103.0, 101.0), NONE);
        r.moved(at(110.3, 101.9), Modifiers::SHIFT);
        let Drag::Draw { start, kind } = r.app.canvas.drag else {
            panic!("drawing")
        };
        assert_eq!(kind, DrawKind::BoltCircle);
        let e = draw::evaluate(
            &r.app,
            kind,
            start,
            [110.3, 101.9],
            Keys::of(Modifiers::SHIFT),
        );
        assert!(near(e.active.p, [110.0, 100.0], 1e-9));
        assert_eq!(e.hud, draw::DrawHud::Holes { n: 5, radius: 10.0 });
        let previewed: Vec<_> = e.loops.iter().filter_map(draw::point_centre).collect();
        r.release(at(110.3, 101.9), Modifiers::SHIFT);
        assert_eq!(r.centres(), previewed);
    }

    // P05
    #[test]
    fn sweeps_single_holes_and_a_zero_radius() {
        let mut r = Rig::new();
        r.bolt_circle(4.0);
        r.app.canvas.shapes.point_sweep = 180.0;
        r.drag(at(100.0, 100.0), at(110.0, 100.0), NONE);
        let c = r.centres();
        assert_eq!(c.len(), 4);
        assert!(
            near(c[3], [90.0, 100.0], 2e-3),
            "the last hole ends the half circle: {:?}",
            c[3]
        );
        let mut r = Rig::new();
        r.bolt_circle(1.0);
        r.drag(at(100.0, 100.0), at(110.0, 100.0), NONE);
        assert_eq!(r.centres().len(), 1);
        // a drag that snaps back onto its centre makes nothing
        let mut r = Rig::new();
        r.bolt_circle(6.0);
        r.drag(at(100.0, 100.0), at(100.3, 100.2), NONE);
        assert!(r.app.doc.data().loops.is_empty());
    }

    // P06
    #[test]
    fn a_grid_of_points_snaps_its_corners_and_shift_makes_the_footprint_square() {
        let grid = |cols: f64, rows: f64| {
            let mut r = Rig::new();
            r.app.canvas.mode = Mode::Point;
            r.app.canvas.shapes.point_grid = true;
            r.app.canvas.shapes.grid_cols = cols;
            r.app.canvas.shapes.grid_rows = rows;
            r
        };
        let mut r = grid(3.0, 2.0);
        r.drag(at(100.2, 99.8), at(120.4, 110.3), NONE);
        let c = r.centres();
        assert_eq!(c.len(), 6);
        assert!(
            near(c[0], [100.0, 100.0], 2e-3)
                && near(c[5], [120.0, 110.0], 2e-3)
                && near(c[1], [110.0, 100.0], 2e-3),
            "{c:?}"
        );
        // the other way round
        let mut r = grid(3.0, 2.0);
        r.drag(at(120.4, 110.3), at(100.2, 99.8), NONE);
        assert!(
            near(r.centres()[0], [120.0, 110.0], 2e-3)
                && near(r.centres()[5], [100.0, 100.0], 2e-3)
        );
        // Shift: a square footprint (the larger extent), not a square pitch
        let mut r = grid(3.0, 2.0);
        r.drag(at(100.0, 100.0), at(120.4, 110.3), Modifiers::SHIFT);
        let c = r.centres();
        assert!(near(c[5], [120.0, 120.0], 2e-3), "{c:?}");
        // Alt: off the grid
        let mut r = grid(3.0, 2.0);
        r.drag(at(100.0, 100.0), at(120.4, 110.3), Modifiers::ALT);
        assert!(near(r.centres()[5], [120.4, 110.3], 2e-3));
        // a single row is fine with no height; two rows on top of each other are not made
        let mut r = grid(4.0, 1.0);
        r.drag(at(100.0, 100.0), at(130.0, 100.2), NONE);
        assert_eq!(r.centres().len(), 4);
        let mut r = grid(4.0, 2.0);
        r.drag(at(100.0, 100.0), at(130.0, 100.2), NONE);
        assert!(r.centres().is_empty(), "rows would coincide");
    }

    // P07
    #[test]
    fn the_first_corner_of_a_polygon_or_star_is_on_the_end_point() {
        for star in [false, true] {
            let mut r = Rig::new();
            r.app.canvas.mode = Mode::Polygon;
            r.app.canvas.shapes.poly_sides = 5.0;
            r.app.canvas.shapes.poly_star = star;
            r.app.canvas.shapes.poly_inner = 50.0;
            r.drag(at(100.0, 100.0), at(107.4, 104.2), NONE);
            let l = &r.app.doc.data().loops[0];
            let first = [l.pts[0] as f64 / shapes::S, l.pts[1] as f64 / shapes::S];
            assert!(near(first, [107.0, 104.0], 2e-3), "star {star}: {first:?}");
            assert_eq!(r.app.canvas.mode, Mode::Select);
        }
        // Shift: straight across, no longer straight up
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Polygon;
        r.app.canvas.shapes.poly_sides = 6.0;
        r.app.canvas.shapes.poly_star = false;
        r.drag(at(100.0, 100.0), at(110.3, 101.9), Modifiers::SHIFT);
        let l = &r.app.doc.data().loops[0];
        assert!(near(
            [l.pts[0] as f64 / shapes::S, l.pts[1] as f64 / shapes::S],
            [110.0, 100.0],
            2e-3
        ));
    }

    // P08
    #[test]
    fn circles_rectangles_and_ellipses_follow_their_keys() {
        let bb = |r: &Rig| shapes::bbox(r.app.doc.data().loops.last().unwrap()).unwrap();
        // circle from its centre: snapped radius point; Shift: eight directions; Alt: free
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Ellipse;
        r.app.canvas.shapes.circle_mode = true;
        r.drag(at(100.2, 100.1), at(103.2, 104.1), NONE);
        let b = bb(&r);
        assert!(
            near([b[0], b[1]], [95.0, 95.0], 2e-3) && near([b[2], b[3]], [105.0, 105.0], 2e-3),
            "{b:?}"
        );
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Ellipse;
        r.app.canvas.shapes.circle_mode = true;
        r.drag(at(100.0, 100.0), at(107.3, 101.2), Modifiers::SHIFT);
        assert!(
            ((bb(&r)[2] - bb(&r)[0]) / 2.0 - 7.0).abs() < 2e-3,
            "{:?}",
            bb(&r)
        );
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Ellipse;
        r.app.canvas.shapes.circle_mode = true;
        r.drag(at(100.0, 100.0), at(107.3, 100.0), Modifiers::ALT);
        assert!(((bb(&r)[2] - bb(&r)[0]) / 2.0 - 7.3).abs() < 2e-3);
        // rectangle in all four directions
        for (end, want) in [
            ((120.3, 110.4), [100.0, 100.0, 120.0, 110.0]),
            ((79.6, 110.4), [80.0, 100.0, 100.0, 110.0]),
            ((79.6, 89.6), [80.0, 90.0, 100.0, 100.0]),
            ((120.3, 89.6), [100.0, 90.0, 120.0, 100.0]),
        ] {
            let mut r = Rig::new();
            r.app.canvas.mode = Mode::Rect;
            r.drag(at(100.0, 100.0), at(end.0, end.1), NONE);
            let b = bb(&r);
            assert!(
                b.iter().zip(want).all(|(a, w)| (a - w).abs() < 2e-3),
                "{end:?}: {b:?}"
            );
        }
        // Alt: from the centre and still on the grid; Alt+Ctrl: from the centre, off the grid
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Rect;
        r.drag(at(100.0, 100.0), at(110.3, 105.4), Modifiers::ALT);
        let b = bb(&r);
        assert!(
            near([b[0], b[1]], [90.0, 95.0], 2e-3) && near([b[2], b[3]], [110.0, 105.0], 2e-3),
            "{b:?}"
        );
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Rect;
        r.drag(
            at(100.0, 100.0),
            at(110.3, 105.4),
            Modifiers::ALT | Modifiers::CTRL,
        );
        let b = bb(&r);
        assert!(
            near([b[2], b[3]], [110.3, 105.4], 2e-3) && near([b[0], b[1]], [89.7, 94.6], 2e-3),
            "{b:?}"
        );
        // Shift+Alt on an ellipse: a circle round the anchor
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Ellipse;
        r.app.canvas.shapes.circle_mode = false;
        r.drag(
            at(100.0, 100.0),
            at(106.3, 103.6),
            Modifiers::ALT | Modifiers::SHIFT,
        );
        let b = bb(&r);
        assert!(
            near([b[0], b[1]], [94.0, 94.0], 2e-3) && near([b[2], b[3]], [106.0, 106.0], 2e-3),
            "{b:?}"
        );
    }

    // S09, S10
    #[test]
    fn a_square_corner_that_misses_an_object_point_does_not_claim_it() {
        let mut r = Rig::new();
        r.app.canvas.snap.osnap_on = true;
        r.app.canvas.snap.tol_mm = 1.0;
        r.app.edit(None, |d| {
            d.loops = vec![shapes::new_point([120.3, 110.2], None)]
        });
        r.app.canvas.mode = Mode::Rect;
        let e = draw::evaluate(
            &r.app,
            DrawKind::Rect,
            [100.0, 100.0],
            [120.4, 110.4],
            Keys::default(),
        );
        assert!(
            e.active.hit.is_some() && near(e.b, [120.3, 110.2], 1e-9),
            "free corner uses the point"
        );
        let e = draw::evaluate(
            &r.app,
            DrawKind::Rect,
            [100.0, 100.0],
            [120.4, 110.4],
            Keys::of(Modifiers::SHIFT),
        );
        assert!(
            e.active.hit.is_none() && near(e.b, [120.0, 120.0], 1e-9),
            "square: grid instead {:?}",
            e.b
        );
        let e = draw::evaluate(
            &r.app,
            DrawKind::Rect,
            [100.0, 100.0],
            [120.4, 110.4],
            Keys::of(Modifiers::ALT),
        );
        assert!(e.active.hit.is_some(), "Alt keeps snapping for a rectangle");
        let e = draw::evaluate(
            &r.app,
            DrawKind::Rect,
            [100.0, 100.0],
            [120.4, 110.4],
            Keys::of(Modifiers::ALT | Modifiers::SHIFT | Modifiers::CTRL),
        );
        assert!(
            e.active.hit.is_none() && near(e.a, [79.6, 79.6], 1e-9),
            "Ctrl: free, and still square and centred: {:?}",
            e.a
        );
    }

    // P09
    #[test]
    fn points_text_and_lines_go_where_the_resolver_says() {
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Point;
        r.app.canvas.shapes.point_ring = false;
        r.app.canvas.shapes.point_grid = false;
        r.click(at(50.3, 60.4), NONE);
        r.click(at(70.3, 60.4), Modifiers::ALT);
        let c = r.centres();
        assert!(
            near(c[0], [50.0, 60.0], 2e-3) && near(c[1], [70.3, 60.4], 2e-3),
            "{c:?}"
        );
        // text origin
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Text;
        r.app.tools.text.open = true;
        r.click(at(50.3, 60.4), NONE);
        assert!(r
            .app
            .tools
            .text
            .pos
            .is_some_and(|p| near(p, [50.0, 60.0], 1e-3)));
        r.click(at(50.3, 60.4), Modifiers::CTRL);
        assert!(r
            .app
            .tools
            .text
            .pos
            .is_some_and(|p| near(p, [50.3, 60.4], 1e-3)));
        // a line: Shift keeps the next segment level from the previous point
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Line;
        r.click(at(50.3, 60.4), NONE);
        r.click(at(70.2, 62.1), Modifiers::SHIFT);
        r.click(at(70.6, 80.4), Modifiers::SHIFT | Modifiers::ALT);
        assert_eq!(r.app.canvas.poly.len(), 3);
        assert!(
            near(r.app.canvas.poly[1], [70.0, 60.0], 1e-3),
            "{:?}",
            r.app.canvas.poly
        );
        assert!(
            near(r.app.canvas.poly[2], [70.0, 80.4], 1e-3),
            "vertical, off the grid: {:?}",
            r.app.canvas.poly
        );
        // near the first point: closes; with Alt it does not (a point is added instead)
        r.click(at(50.4, 60.3), Modifiers::ALT);
        assert_eq!(r.app.canvas.poly.len(), 4);
        r.click(at(50.4, 60.3), NONE);
        assert!(
            r.app.canvas.poly.is_empty() && r.app.doc.data().loops.len() == 1,
            "closed"
        );
    }

    // P10
    #[test]
    fn measuring_with_shift_keeps_to_x_or_y_and_alt_stays_off_the_grid() {
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Measure;
        r.click(at(10.3, 20.4), NONE);
        r.click(at(40.6, 23.2), Modifiers::SHIFT);
        assert_eq!(r.app.canvas.measure, vec![[10.0, 20.0], [41.0, 20.0]]);
        r.click(at(10.3, 20.4), Modifiers::ALT);
        assert!(near(r.app.canvas.measure[0], [10.3, 20.4], 1e-3));
        assert!(r.app.doc.data().loops.is_empty(), "measuring draws nothing");
    }

    /// The Measure tool lands on an edge where no snap point is within reach (here 5 mm), before the grid; the drawing tools do not.
    #[test]
    fn measuring_snaps_to_edges_and_drawing_does_not() {
        use crate::osnap::Kind;
        let mut r = Rig::new();
        r.app.canvas.snap.osnap_on = true;
        // the slanted side runs from (100, 100) to (200, 150): at y = 120 it is at x = 140
        let tri = [[100.0, 100.0], [200.0, 150.0], [200.0, 100.0]];
        r.app.edit(None, |d| {
            d.loops = vec![shapes::new_poly(&tri, true, None).unwrap()]
        });
        r.app.canvas.mode = Mode::Measure;
        let on_side = |p: [f64; 2]| (p[1] - 100.0 - (p[0] - 100.0) / 2.0).abs() < 2e-3;
        r.click(at(120.4, 111.3), NONE);
        let p = r.app.canvas.measure[0];
        assert!(on_side(p) && near(p, [120.4, 110.7], 1.0), "{p:?}");
        assert_eq!(
            r.app.canvas.snap_hit.get().map(|h| h.kind),
            Some(Kind::Edge)
        );
        // a corner within reach wins
        r.click(at(197.4, 102.2), NONE);
        assert_eq!(r.app.canvas.measure[1], [200.0, 100.0]);
        // Shift: from the stock's left edge level to where the line crosses the side, not to the nearest point moved onto the line
        r.click(at(0.8, 120.0), NONE);
        r.click(at(142.0, 121.4), Modifiers::SHIFT);
        assert!(near(r.app.canvas.measure[0], [0.0, 120.0], 1e-3));
        assert!(
            near(r.app.canvas.measure[1], [140.0, 120.0], 2e-3),
            "{:?}",
            r.app.canvas.measure
        );
        // Alt measures off the edge, and so does object snap turned off (then the grid)
        r.click(at(120.4, 111.3), Modifiers::ALT);
        assert!(near(r.app.canvas.measure[0], [120.4, 111.3], 1e-3));
        r.app.canvas.snap.osnap_on = false;
        r.click(at(120.4, 111.3), NONE);
        assert!(near(r.app.canvas.measure[1], [120.0, 111.0], 1e-3));
        // the Line tool keeps to the grid there
        r.app.canvas.snap.osnap_on = true;
        r.app.canvas.mode = Mode::Line;
        r.click(at(120.4, 111.3), NONE);
        assert_eq!(r.app.canvas.poly, vec![[120.0, 111.0]]);
    }

    // P11
    #[test]
    fn typed_values_are_exact_and_empty_fields_follow_the_resolved_pointer() {
        let d = crate::dynin::DynIn {
            kind: crate::dynin::Kind::Box,
            vals: vec!["".into(), "".into(), "10.37".into(), "5.11".into()],
            active: 2,
            focus: true,
            diam: false,
            inch: false,
            on: Default::default(),
            pos: Pos2::ZERO,
        };
        let Some(crate::dynin::Out::Box(a, b)) =
            crate::dynin::evaluate(&d, None, [100.0, 100.0], (0.0, 0.0))
        else {
            panic!()
        };
        assert!(near(a, [100.0, 100.0], 1e-12) && near(b, [110.37, 105.11], 1e-12));
    }

    // release timing
    #[test]
    fn the_release_position_and_keys_make_the_shape_even_when_the_last_move_was_elsewhere() {
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Rect;
        r.press(at(100.0, 100.0), NONE);
        r.moved(at(110.0, 105.0), NONE);
        // the button comes up further on, with Ctrl in the release event and the key already up in the frame
        r.release(at(120.4, 110.4), Modifiers::CTRL);
        let b = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
        assert!(near([b[2], b[3]], [120.4, 110.4], 2e-3), "{b:?}");
        assert_eq!(r.app.doc.data().loops.len(), 1, "made once");
        r.frame(vec![], NONE);
        assert_eq!(r.app.doc.data().loops.len(), 1);
    }

    // press-time keys
    #[test]
    fn the_anchor_is_snapped_with_the_keys_held_when_the_button_went_down() {
        let mut r = Rig::new();
        r.app.canvas.mode = Mode::Rect;
        // Ctrl at the press, let go before the drag is recognised: the start stays off the grid, the end snaps
        r.press(at(100.3, 100.4), Modifiers::CTRL);
        r.moved(at(110.0, 105.0), NONE);
        r.moved(at(120.4, 110.4), NONE);
        r.release(at(120.4, 110.4), NONE);
        let b = shapes::bbox(&r.app.doc.data().loops[0]).unwrap();
        assert!(
            near([b[0], b[1]], [100.3, 100.4], 2e-3) && near([b[2], b[3]], [120.0, 110.0], 2e-3),
            "{b:?}"
        );
    }

    // modifiers mid-drag, with the pointer still
    #[test]
    fn a_key_pressed_while_the_pointer_is_still_changes_the_drag_at_once() {
        let mut r = Rig::new();
        r.bolt_circle(3.0);
        r.app.canvas.snap.osnap_on = true;
        r.app.edit(None, |d| {
            d.loops = vec![shapes::new_point([110.2, 100.3], None)]
        });
        r.press(at(100.0, 100.0), NONE);
        r.moved(at(105.0, 100.0), NONE);
        r.moved(at(110.0, 100.0), NONE);
        assert!(r.app.canvas.snap_hit.get().is_some(), "on the drill point");
        r.frame(vec![], Modifiers::ALT);
        assert!(
            r.app.canvas.snap_hit.get().is_none(),
            "Alt: the marker goes at once"
        );
        r.frame(vec![], NONE);
        assert!(r.app.canvas.snap_hit.get().is_some(), "and comes back");
        r.release(at(110.0, 100.0), NONE);
        assert!(
            near(r.centres()[1], [110.2, 100.3], 2e-3),
            "{:?}",
            r.centres()
        );
    }

    // marker truthfulness
    #[test]
    fn the_marker_shows_only_the_snap_point_that_was_used() {
        let mut r = Rig::new();
        r.app.canvas.snap.osnap_on = true;
        r.app.edit(None, |d| {
            d.loops = vec![shapes::new_point([50.3, 60.2], None)]
        });
        r.app.canvas.mode = Mode::Point;
        r.app.canvas.shapes.point_ring = false;
        r.app.canvas.shapes.point_grid = false;
        r.hover(at(50.0, 60.0), NONE);
        assert!(r.app.canvas.snap_hit.get().is_some());
        r.hover(at(50.0, 60.0), Modifiers::CTRL);
        assert!(r.app.canvas.snap_hit.get().is_none());
        // the Select tool and the node editor's insertion claim nothing while hovering
        r.app.canvas.mode = Mode::Select;
        r.hover(at(50.0, 60.0), NONE);
        assert!(r.app.canvas.snap_hit.get().is_none());
        // the snap setting off: no marker
        r.app.canvas.mode = Mode::Point;
        r.app.canvas.snap.osnap_on = false;
        r.hover(at(50.0, 60.0), NONE);
        assert!(r.app.canvas.snap_hit.get().is_none());
    }

    // candidates: hidden shapes, placed Parts
    #[test]
    fn hidden_shapes_are_not_snapped_to_and_placed_parts_are() {
        let mut r = Rig::new();
        r.app.canvas.snap.osnap_on = true;
        r.app.canvas.snap.tol_mm = 1.0;
        r.app.edit(None, |d| {
            let mut p = shapes::new_point([50.3, 60.2], None);
            p.hide = true;
            d.loops = vec![p];
        });
        assert!(r.app.object_snap([50.0, 60.0]).is_none(), "hidden");
        r.app.edit(None, |d| d.loops[0].hide = false);
        assert!(r.app.object_snap([50.0, 60.0]).is_some(), "shown");
        // a Part placed at (100, 100): its drill point is a snap target in the drawing's coordinates
        r.app.edit(None, |d| {
            d.loops = vec![shapes::new_point([5.3, 4.2], None)]
        });
        let sel = r.app.doc.data().loops.iter().map(|l| l.id).collect();
        r.app.edit(None, |d| {
            patiocnc_core::parts::make_part(d, &sel, "P");
        });
        let inst = r
            .app
            .doc
            .data()
            .instances
            .first()
            .map(|i| i.id)
            .expect("an instance");
        r.app.edit(None, |d| {
            let i = d.instances.iter_mut().find(|i| i.id == inst).unwrap();
            i.x += 100.0;
            i.y += 100.0;
        });
        let want = {
            let d = r.app.doc.data();
            let i = &d.instances[0];
            let l = patiocnc_core::parts::shape_world(
                i,
                &patiocnc_core::parts::part_of(d, i).unwrap().loops[0],
            );
            draw::point_centre(&l).unwrap()
        };
        r.app.canvas.mode = Mode::Point;
        r.app.canvas.shapes.point_ring = false;
        r.app.canvas.shapes.point_grid = false;
        r.hover(at(want[0] + 0.2, want[1] - 0.2), NONE);
        let hit = r.app.canvas.snap_hit.get();
        assert!(
            hit.is_some_and(|h| near(h.p, want, 1e-6)),
            "{hit:?} {want:?}"
        );
        // hidden instance: not a target
        r.app.edit(None, |d| d.instances[0].hide = true);
        r.hover(at(want[0] + 0.2, want[1] - 0.2), NONE);
        assert!(r.app.canvas.snap_hit.get().is_none());
    }

    // auxiliary drags: Shift after the drag is acquired, the grab offset, the release
    #[test]
    fn the_backdrop_moves_in_a_straight_line_with_shift_and_resizes_in_proportion() {
        let mut r = Rig::new();
        r.app.edit(None, |d| {
            d.backdrop = Some(patiocnc_core::backdrop::Backdrop {
                name: "b".into(),
                x: 20.3,
                y: 30.6,
                w: 100.0,
                aspect: 0.5,
                opacity: 0.5,
                visible: true,
                locked: false,
                img: "".into(),
            })
        });
        // grabbed inside, away from its corner; Shift pressed once the drag has started
        r.press(at(60.0, 50.0), NONE);
        r.moved(at(65.0, 50.0), NONE);
        r.moved(at(80.2, 52.7), Modifiers::SHIFT);
        r.release(at(80.2, 52.7), Modifiers::SHIFT);
        let b = r.app.doc.data().backdrop.clone().unwrap();
        assert!(
            (b.y - 30.6).abs() < 1e-9 && (b.x - 40.0).abs() < 1e-9,
            "level, the corner on the grid in X: {} {}",
            b.x,
            b.y
        );
        // Shift at the press over empty space still box-selects (the backdrop is not taken)
        r.press(at(60.0, 50.0), Modifiers::SHIFT);
        r.moved(at(70.0, 55.0), Modifiers::SHIFT);
        assert!(matches!(r.app.canvas.drag, Drag::Box { .. }));
        r.release(at(70.0, 55.0), Modifiers::SHIFT);
        // resize by the upper-right corner: the aspect stays, the lower-left corner stays
        let b0 = r.app.doc.data().backdrop.clone().unwrap();
        r.drag(
            at(b0.x + b0.w, b0.y + b0.w * b0.aspect),
            at(b0.x + 150.4, b0.y + 60.0),
            NONE,
        );
        let b = r.app.doc.data().backdrop.clone().unwrap();
        assert!(
            (b.x - b0.x).abs() < 1e-9
                && (b.y - b0.y).abs() < 1e-9
                && b.w > b0.w
                && (b.aspect - 0.5).abs() < 1e-12,
            "{} {} {}",
            b.x,
            b.y,
            b.w
        );
    }

    #[test]
    fn a_node_moves_in_a_straight_line_and_the_release_position_counts() {
        let mut r = Rig::new();
        r.app.edit(None, |d| {
            d.loops =
                vec![
                    shapes::new_poly(&[[50.0, 50.0], [100.0, 50.0], [100.0, 90.0]], false, None)
                        .unwrap(),
                ]
        });
        let id = r.app.doc.data().loops[0].id;
        nodes::enter_node_edit(&mut r.app, id);
        r.press(at(100.0, 90.0), NONE);
        r.moved(at(105.0, 91.0), NONE);
        r.moved(at(110.0, 91.0), Modifiers::SHIFT);
        // released further along, Shift still in the release event
        r.release(at(120.3, 92.4), Modifiers::SHIFT);
        let p = shapes::points(&r.app.doc.data().loops[0]);
        assert!(near(p[2], [120.0, 90.0], 1e-3), "{p:?}");
        // one undo puts it back
        r.app.do_undo();
        assert!(near(
            shapes::points(&r.app.doc.data().loops[0])[2],
            [100.0, 90.0],
            1e-3
        ));
    }

    #[test]
    fn the_rotation_centre_keeps_its_grab_offset() {
        let mut r = Rig::new();
        r.app.edit(None, |d| {
            d.loops = vec![shapes::new_rect([100.0, 100.0], [140.0, 120.0], 0.0, None)]
        });
        let id = r.app.doc.data().loops[0].id;
        r.app.doc.set_selection([id].into_iter().collect());
        r.app.canvas.rotate_mode = true;
        r.app.canvas.rot_sel = r.app.doc.selection().clone();
        r.app.canvas.rot_pivot = Some([120.0, 110.0]);
        // grabbed 3 px (1.5 mm) to the right of the centre mark
        r.press(at(121.5, 110.0), NONE);
        r.moved(at(125.0, 110.0), NONE);
        r.moved(at(131.9, 115.2), NONE);
        assert!(matches!(r.app.canvas.drag, Drag::Pivot { .. }));
        r.release(at(131.9, 115.2), NONE);
        assert!(
            r.app
                .canvas
                .rot_pivot
                .is_some_and(|p| near(p, [130.0, 115.0], 1e-3)),
            "{:?}",
            r.app.canvas.rot_pivot
        );
    }

    #[test]
    fn moving_the_selection_with_alt_shows_no_alignment_guides_and_no_marker() {
        let mut r = Rig::new();
        r.app.canvas.snap.osnap_on = true;
        r.app.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([150.0, 150.0], [250.0, 250.0], 0.0, None),
                shapes::new_rect([300.0, 150.0], [320.0, 170.0], 0.0, None),
            ]
        });
        r.press(at(150.0, 180.0), NONE);
        r.moved(at(155.0, 180.0), NONE);
        r.moved(at(160.0, 180.0), Modifiers::ALT);
        assert!(matches!(r.app.canvas.drag, Drag::Move { .. }));
        assert!(r.app.canvas.snap_hit.get().is_none());
        r.release(at(160.0, 180.0), Modifiers::ALT);
    }

    #[test]
    fn a_tool_change_in_the_middle_of_a_drawing_drag_makes_nothing() {
        let mut r = Rig::new();
        r.bolt_circle(4.0);
        r.press(at(100.0, 100.0), NONE);
        r.moved(at(105.0, 100.0), NONE);
        r.moved(at(110.0, 100.0), NONE);
        r.app.canvas.shapes.point_grid = true;
        r.moved(at(111.0, 100.0), NONE);
        r.release(at(111.0, 100.0), NONE);
        assert!(r.app.doc.data().loops.is_empty());
    }
}
