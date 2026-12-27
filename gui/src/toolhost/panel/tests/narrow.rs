//! A window too narrow for the inspector: the tool lies over the drawing and can be put away.
use super::*;

/// A place on the drawing beside the panel, over no shape.
fn beside(rig: &Rig) -> Pos2 {
    rig.view().left_bottom() + vec2(30., -30.)
}

/// A click on the drawing puts the panel away and nothing else: the tool is open with its preview, follows its values, and
/// comes back with them by its button or the inspector's.
#[test]
fn a_tool_that_is_put_away_goes_on_and_comes_back() {
    for t in tasks() {
        let d = t.descriptor();
        let what = format!("{:?}", d.id);
        let mut rig = Rig::with(t, NARROW, 1.);
        let data = rig.app.doc.data().clone();
        let (values, ghost) = (rig.app.tools.host.values(t).clone(), ghost(&rig));
        assert_ne!(ghost, (vec![], 0), "{what}: a preview");
        let selected = rig.app.doc.selection().clone();
        for reveal in 0..2 {
            let p = beside(&rig);
            rig.click(p);
            assert_eq!(rig.parts(), None, "{what}: put away");
            let win = ToolWin::Shape(d.id);
            assert!(rig.app.tool_window_open(win), "{what}: still open");
            assert!(!ends(&rig.app, win), "{what}: its button brings it back");
            assert_eq!(self::ghost(&rig), ghost, "{what}: the preview");
            assert_eq!(*rig.app.doc.selection(), selected, "{what}");
            match reveal {
                0 => rig.app.toggle_tool_window(win),
                _ => rig.app.ui.toggle_panel(Side::Right),
            }
            rig.settle();
            assert!(rig.parts().is_some(), "{what}: back");
            assert!(*rig.app.tools.host.values(t) == values, "{what}");
        }
        // its button puts away a tool that is on screen, and the panel goes with it
        rig.app.toggle_tool_window(ToolWin::Shape(d.id));
        rig.settle();
        assert_eq!(rig.app.tools.host.open, None, "{what}");
        assert_eq!(rig.app.ui.overlay(), None, "{what}");
        assert!(*rig.app.doc.data() == data, "{what}");
    }
}

fn ghost(rig: &Rig) -> (Vec<Vec<i64>>, usize) {
    let g = &rig.app.canvas.ghost;
    (
        g.loops.iter().map(|l| l.pts.clone()).collect(),
        g.hide.len(),
    )
}

/// Esc with the panel put away ends the tool as it does with the panel there.
#[test]
fn esc_ends_a_tool_that_is_put_away() {
    let mut rig = Rig::with(&offset::OFFSET, NARROW, 1.);
    let p = beside(&rig);
    rig.click(p);
    rig.escape();
    assert_eq!(rig.app.tools.host.open, None);
    assert!(!rig.app.doc.selection().is_empty());
    assert!(rig.app.canvas.ghost.loops.is_empty());
}

/// The inspector that lay over the drawing before the tool lies there again after it.
#[test]
fn an_inspector_that_lay_over_the_drawing_stays_there() {
    let mut rig = Rig::new(drawing_for(&offset::OFFSET), NARROW, 1.);
    rig.app.ui.reveal_panel(Side::Right);
    rig.settle();
    assert!(rig.has(tr("Keep proportions")));
    open(&mut rig.app, offset::ID);
    rig.settle();
    rig.escape();
    assert!(rig.app.ui.panel_visible(Side::Right));
    assert!(rig.has(tr("Keep proportions")));
}

/// Fillet rounds the points picked on the drawing. In a narrow window: open it, put it away with a click on the drawing, pick
/// points there, bring it back and apply.
#[test]
fn points_are_picked_for_a_tool_that_is_put_away() {
    let mut app = drawing_for(&corners::CORNERS_TOOL);
    app.canvas.mode = crate::app::Mode::Node;
    let shape = app.doc.data().loops[1].id;
    app.doc.set_selection([shape].into());
    app.canvas.node_edit = Some(shape);
    let mut rig = Rig::new(app, NARROW, 1.);
    let win = ToolWin::Shape(corners::ID);
    rig.app.toggle_tool_window(win);
    rig.settle();
    let none = tr("Select points first: click one, Shift-click or drag a box for several.");
    assert!(rig.has(none), "{:?}", rig.texts);
    let p = beside(&rig);
    rig.click(p);
    assert_eq!(rig.parts(), None);
    assert_eq!(rig.app.canvas.node_edit, Some(shape), "still at its points");
    let c = &rig.app.canvas;
    let at = rig.view().min + c.offset + vec2(130. * c.scale, -100. * c.scale);
    rig.click(at);
    assert_eq!(rig.app.canvas.node_sel.len(), 1);
    assert!(rig.app.tools.host.is_open(corners::ID));
    rig.app.toggle_tool_window(win);
    rig.settle();
    assert!(rig.has("1 point selected."), "{:?}", rig.texts);
    let before = points(&rig.app);
    let apply = rig.button("Apply").center();
    rig.click(apply);
    let after = points(&rig.app);
    assert_eq!((&after[0], &after[2]), (&before[0], &before[2]));
    // one corner of four became an arc
    let corners = |p: &[i64]| {
        before[1]
            .chunks(2)
            .filter(|c| p.chunks(2).any(|q| q == *c))
            .count()
    };
    assert_eq!(corners(&after[1]), 3);
}

/// With the tool put away, Esc closes what is in front of the drawing first: the Checks list or the navigator. The next one ends
/// the tool.
#[test]
fn esc_closes_what_is_in_front_before_a_tool_that_is_put_away() {
    type Front = (&'static str, fn(&mut App), fn(&App) -> bool);
    let fronts: [Front; 2] = [
        ("checks", |a| a.ui.open_checks(), |a| a.ui.win.checks),
        (
            "navigator",
            |a| a.ui.toggle_panel(Side::Left),
            |a| a.ui.panel_visible(Side::Left),
        ),
    ];
    for (what, open_it, there) in fronts {
        let mut rig = Rig::with(&offset::OFFSET, NARROW, 1.);
        let p = beside(&rig);
        rig.click(p);
        open_it(&mut rig.app);
        rig.settle();
        assert!(there(&rig.app) && rig.parts().is_none(), "{what}");
        rig.escape();
        assert!(!there(&rig.app), "{what}: it closes");
        assert!(rig.app.tools.host.is_open(offset::ID), "{what}");
        rig.escape();
        assert_eq!(rig.app.tools.host.open, None, "{what}");
        assert!(!rig.app.doc.selection().is_empty(), "{what}");
    }
}
