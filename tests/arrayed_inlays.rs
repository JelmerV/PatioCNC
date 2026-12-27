//! An inlay on a Part whose instance is an original of a live array is refused wherever one on a loose original is: the picker, the
//! project check and generation. The array would cut the pocket in every cell, and one plug is made.
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::pieces::generate_parts;
use patiocnc_core::selection::Selection;
use patiocnc_core::{
    arrays, generate, inspect, load_project_with_report, nesting, parts, save_project, shapes, why,
};

/// A closed rectangle without an operation.
fn drawing() -> (ProjectData, Selection) {
    let mut d = shapes::blank_project().data;
    d.loops
        .push(shapes::new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None));
    patiocnc_core::ids::normalize(&mut d);
    let shape = one(d.loops[0].id);
    (d, shape)
}

fn one(id: ObjectId) -> Selection {
    [id].into_iter().collect()
}

/// Two columns with a 10 mm gap: the first copy lies exactly where the plug of an inlay on the original goes.
fn two_columns() -> GridArray {
    GridArray {
        cols: 2,
        rows: 1,
        sx: 10.0,
        sy: 10.0,
        ..GridArray::default()
    }
}

/// The rectangle in `depth` Parts, one inside the other, with the instance on the drawing in a live array.
fn arrayed(depth: usize, array: GridArray) -> (ProjectData, Selection) {
    let (mut d, shape) = drawing();
    let mut top = parts::make_part(&mut d, &shape, "Star").unwrap();
    for _ in 1..depth {
        top = put_in_group(&mut d, top);
    }
    arrays::create_for(&mut d, &one(top), array);
    assert!(d.instances.iter().all(|i| i.arr.is_some()));
    (d, shape)
}

/// Puts the instance `inner` into a new Part, placed where the drawing's origin is.
fn put_in_group(d: &mut ProjectData, inner: ObjectId) -> ObjectId {
    let at = d.instances.iter().position(|i| i.id == inner).unwrap();
    let child = d.instances.remove(at);
    let part = patiocnc_core::ids::fresh(d);
    d.parts.push(PartDef {
        id: part,
        name: "Panel".into(),
        children: vec![child],
        ..PartDef::default()
    });
    let top = patiocnc_core::ids::fresh(d);
    d.instances.push(PartInstance {
        id: top,
        part,
        ..PartInstance::default()
    });
    assert!(nesting::check(d).is_ok());
    top
}

/// What the picker, the project check and both ways to generate say of an inlay on `shape`, which is added when the project has none.
/// All of them refuse it, or none does.
fn said(d: &ProjectData, shape: &Selection) -> Option<(&'static str, Vec<String>)> {
    let with = with_inlay(d, shape);
    let picker = parts::inlay_refused(d, shape);
    assert_eq!(why::add_operation(d, shape, OpKind::Inlay), picker);
    let project = parts::inlay_conflicts(&with).into_iter().map(|c| c.1);
    let project: Vec<String> = project.collect();
    assert_eq!(picker.is_some(), !project.is_empty(), "{project:?}");
    for units in [Units::Metric, Units::Imperial] {
        let first = project.first().cloned();
        assert_eq!(generate(&with, units).err(), first);
        assert_eq!(generate_parts(&with, units).err(), first);
    }
    picker.map(|p| (p, project))
}

fn with_inlay(d: &ProjectData, shape: &Selection) -> ProjectData {
    let mut with = d.clone();
    if with.ops.is_empty() {
        shapes::add_operation(&mut with, shape, OpKind::Inlay);
    }
    with
}

#[test]
fn an_arrayed_part_gets_the_messages_of_an_arrayed_shape() {
    for mirrored in [false, true] {
        let array = GridArray {
            mir_col_x: mirrored,
            ..two_columns()
        };
        let (mut loose, shape) = drawing();
        arrays::create_for(&mut loose, &shape, array.clone());
        let expected = said(&loose, &shape);
        let (picker, project) = expected.as_ref().expect("a loose original is refused");
        assert!(picker.contains("flatten the live array"), "{picker}");
        assert_eq!(project.len(), 1, "the pocket's operation: {project:?}");
        // the Part itself, or one inside others that the array repeats
        for depth in 1..=3 {
            let (d, shape) = arrayed(depth, array.clone());
            assert_eq!(said(&d, &shape), expected, "{depth} deep");
        }
    }
}

#[test]
fn a_plug_and_a_layer_operation_on_an_arrayed_part_are_refused_too() {
    for depth in [1, 2] {
        let (d, shape) = arrayed(depth, two_columns());
        for kind in [OpKind::Inlay, OpKind::Plug] {
            let mut with = with_inlay(&d, &shape);
            with.ops.truncate(1);
            with.loops.clear();
            with.ops[0].p.kind = kind;
            assert_eq!(parts::inlay_conflicts(&with).len(), 1, "{kind:?}");
            let layer = with.parts[0].loops[0].lay.unwrap_or(LayerId::FIRST);
            with.parts[0].loops[0].ops.clear();
            assert!(parts::inlay_conflicts(&with).is_empty(), "nothing is cut");
            with.ops[0].p.layers = vec![layer];
            assert_eq!(parts::inlay_conflicts(&with).len(), 1, "by layer");
            assert!(generate(&with, Units::Metric).is_err());
        }
    }
}

#[test]
fn only_what_the_array_cuts_more_than_once_is_refused() {
    // an array of one cell repeats nothing
    let one_cell = GridArray {
        cols: 1,
        ..two_columns()
    };
    for depth in [1, 2] {
        let (d, shape) = arrayed(depth, one_cell.clone());
        assert_eq!(said(&d, &shape), None);
    }
    // a skipped original is not cut, and neither are its copies: the placement beside it is the only one
    let (mut d, shape) = arrayed(1, two_columns());
    let original = d.instances[0].id;
    let beside = parts::duplicate_instance(&mut d, original, 0.0, 60.0).unwrap();
    assert!(d
        .instances
        .iter()
        .any(|i| i.id == beside && i.arr.is_none()));
    parts::set_skip(&mut d, &one(original), true);
    assert_eq!(said(&d, &shape), None);
    // the other way round the array cuts it
    parts::set_skip(&mut d, &one(original), false);
    parts::set_skip(&mut d, &one(beside), true);
    assert!(said(&d, &shape).is_some());

    // the same for a Part skipped inside the arrayed one and placed once beside it
    let (mut d, shape) = arrayed(2, two_columns());
    let panel = d.parts.iter().position(|p| !p.children.is_empty()).unwrap();
    let mut beside = d.parts[panel].children[0].clone();
    beside.id = patiocnc_core::ids::fresh(&mut d);
    beside.y += 60.0;
    d.instances.push(beside);
    d.parts[panel].children[0].skip = true;
    assert_eq!(said(&d, &shape), None);
    // and for a shape of another Part than the arrayed one
    d.parts[panel].children.clear();
    assert_eq!(said(&d, &shape), None);
}

#[test]
fn a_project_saved_with_such_an_inlay_opens_and_says_why_it_is_not_cut() {
    let dir = std::env::temp_dir().join(format!("patio-arrayed-inlays-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for depth in [1, 2] {
        let (d, shape) = arrayed(depth, two_columns());
        let mut f = shapes::blank_project();
        f.data = with_inlay(&d, &shape);
        let text = save_project(&f).unwrap();
        let (opened, notes) = load_project_with_report(&text).unwrap();
        assert!(notes.is_empty());
        assert!(opened.data == f.data, "opening it changes nothing");
        let refused = parts::inlay_conflicts(&opened.data);
        assert_eq!(refused.len(), 1);

        let path = dir.join(format!("{depth}.patio"));
        std::fs::write(&path, &text).unwrap();
        let report = inspect::run(&inspect::Request {
            command: inspect::Command::Validate,
            file: path.to_str().unwrap(),
            machine: None,
            units: Units::Metric,
        });
        assert_eq!(report.outcome, inspect::Outcome::Errors);
        let texts: Vec<String> = (report.problems.iter())
            .map(|p| serde_json::to_value(p).unwrap()["text"].to_string())
            .collect();
        assert!(
            texts.iter().any(|t| t.contains("flatten the array first")),
            "{texts:?}"
        );

        // removing the array leaves one placement, which is cut again
        let mut d = opened.data;
        let id = d.arrays[0].id;
        arrays::remove(&mut d, id);
        assert_eq!(said(&d, &shape), None);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command that does nothing says what is in the way in the document's follow note (G17), and makes no undo step.
#[test]
fn a_command_that_does_nothing_says_why() {
    use patiocnc_core::commands::{arrays, parts as commands};
    use patiocnc_core::document::Document;
    use patiocnc_core::history::Scope;
    use patiocnc_core::ids::ObjectId;
    use patiocnc_core::model::GridArray;
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes;

    let mut f = shapes::blank_project();
    f.data.loops = (0..3)
        .map(|k| 40.0 * k as f64)
        .map(|x| shapes::new_rect([x, 10.0], [x + 20.0, 30.0], 0.0, None))
        .collect();
    patiocnc_core::ids::normalize(&mut f.data);
    let ids: Vec<ObjectId> = f.data.loops.iter().map(|l| l.id).collect();
    shapes::add_inlay(&mut f.data, &[ids[0]].into());
    let part = patiocnc_core::parts::make_part(&mut f.data, &[ids[1]].into(), "P").unwrap();
    let held = f.data.parts[0].loops[0].id;
    let mut doc = Document::new(f, String::new());
    let start = doc.data().clone();
    let grid = |cols| GridArray {
        cols,
        sx: 30.0,
        ..GridArray::default()
    };
    let mut says = |what: &str, f: &dyn Fn(&mut Document)| {
        f(&mut doc);
        let note = doc.take_follow_note().unwrap_or_default();
        assert!(note.contains(what), "{what}: {note:?}");
        assert!(note.contains(" did nothing. "), "{note}");
        assert!(*doc.data() == start && !doc.can_undo(Scope::All), "{what}");
    };
    let array = |doc: &mut Document, sel: Selection, flat| {
        let made = arrays::create_for(doc, &sel, grid(3), flat).unwrap();
        assert!(made.value.is_empty());
    };
    says("one plug for one pocket", &|d| {
        array(d, [ids[0]].into(), false)
    });
    says("is in a group", &|d| array(d, [held].into(), true));
    says("holds a group", &|d| {
        arrays::copy_grid(d, &[part].into(), &grid(3)).unwrap();
    });
    says("holds a group", &|d| {
        arrays::copy_steps(d, &[part].into(), &[], [0.0; 2], [0.0; 2]).unwrap();
    });
    says("cannot hold another part", &|d| {
        commands::make_part(d, &[part].into()).unwrap();
    });
    says("Select a group first", &|d| {
        commands::make_unique(d, &[ids[2]].into()).unwrap();
    });
    says("Select a group first", &|d| {
        commands::break_into_shapes(d, &[ids[2]].into()).unwrap();
    });
}
