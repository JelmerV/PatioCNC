//! The Circle tool draws an exact native circle (native curves CV2d, increment 4): two half arcs, no `cr` mark, one undo step,
//! a "Circle" in the object list, a hole for Drill and Bore, sized exactly in the inspector, saved as a curve.
use super::*;
use crate::app::DrawKind;
use patiocnc_core::commands::curves::contour_of;
use patiocnc_core::curve::Contour;
use patiocnc_core::model::{LoopData, Operation, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{objects, shapes};

impl Rig {
    /// The Circle tool (the Ellipse tool in its circle mode), with snapping off.
    fn circle_tool() -> Self {
        let mut r = Rig::new();
        r.app.choose_tool(Mode::Ellipse);
        r.app.canvas.shapes.circle_mode = true;
        r
    }
    /// The one shape drawn.
    fn only(&self) -> &LoopData {
        let l = &self.app.doc.data().loops;
        assert_eq!(l.len(), 1, "one shape");
        &l[0]
    }
}

/// The shape is an exact native circle of centre `c` and radius `r`: the contour `Contour::circle_of` makes, no `cr` mark.
fn assert_native_circle(a: &crate::app::App, l: &LoopData, c: [f64; 2], r: f64) {
    assert!(l.is_native() && l.cr.is_none() && l.el.is_none(), "{l:?}");
    let k = contour_of(&a.doc, l.id).expect("a curve");
    assert_eq!(k.segs.len(), 2, "two half arcs: {k:?}");
    let (kc, kr) = k.circle().expect("a circle");
    assert!(
        (kc[0] - c[0]).abs() < 1e-9 && (kc[1] - c[1]).abs() < 1e-9 && (kr - r).abs() < 1e-9,
        "{kc:?} {kr}"
    );
    assert!(shapes::is_circle(l));
}

#[test]
fn the_circle_tool_draws_an_exact_native_circle_selected_in_one_step() {
    let mut r = Rig::circle_tool();
    let could_undo = r.app.doc.history().undo_len();
    r.drag_with(at(50.0, 40.0), at(62.0, 40.0), Modifiers::NONE);
    let id = r.only().id;
    assert_native_circle(&r.app, r.only(), [50.0, 40.0], 12.0);
    assert_eq!(
        contour_of(&r.app.doc, id),
        Contour::circle_of([50.0, 40.0], 12.0).ok().as_ref()
    );
    assert_eq!(r.app.doc.selection(), &Selection::from([id]));
    assert_eq!(r.app.canvas.mode, Mode::Select);
    // its box is the circle's, not its lowering's: the inspector's width and height are its diameter
    let b = shapes::bbox(r.only()).expect("a box");
    assert_eq!(b, [38.0, 28.0, 62.0, 52.0]);
    // a Circle, exact, in the object list and the history
    let row = objects::rows(r.app.doc.data())
        .into_iter()
        .find(|w| w.shapes == [id])
        .expect("a row");
    assert_eq!(
        (row.label.as_str(), row.row_kind),
        ("Circle 1", objects::RowKind::Circle)
    );
    assert_eq!(objects::shape_kind_text(r.only()), "Circle");
    // one undo step takes it away, redo brings the exact circle back
    assert_eq!(r.app.doc.history().undo_len(), could_undo + 1);
    r.app.do_undo();
    assert!(r.app.doc.data().loops.is_empty());
    r.app.do_redo();
    assert_native_circle(&r.app, r.only(), [50.0, 40.0], 12.0);
}

/// The preview is the shape made: the drag's reading holds the native circle the release adds.
#[test]
fn the_preview_is_the_circle_made_and_a_square_ellipse_is_one_too() {
    let r = Rig::circle_tool();
    let e = crate::canvas::draw::evaluate(
        &r.app,
        DrawKind::Circle,
        [10.0, 10.0],
        [10.0, 17.5],
        crate::canvas::snap::Keys::default(),
    );
    let drawing = shapes::Drawing::Circle {
        centre: [10.0, 10.0],
        radius: 7.5,
    };
    assert_eq!(e.drawing, Some(drawing.clone()));
    assert_eq!(e.loops, vec![drawing.shape().expect("a circle")]);
    // the Ellipse tool with Shift (a square box) makes the same exact circle
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Ellipse);
    r.app.canvas.shapes.circle_mode = false;
    r.drag_with(at(20.0, 20.0), at(30.0, 30.0), Modifiers::SHIFT);
    assert_native_circle(&r.app, r.only(), [25.0, 25.0], 5.0);
    // an ellipse is a curve shape as well, and no circle
    let mut r = Rig::new();
    r.app.choose_tool(Mode::Ellipse);
    r.app.canvas.shapes.circle_mode = false;
    r.drag_with(at(20.0, 20.0), at(30.0, 26.0), Modifiers::NONE);
    assert!(shapes::is_round(r.only()) && !shapes::is_circle(r.only()));
    assert!(r.only().is_native() && r.only().el.is_none());
}

/// Typing the centre and the size draws the same exact circle (the typed-value panel's Enter).
#[test]
fn a_typed_circle_is_native_too() {
    let mut r = Rig::circle_tool();
    r.app.canvas.shapes.circle_diam = false;
    r.frame(vec![Event::PointerMoved(at(10.0, 10.0))]);
    for (i, v) in ["30", "20", "8"].into_iter().enumerate() {
        if i > 0 {
            r.key(Key::Tab);
        }
        r.frame(vec![Event::Text(v.into())]);
    }
    r.key(Key::Enter);
    assert_native_circle(&r.app, r.only(), [30.0, 20.0], 8.0);
}

/// `kind` with the flat end mill, 4 mm deep, cutting every shape of `d`.
fn with_op(mut d: ProjectData, kind: OpKind) -> ProjectData {
    let flat = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .expect("a flat end mill")
        .id
        .clone();
    let mut p = shapes::default_op_params(&flat);
    p.kind = kind;
    p.depth = 4.0;
    let id = patiocnc_core::ids::OperationId::from_wire(d.oid + 1).expect("an id");
    d.oid += 1;
    d.ops.push(Operation {
        name: String::new(),
        id,
        p,
    });
    for l in &mut d.loops {
        l.set_operation(Some(id));
    }
    d
}

/// Drill drills a drawn circle at its centre without calling it odd, and Bore cuts it to size, as they did a drawn circle.
#[test]
fn drill_and_bore_take_a_drawn_circle_as_a_hole() {
    use patiocnc_core::toolpath::note::NoteCode;
    let mut r = Rig::circle_tool();
    r.drag_with(at(40.0, 30.0), at(40.0, 36.0), Modifiers::NONE);
    assert_native_circle(&r.app, r.only(), [40.0, 30.0], 6.0);
    let d = r.app.doc.data().clone();
    let drill = patiocnc_core::toolpath::generate(
        &with_op(d.clone(), OpKind::Drill),
        patiocnc_core::model::Units::Metric,
    )
    .expect("a program");
    let codes: Vec<_> = drill.notes.iter().map(|n| n.code).collect();
    assert!(!codes.contains(&NoteCode::DrillNonCircle), "{codes:?}");
    let g = drill.gcode();
    assert!(
        g.lines().any(|l| l.contains("X40")
            && l.contains("Y30")
            && !l.contains("Y30.")
            && !l.contains("X40.")),
        "drilled at the centre:\n{g}"
    );
    let bore = patiocnc_core::toolpath::generate(
        &with_op(d, OpKind::Bore),
        patiocnc_core::model::Units::Metric,
    )
    .expect("a program");
    let codes: Vec<_> = bore.notes.iter().map(|n| n.code).collect();
    assert!(!codes.contains(&NoteCode::BoreNonCircle), "{codes:?}");
    assert!(
        bore.gcode()
            .lines()
            .filter(|l| l.starts_with("G1") || l.starts_with("G2") || l.starts_with("G3"))
            .count()
            > 3
    );
}

/// The inspector's width with Keep proportions on is the diameter: typing one sizes the circle exactly and keeps it native.
#[test]
fn the_inspector_sizes_a_drawn_circle_exactly() {
    use patiocnc_core::commands::modify::{selection_bar_frame, BarEdit};
    let mut r = Rig::circle_tool();
    r.drag_with(at(50.0, 50.0), at(60.0, 50.0), Modifiers::NONE);
    let sel = r.app.doc.selection().clone();
    let old = shapes::bbox(r.only()).expect("a box");
    assert_eq!(old, [40.0, 40.0, 60.0, 60.0]);
    // what the width and height fields send with Keep proportions on: the box from its anchor, 30 wide and high
    let edit = BarEdit {
        fit: Some((old, [40.0, 40.0, 70.0, 70.0])),
        ..Default::default()
    };
    let res = selection_bar_frame(&mut r.app.doc, &sel, edit);
    r.app.command(res);
    r.app.doc.end_continuous();
    assert_native_circle(&r.app, r.only(), [55.0, 55.0], 15.0);
    assert_eq!(
        r.only().native().and_then(|n| n.error_bound()),
        None,
        "still exact"
    );
}

/// A drawn circle is saved with its curve (`cv`, no points) and opens as the same exact circle.
#[test]
fn a_drawn_circle_saves_as_a_curve_and_opens_the_same() {
    let mut r = Rig::circle_tool();
    r.drag_with(at(25.0, 25.0), at(25.0, 35.0), Modifiers::NONE);
    let drawn = contour_of(&r.app.doc, r.only().id)
        .expect("a curve")
        .clone();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("patio-circle-tool-{unique}"));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("circle.patio");
    let path = file.display().to_string();
    assert!(r.app.write_project(&path));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("written")).expect("json");
    assert_eq!(json["v"], patiocnc_core::persistence::CURRENT_VERSION);
    let shape = &json["data"]["loops"][0];
    assert!(
        shape.get("cv").is_some() && shape.get("pts").is_none() && shape.get("cr").is_none(),
        "{shape}"
    );
    let mut b = crate::app::App::new(None);
    b.open(&path);
    assert_eq!(b.ui.error, None);
    let l = &b.doc.data().loops;
    assert_eq!(l.len(), 1);
    assert_eq!(contour_of(&b.doc, l[0].id), Some(&drawn));
    assert_native_circle(&b, &l[0], [25.0, 25.0], 10.0);
    let _ = std::fs::remove_dir_all(&dir);
}
