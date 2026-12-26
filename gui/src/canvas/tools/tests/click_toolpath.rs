//! A click on a toolpath in Operations selects its operation, as a click on its row does.
use super::*;
use patiocnc_core::ids::OperationId;

/// The audits' project (a rectangle and a circle in it, with a profile around them) with its toolpath, seen as [`at`] says.
fn rig() -> Rig {
    let mut r = Rig::new();
    let canvas = std::mem::take(&mut r.app.canvas);
    r.app = crate::audit::project_for_tests();
    r.app.canvas = canvas;
    r.app.canvas.overlays.toolpath = true;
    none(&mut r);
    r
}

fn none(r: &mut Rig) {
    r.app.doc.set_active_op(None);
    r.app.ui.op_sel.clear();
    r.app.doc.set_selection(Selection::new());
}

/// How far `p` is from the nearest outline.
fn off(r: &Rig, p: [f64; 2]) -> f64 {
    let loops = &r.app.doc.data().loops;
    let d = loops
        .iter()
        .map(|l| patiocnc_core::shapes::dist_to_loop(l, p));
    d.fold(f64::INFINITY, f64::min)
}

/// A place on a toolpath away from every outline, with the operation a click there means.
fn on_path(r: &Rig) -> ([f64; 2], OperationId) {
    let o = r.app.tp.state.output.as_ref().expect("a toolpath");
    let mid = |m: &patiocnc_core::toolpath::Move| [0, 1].map(|i| (m.from[i] + m.to[i]) / 2.0);
    let long = |m: &&patiocnc_core::toolpath::Move| {
        m.cut && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) > 10.0
    };
    let p = o
        .moves
        .iter()
        .filter(long)
        .map(mid)
        .find(|p| off(r, *p) > 1.0);
    let p = p.expect("a cut beside the outlines");
    let (op, _) = patiocnc_core::selection::pick_cut(&o.moves, p, 1.0, |_| true).expect("a cut");
    (p, r.app.doc.data().ops[op].id)
}

#[test]
fn a_click_on_a_toolpath_selects_its_operation() {
    let mut r = rig();
    let (p, id) = on_path(&r);
    // twice: a click on the row of the selected operation closes it, a click on its toolpath does not
    for _ in 0..2 {
        r.click(at(p[0], p[1]));
        assert_eq!(r.app.doc.data().act, Some(id));
        assert_eq!(r.app.ui.op_sel.iter().copied().collect::<Vec<_>>(), [id]);
        let d = r.app.doc.data();
        let op = d.ops.iter().find(|o| o.id == id).expect("the operation");
        let cut = d.loops.iter().filter(|l| d.op_cuts(op, l)).map(|l| l.id);
        assert_eq!(*r.app.doc.selection(), cut.collect::<Selection>());
    }
    assert_eq!(r.app.ui.op_reveal, Some(id), "its row is scrolled to");
}

#[test]
fn an_outline_beside_the_toolpath_is_still_a_shape() {
    let mut r = rig();
    let (_, id) = on_path(&r);
    let shape = r.app.doc.data().loops[0].id;
    for open in [None, Some(id)] {
        none(&mut r);
        r.app.doc.set_active_op(open);
        r.click(at(50.0, 10.0));
        assert_eq!(*r.app.doc.selection(), Selection::from([shape]));
        assert_eq!(r.app.doc.data().act, open, "the open operation stays");
    }
}

#[test]
fn only_a_toolpath_that_is_shown_in_operations_is_picked() {
    let mut r = rig();
    let (p, id) = on_path(&r);
    let act = |r: &mut Rig| {
        r.click(at(p[0], p[1]));
        r.app.doc.data().act
    };
    r.app.canvas.overlays.toolpath = false;
    assert_eq!(act(&mut r), None, "switched off");
    r.app.canvas.overlays.toolpath = true;
    r.app.ui.step = Step::Design;
    assert_eq!(act(&mut r), None, "in Design");
    r.app.ui.step = Step::Operations;
    r.app.canvas.solo_op = OperationId::from_wire(99);
    assert_eq!(act(&mut r), None, "another one is shown alone");
    r.app.canvas.solo_op = None;
    assert_eq!(act(&mut r), Some(id));
}

/// Shift with a click adds to the shapes that are being picked: a toolpath does not take their place.
#[test]
fn a_shift_click_keeps_the_shapes_that_are_picked() {
    let mut r = rig();
    let (p, _) = on_path(&r);
    let circle = r.app.doc.data().loops[1].id;
    r.click(at(50.0, 40.0));
    assert_eq!(*r.app.doc.selection(), Selection::from([circle]));
    r.click_with(at(p[0], p[1]), Modifiers::SHIFT);
    assert_eq!(r.app.doc.data().act, None);
    assert!(r.app.doc.selection().contains(&circle));
}

/// Of shapes in a group too: beside the outline the operation is taken, with the shapes it cuts, and on the outline the group.
#[test]
fn a_toolpath_of_a_group_selects_its_operation() {
    let mut r = rig();
    let all: Selection = r.app.doc.data().loops.iter().map(|l| l.id).collect();
    r.app.doc.set_selection(all.clone());
    r.app.group_selection();
    let group = r.app.selected_instance().expect("a group");
    r.app.ui.step = Step::Operations;
    none(&mut r);
    // the toolpath is the same one: the shapes did not move
    let o = r.app.tp.state.output.as_ref().expect("a toolpath");
    let (p, op) = (o.moves.iter().filter(|m| m.cut))
        .map(|m| ([0, 1].map(|i| (m.from[i] + m.to[i]) / 2.0), m.op))
        .find(|(p, _)| {
            let shapes = patiocnc_core::parts::placed_shapes(r.app.doc.data(), |_| true);
            let near = shapes
                .iter()
                .map(|(_, l)| patiocnc_core::shapes::dist_to_loop(l, *p));
            near.fold(f64::INFINITY, f64::min) > 1.0
        })
        .expect("a cut beside the outlines");
    let id = r.app.doc.data().ops[op].id;
    r.click(at(p[0], p[1]));
    assert_eq!(r.app.doc.data().act, Some(id));
    assert_eq!(*r.app.doc.selection(), all);
    none(&mut r);
    r.click(at(50.0, 10.0));
    assert_eq!(r.app.doc.data().act, None);
    assert_eq!(*r.app.doc.selection(), Selection::from([group]));
}

/// The operation shown alone is taken where a later one, which is not shown, runs along the same line.
#[test]
fn the_operation_shown_alone_is_picked_under_another() {
    let mut r = rig();
    let (p, id) = on_path(&r);
    let copy = patiocnc_core::commands::project::duplicate_operation(&mut r.app.doc, id);
    let copy = copy.expect("a copy").value.expect("its id");
    r.app.regenerate();
    for solo in [id, copy] {
        none(&mut r);
        r.app.canvas.solo_op = Some(solo);
        r.click(at(p[0], p[1]));
        assert_eq!(r.app.doc.data().act, Some(solo));
    }
}
