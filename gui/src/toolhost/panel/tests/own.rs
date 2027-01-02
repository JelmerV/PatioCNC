//! The tools that are not registered shape tools (`OWN_TOOLS`): in the same place, with the same buttons and the same endings.
use super::*;
use crate::app::tool_windows::{OwnTool, OWN_TOOLS};

/// A rectangle with room round it, selected.
fn one_shape() -> App {
    let mut a = App::new(None);
    a.set_up(|d| {
        (d.stock.w, d.stock.h, d.stock.t) = (300., 200., 12.);
        d.loops = vec![
            shapes::new_rect([20., 20.], [80., 60.], 0., None),
            shapes::new_poly(&[[120., 30.], [120., 170.]], false, None).unwrap(),
        ];
        d.tools = patiocnc_core::setup::starter_tools(Default::default());
    });
    a.doc.set_selection([a.doc.data().loops[0].id].into());
    a.ui.step = Step::Design;
    (a.ui.show_left, a.ui.show_right) = (true, true);
    a
}

fn with(t: &OwnTool, size: Vec2, scale: f32) -> Rig {
    let mut rig = Rig::new(one_shape(), size, scale);
    rig.app.open_tool_window(t.id);
    rig.settle();
    rig
}

fn is_open(rig: &Rig, t: &OwnTool) -> bool {
    rig.app.tool_window_open(t.id)
}

#[test]
fn they_open_in_the_inspector_with_the_buttons_of_the_others() {
    for size in [WIDE, NARROW] {
        for scale in [1., 1.5] {
            let other = Rig::with(&offset::OFFSET, size, scale);
            let place = (other.button("Apply"), other.button("Close"));
            for t in OWN_TOOLS {
                let rig = with(t, size, scale);
                let what = format!("{:?} at {size:?} x{scale}", t.id);
                assert!(rig.has((t.title)(&rig.app)), "{what}: its name");
                assert_eq!((rig.button("Apply"), rig.button("Close")), place, "{what}");
                let foot = rig.parts().unwrap().foot;
                let switch = (rig.texts.iter())
                    .any(|(text, r)| text == tr("Preview") && foot.expand(1.).contains_rect(*r));
                assert_eq!(switch, t.preview, "{what}: the switch");
                if size == WIDE && scale == 1. {
                    assert_eq!(rig.over_the_drawing(), vec![], "{what}");
                }
            }
        }
    }
}

/// Apply does one thing, which one undo takes back; a tool that works once ends, the other stays.
#[test]
fn apply_is_one_step_and_ends_a_tool_that_works_once() {
    for t in OWN_TOOLS {
        let mut rig = with(t, WIDE, 1.);
        let what = format!("{:?}", t.id);
        let (before, steps) = (rig.app.doc.data().clone(), rig.app.doc.history().undo_len());
        let apply = rig.button("Apply").center();
        rig.click(apply);
        assert!(*rig.app.doc.data() != before, "{what}");
        assert_eq!(rig.app.doc.history().undo_len(), steps + 1, "{what}");
        assert_eq!(is_open(&rig, t), t.finish == Finish::Repeat, "{what}");
        assert_eq!(rig.parts().is_some(), is_open(&rig, t), "{what}");
        rig.app.do_undo();
        rig.settle();
        assert_eq!(rig.app.doc.data().loops, before.loops, "{what}");
        assert_eq!(rig.app.doc.data().ops, before.ops, "{what}");
    }
}

/// Close, the cross, Esc, its own button, another tool, another step and a subject that is asked for end it: nothing of it is left, and
/// the project is as it was.
#[test]
fn every_way_out_leaves_the_project_as_it_was() {
    type End = (&'static str, fn(&mut Rig, &OwnTool));
    let ends: [End; 7] = [
        ("Close", |r, _| {
            let b = r.button("Close");
            r.click(b.center());
        }),
        ("the cross", |r, _| {
            let fields = r.parts().unwrap().fields;
            r.click(fields.right_top() + vec2(-13., -space::S - 13.));
        }),
        ("Esc", |r, _| r.escape()),
        ("its button", |r, t| r.app.toggle_tool_window(t.id)),
        ("another tool", |r, _| {
            r.app.open_tool_window(ToolWin::Shape(offset::ID));
            r.settle();
            r.escape();
        }),
        ("another step", |r, _| r.app.ui.step = Step::Operations),
        ("the operations", |r, _| r.app.ui.show_operations()),
    ];
    for t in OWN_TOOLS {
        for (how, end) in ends {
            let what = format!("{:?}, {how}", t.id);
            let mut rig = with(t, WIDE, 1.);
            let before = rig.app.doc.data().clone();
            assert!(rig.parts().is_some(), "{what}");
            end(&mut rig, t);
            rig.settle();
            assert!(!is_open(&rig, t) && rig.parts().is_none(), "{what}");
            assert!(*rig.app.doc.data() == before, "{what}");
            assert!(rig.app.canvas.ghost.loops.is_empty(), "{what}");
            assert!(!rig.app.tools.array.picking, "{what}");
        }
    }
}

/// In a narrow window a click on the drawing puts the panel away; asked for again it is back with what was typed.
#[test]
fn one_that_is_put_away_keeps_its_values() {
    for t in OWN_TOOLS {
        let what = format!("{:?}", t.id);
        let mut rig = with(t, NARROW, 1.);
        rig.app.tools.array.gap_x = 17.;
        rig.app.tools.reliefgen.params.height = 17.;
        rig.app.tools.tile_fill.fill.rotation_deg = 17.;
        if let Some(s) = rig.app.tools.surface.spec.as_mut() {
            s.depth = 17.;
        }
        let p = rig.view().left_bottom() + vec2(30., -30.);
        rig.click(p);
        assert!(is_open(&rig, t) && rig.parts().is_none(), "{what}");
        rig.app.toggle_tool_window(t.id);
        rig.settle();
        assert!(rig.parts().is_some(), "{what}");
        assert!(rig.has("17"), "{what}: {:?}", rig.texts);
    }
}

/// The path of an array is picked in the drawing, in a narrow window too: the panel is back once the path is there.
#[test]
fn a_path_is_picked_in_the_drawing_and_the_panel_comes_back() {
    for size in [WIDE, NARROW] {
        let mut rig = with(&OWN_TOOLS[1], size, 1.);
        rig.app.tools.array.along = true;
        rig.settle();
        let pick = (rig.texts.iter().find(|(t, _)| t == "Pick path")).map(|(_, r)| r.center());
        rig.click(pick.expect("the button"));
        assert!(rig.app.tools.array.picking);
        let on_path = |rig: &Rig| {
            let c = &rig.app.canvas;
            rig.view().min + c.offset + vec2(120. * c.scale, -100. * c.scale)
        };
        if rig.app.ui.overlay().is_some() {
            // the line may lie under the panel: the drawing is clicked first
            let p = rig.view().left_bottom() + vec2(30., -30.);
            rig.click(p);
            assert!(rig.app.tools.array.picking, "still to be picked");
        }
        let at = on_path(&rig);
        rig.click(at);
        let line = rig.app.doc.data().loops[1].id;
        assert_eq!(rig.app.tools.array.path, Some(line), "{size:?}");
        assert!(!rig.app.tools.array.picking);
        assert!(rig.parts().is_some(), "{size:?}: the panel is back");
    }
}

/// An undo that takes away the selected shape ends Array, as it ends the other tools on the selection.
#[test]
fn an_undo_of_the_shape_ends_an_array_on_it() {
    let mut rig = with(&OWN_TOOLS[1], WIDE, 1.);
    rig.escape();
    rig.app.edit(Some("Add"), |d| {
        d.loops
            .push(shapes::new_rect([10., 100.], [40., 130.], 0., None));
        patiocnc_core::ids::normalize(d);
    });
    let new = rig.app.doc.data().loops.last().unwrap().id;
    rig.app.doc.set_selection([new].into());
    rig.app.open_tool_window(ToolWin::Array);
    rig.settle();
    rig.app.do_undo();
    rig.settle();
    assert!(!rig.app.tool_window_open(ToolWin::Array));
}

/// *Tile Fill…* asked for while a linked outline is made starts a fill.
#[test]
fn a_fill_is_started_from_a_linked_outline() {
    let mut rig = Rig::new(one_shape(), WIDE, 1.);
    rig.app.open_linked_outline(false);
    rig.settle();
    assert!(rig.has("Linked Offset"), "{:?}", rig.texts);
    rig.app.open_tool_window(ToolWin::TileFill);
    rig.settle();
    assert!(rig.has("Tile Fill") && rig.has("Coverage"));
    // and the other way round
    rig.app.open_linked_outline(true);
    rig.settle();
    assert!(rig.has("Linked Fillet"));
}

/// The fields of a linked fillet take the corner that is picked in Edit points by its permanent number, which is not its place in the
/// outline once that was mirrored, and Apply rounds that corner.
#[test]
fn a_fillet_takes_the_corner_that_is_picked_in_the_drawing() {
    use patiocnc_core::shapes::linked::Feature;
    let mut app = one_shape();
    app.mirror_selection(true);
    let source = app.doc.data().loops[0].id;
    let mut rig = Rig::new(app, WIDE, 1.);
    rig.app.open_linked_outline(true);
    rig.settle();
    rig.app.canvas.node_edit = Some(source);
    rig.app.canvas.node_sel = [1].into();
    rig.settle();
    let l = rig.app.doc.data().loops[0].clone();
    let (number, at) = (l.pts.numbers().at(1), [l.pts[2], l.pts[3]]);
    assert_ne!(number, 2, "mirrored");
    let button = (rig.texts.iter()).find(|(t, _)| t == "Use selected corners");
    let button = button.expect("among the fields").1.center();
    rig.click(button);
    let Feature::Fillet { corners, .. } = rig.app.tools.tile_fill.feature() else {
        panic!("a fillet");
    };
    assert_eq!(corners, Some([number].into()));
    let apply = rig.button("Apply").center();
    rig.click(apply);
    let d = rig.app.doc.data();
    let made = d.loops.iter().find(|l| l.grp.is_some()).expect("a result");
    let left = |p: &[i64]| made.pts.chunks(2).any(|q| q == p);
    for p in l.pts.chunks(2) {
        assert_eq!(left(p), p != at, "{p:?}");
    }
}
