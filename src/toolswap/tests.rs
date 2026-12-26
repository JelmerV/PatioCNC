use super::*;
use crate::document::Document;
use crate::history::Scope;
use crate::model::Operation;
use crate::shapes;

fn tool(id: &str, shape: &str, dia: f64) -> Tool {
    let mut t = crate::toollib::seed_tools().remove(1);
    (t.id, t.name, t.shape, t.dia) = (id.into(), id.into(), shape.into(), dia);
    t.pd = 1.0;
    t
}

fn vbit(id: &str, dia: f64, angle: f64) -> Tool {
    Tool {
        angle,
        ..tool(id, "vbit", dia)
    }
}

/// A project with these tools and one operation per entry: its kind, tool, second tool and corner or detail tool.
fn project(
    tools: Vec<Tool>,
    ops: &[(OpKind, &str, Option<&str>, Option<&str>)],
) -> crate::model::ProjectFile {
    let mut f = shapes::blank_project();
    f.data.tools = tools;
    f.data.ops.clear();
    for &(kind, main, second, rest) in ops {
        let id = f.data.new_operation_id();
        let mut p = shapes::default_op_params(main);
        p.kind = kind;
        p.tool2 = second.map(Into::into);
        p.rest = rest.map(Into::into);
        f.data.ops.push(Operation {
            id,
            name: String::new(),
            p,
        });
    }
    f
}

fn rack(ids: &[&str]) -> Vec<ToolSlot> {
    let slot = |(i, id): (usize, &&str)| ToolSlot {
        tool_id: id.to_string(),
        number: i as u16 + 1,
        length_offset: None,
        note: String::new(),
    };
    ids.iter().enumerate().map(slot).collect()
}

fn picks(d: &ProjectData, library: &[Tool], rack: &[ToolSlot]) -> Vec<Option<String>> {
    let mut rows = foreign(d, library);
    suggest(d, &mut rows, library, rack);
    rows.into_iter().map(|r| r.pick).collect()
}

fn some(id: &str) -> Option<String> {
    Some(id.into())
}

#[test]
fn only_the_tools_that_cut_and_are_not_in_the_library_are_foreign() {
    let f = project(
        vec![
            tool("x6", "flat", 6.0),
            tool("x3", "flat", 3.0),
            tool("unused", "flat", 8.0),
            tool("mine", "flat", 4.0),
        ],
        &[
            (OpKind::Outside, "x6", None, None),
            (OpKind::Pocket, "x6", None, Some("x3")),
            // a corner tool left from another kind cuts nothing here
            (OpKind::Inside, "mine", None, Some("unused")),
            // in the project and the library neither: there is nothing to compare
            (OpKind::Inside, "lost", None, None),
        ],
    );
    let rows = foreign(&f.data, &[tool("mine", "flat", 4.0)]);
    let got: Vec<_> = rows.iter().map(|r| (r.tool.id.as_str(), r.ops)).collect();
    assert_eq!(got, [("x6", 2), ("x3", 1)]);
    assert!(foreign(&f.data, &f.data.tools).is_empty());
}

#[test]
fn a_tool_in_two_roles_of_one_operation_counts_it_once() {
    let ops = [(OpKind::Relief, "b", Some("f"), Some("b"))];
    let f = project(vec![tool("b", "ball", 6.0), tool("f", "flat", 6.0)], &ops);
    let rows = foreign(&f.data, &[]);
    assert_eq!(rows.iter().map(|r| r.ops).collect::<Vec<_>>(), [1, 1]);
}

#[test]
fn the_rack_comes_first_then_the_library() {
    let f = project(
        vec![tool("x6", "flat", 6.0)],
        &[(OpKind::Outside, "x6", None, None)],
    );
    let library = [
        tool("six", "flat", 6.0),
        tool("quarter", "flat", 6.35),
        tool("ball", "ball", 6.0),
        tool("three", "flat", 3.0),
    ];
    let d = &f.data;
    // the same cutter in the rack, whatever is nearer the front
    let r = rack(&["quarter", "ball", "six"]);
    assert_eq!(picks(d, &library, &r), [some("six")]);
    // the nearest in the rack before the same one that is not loaded
    assert_eq!(picks(d, &library, &rack(&["quarter"])), [some("quarter")]);
    // nothing near in the rack
    let r = rack(&["three", "ball", "", "gone"]);
    assert_eq!(picks(d, &library, &r), [some("six")]);
    assert_eq!(picks(d, &library[2..], &[]), [None], "nothing comes near");
}

#[test]
fn the_smaller_of_two_as_near_is_suggested() {
    let f = project(
        vec![tool("x6", "flat", 6.0)],
        &[(OpKind::Outside, "x6", None, None)],
    );
    let library = [tool("big", "flat", 7.0), tool("small", "flat", 5.0)];
    assert_eq!(picks(&f.data, &library, &[]), [some("small")]);
}

#[test]
fn a_drilled_hole_keeps_its_size() {
    let f = project(
        vec![tool("x6", "flat", 6.0)],
        &[
            (OpKind::Drill, "x6", None, None),
            (OpKind::Outside, "x6", None, None),
        ],
    );
    let near = [tool("quarter", "flat", 6.35)];
    assert_eq!(picks(&f.data, &near, &rack(&["quarter"])), [None]);
    let mut rows = foreign(&f.data, &near);
    rows[0].pick = some("quarter");
    assert!(note(&f.data, &rows, 0, &near).unwrap().contains("holes"));
    let same = [tool("six", "flat", 6.0)];
    assert_eq!(picks(&f.data, &same, &[]), [some("six")]);
}

#[test]
fn a_groove_on_the_line_keeps_its_width() {
    let ops = [
        (OpKind::Online, "x6", None, None),
        (OpKind::Online, "xv", None, None),
    ];
    let f = project(vec![tool("x6", "flat", 6.0), vbit("xv", 6.0, 90.0)], &ops);
    let near = [tool("quarter", "flat", 6.35), vbit("v90", 6.35, 90.0)];
    // a V-bit's groove is as wide as it is deep, whatever the bit's diameter
    assert_eq!(picks(&f.data, &near, &[]), [None, some("v90")]);
    let mut rows = foreign(&f.data, &near);
    rows[0].pick = some("quarter");
    let said = note(&f.data, &rows, 0, &near).unwrap();
    assert!(said.contains("grooves"), "{said}");
    let same = [tool("six", "flat", 6.0)];
    assert_eq!(picks(&f.data, &same, &[]), [some("six"), None]);
}

#[test]
fn a_v_bit_is_replaced_by_one_of_its_angle() {
    let f = project(
        vec![vbit("x", 6.0, 90.0), tool("f", "flat", 6.0)],
        &[(OpKind::VCarve, "x", Some("f"), None)],
    );
    let library = [
        vbit("v60", 6.0, 60.0),
        vbit("v90", 6.35, 90.0),
        tool("six", "flat", 6.0),
    ];
    assert_eq!(picks(&f.data, &library, &[]), [some("v90"), some("six")]);
    assert_eq!(picks(&f.data, &library[..1], &[]), [None, None]);
    // the second tool stays an end mill
    let old = &f.data.tools[1];
    assert!(fits(&f.data, old, &library[2]) && !fits(&f.data, old, &library[0]));
}

#[test]
fn a_corner_tool_stays_smaller_than_the_main_one() {
    let f = project(
        vec![tool("x4", "flat", 4.0), tool("x3", "flat", 3.0)],
        &[(OpKind::Pocket, "x4", None, Some("x3"))],
    );
    let library = [tool("eighth", "flat", 3.175)];
    assert_eq!(picks(&f.data, &library, &[]), [some("eighth"), None]);
    let mut rows = foreign(&f.data, &library);
    rows[0].pick = some("eighth");
    rows[1].pick = some("eighth");
    let said = note(&f.data, &rows, 1, &library).unwrap();
    assert!(said.contains("corners stay uncut"), "{said}");
}

#[test]
fn replacing_reaches_every_operation_in_one_step_and_undo_puts_all_back() {
    let mut f = project(
        vec![
            tool("x6", "flat", 6.0),
            tool("x3", "flat", 3.0),
            vbit("xv", 6.0, 90.0),
        ],
        &[
            (OpKind::Outside, "x6", None, None),
            (OpKind::Pocket, "x6", None, Some("x3")),
            (OpKind::VCarve, "xv", Some("x6"), None),
            (OpKind::Outside, "xv", None, None),
        ],
    );
    let library = [tool("six", "flat", 6.0), tool("three", "flat", 3.0)];
    f.data.tools.extend(library.iter().cloned());
    f.data.ops[0].p.pass_depth = Some(5.0);
    f.data.ops[0].p.custom = Some(Default::default());
    let mut doc = Document::new(f, String::new());
    let before = doc.data().ops.clone();
    let mut rows = foreign(doc.data(), &library);
    suggest(doc.data(), &mut rows, &library, &[]);
    let swaps = swaps(&rows);
    assert_eq!(swaps.len(), 2, "no V-bit to suggest: {swaps:?}");
    let tools = doc.data().tools.clone();
    let done = crate::commands::project::replace_tools(&mut doc, &swaps, &tools).unwrap();
    assert_eq!(done.value, 3);
    let refs: Vec<Vec<&str>> = (doc.data().ops.iter())
        .map(|o| o.p.tool_refs().collect())
        .collect();
    assert_eq!(
        refs,
        [
            vec!["six"],
            vec!["six", "three"],
            vec!["xv", "six"],
            vec!["xv"]
        ]
    );
    // a pass deeper than the new tool takes is not kept
    assert_eq!(doc.data().ops[0].p.pass_depth, None);
    assert_eq!(doc.history().undo_len(), 1);
    doc.undo(Scope::All);
    assert_eq!(doc.data().ops, before);
}
