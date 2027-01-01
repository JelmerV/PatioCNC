//! The kept triangles are what would be made now, whatever changed since, and are made once for all the frames in which nothing did.
use super::*;
use patiocnc_core::ids::LayerId;
use patiocnc_core::model::{GridArray, Layer};
use patiocnc_core::selection::Selection;

const SCREEN: Vec2 = Vec2::new(800.0, 600.0);

struct Rig {
    app: App,
    ctx: egui::Context,
    view: View,
    listed: Vec<ObjectId>,
    hover_op: Option<OperationId>,
    hover_ops: Vec<OperationId>,
    /// The operations that cut the group's outline and its hole.
    ops: [OperationId; 2],
}

impl Rig {
    /// A group of an outline, a hole and a line on a layer, placed as cut and as skipped, and a loose rectangle in a live array.
    fn new() -> Self {
        let mut app = App::new(None);
        let ops = app.edit(None, |d| {
            d.loops.clear();
            d.layers = vec![Layer {
                id: LayerId::from_wire(4),
                name: "Marks".into(),
                color: "#ff0000".into(),
                hidden: false,
                locked: false,
            }];
            let rect = |x: f64, w: f64| shapes::new_rect([x, 20.0], [x + w, 20.0 + w], 0.0, None);
            d.loops.extend([rect(20.0, 60.0), rect(30.0, 20.0)]);
            d.loops
                .extend(shapes::new_poly(&[[60.0, 40.0], [75.0, 65.0]], false, None));
            d.loops[2].lay = Some(LayerId::from_wire(4));
            patiocnc_core::ids::normalize(d);
            let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
            let ops = [ids[0], ids[1]].map(|i| {
                let kind = patiocnc_core::opkind::OpKind::Online;
                shapes::add_operation(d, &Selection::from([i]), kind);
                d.ops.last().expect("an operation").id
            });
            let all = ids.into_iter().collect();
            let i = patiocnc_core::parts::make_part(d, &all, "Group").expect("a group");
            let twin = patiocnc_core::parts::duplicate_instance(d, i, 90.0, 0.0).expect("a copy");
            patiocnc_core::parts::set_skip(d, &Selection::from([twin]), true);
            d.arrays = vec![GridArray {
                id: 7,
                cols: 2,
                rows: 1,
                sx: 10.0,
                ..GridArray::default()
            }];
            let mut l = rect(20.0, 15.0);
            shapes::translate(&mut l, 0.0, 80.0);
            l.arr = Some(7);
            d.loops.push(l);
            patiocnc_core::ids::normalize(d);
            d.act = None;
            ops
        });
        Self {
            app,
            ctx: egui::Context::default(),
            view: View {
                scale: 3.0,
                offset: Vec2::new(10.0, 500.0),
                origin: Pos2::ZERO,
            },
            listed: vec![],
            hover_op: None,
            hover_ops: vec![],
            ops,
        }
    }

    /// One frame, as it goes to egui.
    fn frame(&mut self) -> Vec<egui::epaint::ClippedShape> {
        let shown = self.app.placed_shapes().expect("placed shapes");
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| {
            let hover = Hover {
                op: self.hover_op,
                ops: &self.hover_ops,
                listed: &self.listed,
            };
            let painter = ui.ctx().layer_painter(egui::LayerId::background());
            let (view, app) = (&self.view, &self.app);
            paint(&painter, view, app, &shown, hover);
        });
        out.shapes
    }

    /// The kept triangles, once the same is drawn a second time.
    fn paint(&mut self) -> egui::Mesh {
        self.frame();
        let shapes = self.frame();
        let mut meshes = shapes.iter().rev().filter_map(|s| match &s.shape {
            egui::Shape::Mesh(m) => Some((**m).clone()),
            _ => None,
        });
        meshes.next().unwrap_or_default()
    }

    /// What is drawn when nothing was kept.
    fn fresh(&mut self) -> egui::Mesh {
        let kept = std::mem::take(&mut self.app.memos.placed_mesh);
        let mesh = self.paint();
        self.app.memos.placed_mesh = kept;
        mesh
    }

    fn builds(&self) -> usize {
        self.app.memos.placed_mesh.builds.get()
    }
}

#[test]
fn the_triangles_are_kept_until_something_they_are_made_from_changes() {
    type Change = fn(&mut Rig);
    let changes: [(&str, Change); 17] = [
        ("a group moved", |r| {
            r.app.edit(None, |d| d.instances[0].x += 5.0)
        }),
        ("a shape of the group changed", |r| {
            r.app.edit(None, |d| {
                shapes::translate(&mut d.parts[0].loops[1], 2.0, 0.0)
            })
        }),
        ("undone", |r| {
            r.app.edit(None, |d| d.instances[0].x += 5.0);
            r.paint();
            r.app.do_undo();
        }),
        ("the array changed", |r| {
            r.app.edit(None, |d| d.arrays[0].cols = 3)
        }),
        ("a layer's colour", |r| {
            r.app.edit(None, |d| d.layers[0].color = "#00ff00".into())
        }),
        ("a layer hidden", |r| {
            r.app.edit(None, |d| d.layers[0].hidden = true)
        }),
        ("the copy is cut after all", |r| {
            r.app.edit(None, |d| d.instances[1].skip = false)
        }),
        ("a group selected", |r| {
            let i = r.app.doc.data().instances[0].id;
            r.app.doc.set_selection(Selection::from([i]));
        }),
        ("a shape of it selected", |r| {
            let l = r.app.doc.data().parts[0].loops[0].id;
            r.app.doc.set_selection(Selection::from([l]));
        }),
        ("the theme", |r| r.app.ui.theme.dark = !r.app.ui.theme.dark),
        ("zoomed", |r| r.view.scale = 3.5),
        ("another screen", |r| {
            // the new scale holds from the next frame, the size of the screen from the one after
            r.ctx.set_pixels_per_point(2.0);
            r.frame();
        }),
        ("one operation alone", |r| {
            r.app.canvas.solo_op = Some(r.ops[1])
        }),
        ("an operation under the pointer", |r| {
            r.hover_op = Some(r.ops[0])
        }),
        ("a shape under the pointer", |r| {
            r.hover_ops = vec![r.ops[1]]
        }),
        ("a group under the pointer in the list", |r| {
            r.listed = vec![r.app.doc.data().instances[1].id]
        }),
        ("replaced in a tool's preview", |r| {
            let l = r.app.doc.data().parts[0].loops[0].id;
            r.app.canvas.ghost.hide_placed.insert(l);
        }),
    ];
    for (what, change) in changes {
        let mut r = Rig::new();
        let before = r.paint();
        assert!(!before.is_empty());
        for _ in 0..3 {
            assert_eq!(r.paint(), before);
        }
        assert_eq!(r.builds(), 1, "{what}: kept while nothing changes");
        change(&mut r);
        let n = r.builds();
        r.paint();
        let after = r.paint();
        assert_eq!(r.builds(), n + 1, "{what}: made again, once");
        assert_eq!(after, r.fresh(), "{what}");
        assert!(after != before || what == "undone", "{what}: it shows");
    }
}

/// Making another operation the active one is no edit, and a shape that both cut takes its colour.
#[test]
fn a_shape_of_two_operations_has_the_colour_of_the_active_one() {
    let mut r = Rig::new();
    let ops = r.ops;
    r.app.edit(None, |d| d.parts[0].loops[0].ops = ops.to_vec());
    r.app.doc.set_active_op(Some(ops[0]));
    let (first, edits) = (r.paint(), r.app.doc.edit_ver());
    r.app.doc.set_active_op(Some(ops[1]));
    assert_eq!(r.app.doc.edit_ver(), edits);
    let second = r.paint();
    assert_ne!(first, second);
    assert_eq!(second, r.fresh());
}

/// While something changes in every frame, as in a zoom or a drag, nothing is made to keep; what is seen is the same.
#[test]
fn what_changes_in_every_frame_is_drawn_directly_and_looks_the_same() {
    for listed in [false, true] {
        let mut r = Rig::new();
        if listed {
            r.listed = vec![r.app.doc.data().instances[0].id];
        }
        for _ in 0..5 {
            r.view.scale *= 1.01;
            r.frame();
        }
        assert_eq!(r.builds(), 0);
        r.view.scale = 2.0;
        let mut seen = || {
            let shapes = r.frame();
            let shown = r.ctx.tessellate(shapes, r.ctx.pixels_per_point());
            let meshes = shown.into_iter().map(|p| match p.primitive {
                egui::epaint::Primitive::Mesh(m) => m,
                _ => panic!("only lines"),
            });
            (meshes.collect::<Vec<_>>(), r.builds())
        };
        let (direct, none) = seen();
        let (kept, one) = seen();
        assert_eq!((none, one), (0, 1));
        assert!(!direct.is_empty() && direct == kept);
    }
}

/// Only the copies that the preview replaces are not drawn: the others stay on the drawing while the Array tool is open.
#[test]
fn an_array_being_edited_shows_its_own_preview() {
    let mut r = Rig::new();
    let before = r.paint();
    r.app.tools.array.open = true;
    r.app.tools.array.editing = Some(7);
    assert_eq!(r.paint(), before, "no preview yet");
    r.app.canvas.ghost.owner = "array";
    assert_eq!(r.paint(), before, "a preview that replaces no copy");
    let shown = r.app.placed_shapes().expect("placed shapes");
    let copies = shown.shapes.iter().filter_map(|s| array_copy(&s.source));
    r.app.canvas.ghost.hide_copies.extend(copies);
    assert_eq!(r.app.canvas.ghost.hide_copies.len(), 1);
    let during = r.paint();
    assert!(during.vertices.len() < before.vertices.len());
    assert_eq!(during, r.fresh());
    r.app.tools.array.open = false;
    assert_eq!(r.paint(), before);
}

#[test]
fn nothing_is_kept_of_a_project_that_was_closed_or_has_nothing_placed() {
    type Go = fn(&mut App);
    let ways: [(&str, Go); 3] = [
        ("a new project", |a| a.new_project()),
        ("a sample", |a| {
            a.load_sample(patiocnc_core::sample::Kind::NamePlate)
        }),
        ("everything placed deleted", |a| {
            a.edit(None, |d| {
                d.instances.clear();
                d.arrays.clear();
            })
        }),
    ];
    for (what, go) in ways {
        let mut r = Rig::new();
        r.paint();
        let shown = Arc::downgrade(&r.app.placed_shapes().expect("placed shapes"));
        r.app.canvas.snap.extra = r.app.instance_snap_shapes(&Selection::new());
        let snap = Arc::downgrade(&r.app.canvas.snap.extra);
        assert!(r.app.memos.placed_mesh.bytes() > 0);
        go(&mut r.app);
        // closing drops them at once; a deletion with the next frame
        if what.starts_with("everything") {
            assert!(r.app.placed_shapes().is_none());
        }
        assert_eq!(r.app.memos.placed_mesh.bytes(), 0, "{what}");
        assert!(shown.upgrade().is_none(), "{what}: the placed shapes");
        assert!(snap.upgrade().is_none(), "{what}: the shapes to snap to");
    }
}

#[test]
fn panning_moves_the_kept_triangles_and_makes_more_only_beyond_them() {
    let mut r = Rig::new();
    // so close that the group goes on beyond the screen
    r.view.scale = 60.0;
    r.view.offset = Vec2::new(-1500.0, 2000.0);
    let before = r.paint();
    r.view.offset += Vec2::new(150.0, -40.0);
    let moved = r.paint();
    assert_eq!(r.builds(), 1);
    assert_eq!(moved.vertices.len(), before.vertices.len());
    for (a, b) in before.vertices.iter().zip(&moved.vertices) {
        assert_eq!(a.pos + Vec2::new(150.0, -40.0), b.pos);
    }
    r.view.offset += Vec2::new(SCREEN.x, 0.0);
    let far = r.paint();
    assert_eq!(r.builds(), 2);
    assert_eq!(far, r.fresh());
}

/// The whole canvas: the pointer moving over a group makes nothing again, neither the triangles nor the shapes to snap to.
#[test]
fn a_moving_pointer_makes_nothing_again() {
    let mut r = Rig::new();
    let run = |r: &mut Rig, at: Pos2| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            events: vec![egui::Event::PointerMoved(at)],
            ..Default::default()
        };
        let app = &mut r.app;
        crate::headless::run_ui(&r.ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| crate::canvas::canvas(ui, app));
        });
        (r.builds(), Arc::clone(&r.app.canvas.snap.extra))
    };
    // beside every shape, so no operation lights up
    let place = |i: usize| Pos2::new(60.0 + i as f32, 560.0);
    for i in 0..3 {
        run(&mut r, place(i));
    }
    let (n, snap) = run(&mut r, place(3));
    assert!(n > 0 && !snap.is_empty());
    for i in 4..12 {
        let (now, extra) = run(&mut r, place(i));
        assert_eq!(now, n);
        assert!(Arc::ptr_eq(&extra, &snap));
    }
    r.app.edit(None, |d| d.instances[0].x += 5.0);
    run(&mut r, place(12));
    let (now, extra) = run(&mut r, place(13));
    assert_eq!(now, n + 1);
    assert!(!Arc::ptr_eq(&extra, &snap) && extra != snap);
}

#[test]
fn dashes_are_where_egui_puts_them_and_only_those_in_the_region() {
    let line: Vec<Pos2> = [
        (0.0, 0.0),
        (103.0, 0.0),
        (103.0, 0.0),
        (110.0, 41.0),
        (40.0, 77.5),
        (0.0, 0.0),
    ]
    .map(|(x, y)| Pos2::new(x, y))
    .to_vec();
    let made = |region: Rect| {
        let mut out = vec![];
        dashes(&line, region, |d| out.push(d));
        out
    };
    let st = Stroke::new(1.0_f32, Color32::RED);
    let theirs: Vec<[Pos2; 2]> = egui::Shape::dashed_line(&line, st, DASH as f32, GAP as f32)
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::LineSegment { points, .. } => Some(points),
            _ => None,
        })
        .filter(|[a, b]| a.distance(*b) > 1e-3)
        .collect();
    let same = |a: &[Pos2; 2], b: &[Pos2; 2]| a[0].distance(b[0]) + a[1].distance(b[1]) < 0.01;
    let all: Vec<_> = (made(Rect::EVERYTHING).into_iter())
        .filter(|[a, b]| a.distance(*b) > 1e-3)
        .collect();
    assert_eq!(all.len(), theirs.len());
    assert!(all.iter().zip(&theirs).all(|(a, b)| same(a, b)));
    // a window on it: every dash that reaches into it, whole
    let window = Rect::from_min_max(Pos2::new(50.0, -5.0), Pos2::new(108.0, 30.0));
    let part = made(window);
    assert!(part.len() < all.len() / 2);
    let reaches = |d: &&[Pos2; 2]| window.intersects(Rect::from_two_pos(d[0], d[1]));
    for d in all.iter().filter(reaches) {
        assert!(part.iter().any(|p| same(p, d)), "{d:?}");
    }
    // a huge outline costs what is seen of it
    let huge = [Pos2::new(-1e7, 10.0), Pos2::new(1e7, 10.0)];
    let mut n = 0;
    dashes(&huge, Rect::from_min_size(Pos2::ZERO, SCREEN), |_| n += 1);
    assert!((90..100).contains(&n), "{n}");
}

/// Loose shapes lose their soft edges above a thousand of them, because they are made again more often; without them the dashes and
/// letters of a placed drawing are thinner and dimmer, so it keeps them at any size.
#[test]
fn a_large_drawing_keeps_its_soft_edges() {
    let mut r = Rig::new();
    let soft = |m: egui::Mesh| m.vertices.iter().any(|v| v.color == Color32::TRANSPARENT);
    assert!(soft(r.paint()));
    r.app
        .edit(None, |d| (d.arrays[0].cols, d.arrays[0].rows) = (40, 30));
    let shown = r.app.placed_shapes().expect("placed shapes");
    assert!(shown.shapes.len() > 1000);
    assert!(soft(r.paint()));
}
