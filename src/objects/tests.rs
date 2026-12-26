use super::*;
use crate::selection::Selection;
use crate::shapes;

#[test]
fn layer_edits_report_membership_per_shape_even_when_the_same_operation_still_cuts() {
    let mut d = project();
    let target = d.add_layer("Cut");
    let selected = [d.loops[0].id].into_iter().collect();
    crate::shapes::add_operation(&mut d, &selected, OpKind::Outside);
    let id = d.ops[0].id;
    d.ops[0].p.layers = vec![target];
    let ids = [d.loops[0].id, d.loops[1].id];
    let mut moved = d.clone();
    assert!(move_to_layer(&mut moved, &ids, target));
    assert_eq!(assignment_changes(&d, &moved), [(id, 1, 0)]);
    let mut deleted = moved.clone();
    assert!(delete_layer(&mut deleted, target));
    assert_eq!(assignment_changes(&moved, &deleted), [(id, 0, 1)]);
    assert_eq!(
        deleted.loops.iter().map(|l| l.id).collect::<Vec<_>>(),
        d.loops.iter().map(|l| l.id).collect::<Vec<_>>()
    );
}

#[test]
fn layer_move_refuses_locked_or_hidden_members_of_a_selection_unit() {
    let mut d = project();
    let target = d.add_layer("Target");
    let source = d.add_layer("Source");
    let id = d.loops[0].id;
    make_text(&mut d, &[0, 1]);
    d.loops[1].lay = Some(source);
    for case in 0..6 {
        let mut candidate = d.clone();
        match case {
            0 => candidate.loops[1].lock = true,
            1 => candidate.layer_mut(source).unwrap().locked = true,
            2 => candidate.layer_mut(target).unwrap().locked = true,
            3 => candidate.loops[1].hide = true,
            4 => candidate.layer_mut(target).unwrap().hidden = true,
            _ => candidate.groups[0].locked = true,
        }
        assert!(!move_to_layer(&mut candidate, &[id], target), "case {case}");
        assert_eq!(
            candidate.loops,
            d.loops
                .iter()
                .zip(&candidate.loops)
                .map(|(old, new)| {
                    let mut expected = new.clone();
                    expected.lay = old.lay;
                    expected
                })
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_search_shows_the_groups_around_what_it_finds_and_not_what_is_beside_it() {
    let mut d = project();
    let selected = [d.loops[0].id, d.loops[1].id].into_iter().collect();
    let a = crate::parts::make_part(&mut d, &selected, "Bracket").unwrap();
    let b = crate::parts::duplicate_instance(&mut d, a, 120.0, 0.0).unwrap();
    set_name(&mut d, &[b], "Spare");
    let shown = |q: &str| {
        let index = ObjectIndex::new(&d);
        let t = index.tree(q, &HashSet::new());
        let name = |l: &Line| (l.depth, index.rows[l.row].label.clone());
        (t.lines.iter().map(name).collect::<Vec<_>>(), t.found)
    };
    let row = |depth: usize, name: &str| (depth, name.to_string());
    // a copy by its own name: closed, as nothing in it is found
    assert_eq!(shown("spare"), (vec![row(0, "Spare")], [b].into()));
    let (lines, found) = shown("rect");
    let both = [
        row(0, "Bracket #1"),
        row(1, "Rectangle 1"),
        row(0, "Spare"),
        row(1, "Rectangle 1"),
    ];
    assert_eq!(lines, both);
    assert_eq!(found, [d.parts[0].loops[0].id].into(), "the one shape");
    assert!(shown("bore").0.is_empty());
}

#[test]
fn groups_come_first_and_say_how_many_copies_they_have() {
    let mut d = project();
    let sel = [d.loops[1].id, d.loops[2].id].into_iter().collect();
    let a = crate::parts::make_part(&mut d, &sel, "Holes").unwrap();
    assert_eq!(rows(&d)[0].kind, "Independent group");
    let b = crate::parts::duplicate_instance(&mut d, a, 0.0, 30.0).unwrap();
    let r = rows(&d);
    let labels: Vec<&str> = r.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["Holes #1", "Holes #2", "Rectangle 1", "Point 1"]);
    let group = r[0].group.unwrap();
    assert_eq!((group.part, group.copies), (d.parts[0].id, 2));
    assert_eq!(r[0].kind, "Linked group · 2 copies");
    assert_eq!(r[1].shapes, [b]);
    assert!(set_hidden(&mut d, &[b], true) && set_locked(&mut d, &[b], true));
    assert!(crate::parts::set_skip(
        &mut d,
        &[b].into_iter().collect(),
        true
    ));
    let r = rows(&d);
    assert!(r[1].hidden && r[1].locked && r[1].skipped && !r[0].skipped);
    assert!(set_name(&mut d, &[b], "Spare"));
    assert_eq!(rows(&d)[1].label, "Spare");
    let part = d.parts[0].id;
    assert!(rename_part(&mut d, part, "Bracket") && !rename_part(&mut d, part, " "));
    assert_eq!(rows(&d)[0].label, "Bracket #1");
}

/// A copy in another group counts too, on the badge and in the number of each.
#[test]
fn copies_in_other_groups_are_counted() {
    let mut d = project();
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let one = crate::parts::make_part(&mut d, &[ids[1]].into(), "Hole").unwrap();
    let two = crate::parts::duplicate_instance(&mut d, one, 0.0, 30.0).unwrap();
    let mut doc = crate::document::Document::new(
        crate::model::ProjectFile {
            data: d,
            ..shapes::blank_project()
        },
        String::new(),
    );
    crate::commands::groups::group(&mut doc, &[two, ids[0]].into()).unwrap();
    let d = doc.data();
    let index = ObjectIndex::new(d);
    let hole = |r: &&Row| r.label.starts_with("Hole");
    let holes: Vec<&Row> = index.rows.iter().filter(hole).collect();
    let said: Vec<_> = holes
        .iter()
        .map(|r| (r.label.as_str(), r.group.unwrap().copies, r.scope.is_some()))
        .collect();
    assert_eq!(said, [("Hole #1", 2, false), ("Hole #2", 2, true)]);
    let first = d.instances.iter().find(|i| i.id == one).unwrap();
    assert_eq!(instance_label(d, first), "Hole #1");
    // the way to the one in the group, for the list to open there
    let nested = holes[1].shapes[0];
    let path = index.path(nested).unwrap();
    let open = path[..1].iter().copied().collect();
    let lines = index.tree("", &open).lines;
    let line = lines.iter().find(|l| l.key == path[1]).unwrap();
    assert_eq!((line.depth, index.rows[line.row].shapes[0]), (1, nested));
    assert_eq!(index.selects(holes[1]), [ids[1]], "the shape in it");
}

/// The name, lock and eye of a shape or group in a group, by its own id.
#[test]
fn what_is_in_a_group_is_named_hidden_and_locked_too() {
    let mut d = project();
    make_text(&mut d, &[1, 2]);
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    crate::parts::make_part(&mut d, &ids.iter().copied().collect(), "G").unwrap();
    d.parts[0].groups[0].locked = true;
    let inside: Vec<ObjectId> = d.parts[0].loops.iter().map(|l| l.id).collect();
    assert!(set_name(&mut d, &inside[..1], "Edge"));
    assert!(set_hidden(&mut d, &inside[..1], true));
    let of = |d: &ProjectData| ObjectIndex::new(d).rows[1..].to_vec();
    let r = of(&d);
    assert_eq!((r[0].label.as_str(), r[0].hidden), ("Edge", true));
    assert!(r[1].row_kind == RowKind::Text && r[1].locked, "by its text");
    assert!(set_locked(&mut d, &r[1].shapes, false));
    assert!(!of(&d)[1].locked && !d.parts[0].groups[0].locked);
    assert_eq!(ObjectIndex::new(&d).hidden_objects, 1);
    let all = everything(&d);
    assert!(set_hidden(&mut d, &all, false));
    assert_eq!(ObjectIndex::new(&d).hidden_objects, 0);
}

/// *+ Op* of a layer: one operation for everything on it, in groups too, and what comes on it later.
#[test]
fn an_operation_for_a_layer_cuts_what_is_on_it_now_and_later() {
    let mut d = project();
    let lay = d.add_layer("Cut");
    assert!(
        layer_operation_why(&d, lay, OpKind::Pocket).is_some(),
        "empty"
    );
    d.loops[0].lay = Some(lay);
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    crate::parts::make_part(&mut d, &ids[..2].iter().copied().collect(), "G").unwrap();
    assert_eq!(select_layer(&d, lay).len(), 1);
    assert_eq!(
        layer_operation_why(&d, lay, OpKind::Drill),
        Some(crate::why::DRILL_POINTS)
    );
    assert!(!add_layer_operation(&mut d, lay, OpKind::Drill) && d.ops.is_empty());
    assert!(add_layer_operation(&mut d, lay, OpKind::Pocket));
    assert_eq!(d.act, Some(d.ops[0].id));
    let cut = |d: &ProjectData| {
        let all = crate::expand::cutting(d);
        all.loops.iter().filter(|l| !l.ops.is_empty()).count()
    };
    assert_eq!(cut(&d), 1);
    let index = ObjectIndex::new(&d);
    let row = index.layers.iter().find(|l| l.layer.id == lay).unwrap();
    assert_eq!((row.count, row.ops.clone()), (1, vec![d.ops[0].id]));
    d.loops[0].lay = Some(lay);
    assert_eq!(cut(&d), 2);
}

fn project() -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops = vec![
        shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
        shapes::new_circle([10.0, 10.0], 2.0, None),
        shapes::new_circle([90.0, 10.0], 2.0, None),
        shapes::new_point([50.0, 30.0], None),
    ];
    crate::ids::normalize(&mut d);
    d
}

/// Makes these shapes the letters of one text, which are selected, moved and listed together.
fn make_text(d: &mut ProjectData, letters: &[usize]) {
    let spec = r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#;
    d.groups.push(crate::model::ShapeGroup {
        id: 7,
        name: "Text: ab".into(),
        locked: false,
        linked: None,
        generated: None,
        text: Some(serde_json::from_str(spec).unwrap()),
    });
    for k in letters {
        d.loops[*k].grp = Some(7);
    }
}

#[test]
fn unnamed_shapes_are_called_by_kind_and_number_and_names_replace_that() {
    let mut d = project();
    let r = rows(&d);
    assert_eq!(
        r.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
        ["Rectangle 1", "Circle 1", "Circle 2", "Point 1"]
    );
    assert_eq!(
        r.iter().map(|r| r.row_kind).collect::<Vec<_>>(),
        [
            RowKind::Rect,
            RowKind::Circle,
            RowKind::Circle,
            RowKind::Point
        ]
    );
    assert!(r.iter().all(|r| !r.named));
    let first = vec![d.loops[0].id];
    assert!(set_name(&mut d, &first, "Outer edge "));
    assert!(
        !set_name(&mut d, &first, "Outer edge "),
        "the same name again changes nothing"
    );
    let r = rows(&d);
    assert_eq!(r[0].label, "Outer edge");
    assert!(r[0].named);
    assert_eq!(r[0].kind, "Rectangle");
    assert_eq!(r[2].label, "Circle 2", "the other numbers stay");
    assert_eq!(shape_label(&d, first[0]), "Outer edge");
    assert!(set_name(&mut d, &first, "  "));
    assert_eq!(rows(&d)[0].label, "Rectangle 1");
}

#[test]
fn imported_svg_shapes_keep_geometry_kind_and_remain_searchable_by_filename() {
    let mut d = project();
    d.groups.push(crate::model::ShapeGroup {
        id: 9,
        name: "bracket.svg".into(),
        locked: false,
        linked: None,
        generated: None,
        text: None,
    });
    d.loops[1].grp = Some(9);
    d.loops[2].grp = Some(9);
    let r = rows(&d);
    assert_eq!(r[1].label, "Circle 1");
    assert_eq!(r[1].row_kind, RowKind::Circle);
    assert_eq!(r[2].label, "Circle 2");
    assert!(row_matches(&d, &r[1], "bracket"));
    assert!(!row_matches(&d, &r[0], "bracket"));
}

#[test]
fn search_finds_names_kinds_operations_and_layers() {
    let mut d = project();
    let first = vec![d.loops[0].id];
    set_name(&mut d, &first, "Outer edge");
    crate::shapes::add_operation(&mut d, &[first[0]].into_iter().collect(), OpKind::Outside);
    let id = d.act.unwrap();
    let lay = d.add_layer("Hardware");
    d.loops[1].lay = Some(lay);
    let r = rows(&d);
    let hits = |q: &str| {
        r.iter()
            .filter(|x| row_matches(&d, x, q))
            .map(|x| x.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(hits("outer"), ["Outer edge"]);
    assert_eq!(
        hits("EDGE rect"),
        ["Outer edge"],
        "every word, any case, in the name or kind"
    );
    assert_eq!(hits("profile"), ["Outer edge"], "the operation's name");
    assert_eq!(hits("hardware"), ["Circle 1"], "the layer's name");
    assert_eq!(hits("circle").len(), 2);
    assert_eq!(hits("").len(), 4);
    assert!(hits("drill").is_empty());
    assert_eq!(r[0].ops, vec![id]);
}

#[test]
fn hiding_and_locking_a_row_reach_the_canvas_rules() {
    let mut d = project();
    let (h, l) = (vec![d.loops[1].id], vec![d.loops[2].id]);
    assert!(set_hidden(&mut d, &h, true));
    assert!(set_locked(&mut d, &l, true));
    assert!(d.shape_hidden(&d.loops[1]) && !d.shape_hidden(&d.loops[2]));
    assert!(d.shape_locked(&d.loops[2]) && !d.shape_locked(&d.loops[1]));
    let r = rows(&d);
    assert!(r[1].hidden && !r[1].locked && r[2].locked);
    // the flags are saved only when set, so old files are written as they were
    let json = serde_json::to_string(&d.loops[0]).unwrap();
    assert!(
        !json.contains("hide") && !json.contains("lock") && !json.contains("name"),
        "{json}"
    );
    let back: LoopData =
        serde_json::from_str(&serde_json::to_string(&d.loops[1]).unwrap()).unwrap();
    assert!(back.hide);
}

#[test]
fn a_drop_goes_into_the_group_under_it_or_out_of_its_own() {
    let mut d = project();
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let a = crate::parts::make_part(&mut d, &[ids[0], ids[1]].into(), "A").unwrap();
    let b = crate::parts::make_part(&mut d, &[ids[2]].into(), "B").unwrap();
    let index = ObjectIndex::new(&d);
    let keys: HashSet<u64> = [a, b]
        .iter()
        .flat_map(|i| index.path(*i).unwrap())
        .collect();
    let lines = index.tree("", &keys).lines;
    let names: Vec<&str> = (lines.iter())
        .map(|l| index.rows[l.row].label.as_str())
        .collect();
    assert_eq!(
        names,
        ["A", "Rectangle 1", "Circle 1", "B", "Circle 1", "Point 1"]
    );
    let in_a = Some(d.parts[0].id);
    let to = |from, at: usize| index.drop_on(from, lines.get(at));
    assert_eq!(to(None, 0), Some(Drop::Into(a)));
    assert_eq!(to(None, 1), Some(Drop::Into(a)), "between what is in it");
    assert_eq!(to(None, 5), None);
    assert_eq!(to(None, 9), None);
    assert_eq!(to(in_a, 0), None, "it is there");
    assert_eq!(to(in_a, 2), None);
    assert_eq!(to(in_a, 3), Some(Drop::Into(b)));
    assert_eq!(to(in_a, 5), Some(Drop::Out));
    assert_eq!(to(in_a, 9), Some(Drop::Out), "below the list");
}

#[test]
fn texts_on_two_layers_are_not_silently_assigned_and_move_whole_unit() {
    let mut d = project();
    let lay = d.add_layer("Two");
    make_text(&mut d, &[1, 2]);
    d.loops[2].lay = Some(lay);

    let r = rows(&d);
    assert_eq!(r[1].layer, LayerRef::Mixed(vec![LayerId::FIRST, lay]));
    assert!(
        row_matches(&d, &r[1], "Two"),
        "search finds every layer of the text"
    );
    assert!(row_matches(&d, &r[1], "Layer 1"));

    // Moving any member moves the whole text onto one layer
    let id1 = d.loops[1].id;
    assert!(move_to_layer(&mut d, &[id1], lay));
    assert_eq!(d.loops[1].lay, Some(lay));
    assert_eq!(d.loops[2].lay, Some(lay));
    let index = ObjectIndex::new(&d);
    assert_eq!(index.layers[1].count, 1);
}

#[test]
fn select_layer_and_delete_layer_preserve_units_and_skip_hidden() {
    let mut d = project();
    let lay = d.add_layer("Parts");
    let pair = vec![d.loops[1].id, d.loops[2].id];
    make_text(&mut d, &[1, 2]);
    let id1 = d.loops[1].id;
    assert!(move_to_layer(&mut d, &[id1], lay));
    d.loops[3].lay = Some(lay);
    d.loops[3].hide = true;

    let sel = select_layer(&d, lay);
    assert_eq!(
        sel,
        pair.into_iter().collect(),
        "selects the visible text and skips hidden shape"
    );

    assert!(
        !delete_layer(&mut d, LayerId::FIRST),
        "Layer 0 cannot be deleted"
    );
    d.active_layer = lay;
    assert!(delete_layer(&mut d, lay));
    assert_eq!(d.active_layer, LayerId::FIRST);
    assert!(d.loops.iter().all(|l| l.lay.is_none()));
}

/// A native curve is called a curve, with its makeup where its kind is shown; converted to a polyline it reads as one.
#[test]
fn a_curve_says_it_is_one_and_what_it_is_made_of() {
    let mut d = project();
    let slot = crate::curve::Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("closes");
    let open = crate::curve::Contour::new([0.0, 50.0])
        .line([10.0, 50.0])
        .cubic([15.0, 60.0], [25.0, 60.0], [30.0, 50.0])
        .cubic([35.0, 40.0], [45.0, 40.0], [50.0, 50.0])
        .arc([60.0, 50.0], 0.4);
    for c in [slot, open] {
        let mut l = LoopData::default();
        l.set_native(c, None).expect("native");
        d.loops.push(l);
    }
    crate::ids::normalize(&mut d);
    let r = rows(&d);
    assert_eq!(
        r[4..]
            .iter()
            .map(|r| (r.label.as_str(), r.kind.as_str(), r.row_kind))
            .collect::<Vec<_>>(),
        [
            ("Curve 1", "Curve (2 lines, 2 arcs)", RowKind::Curve),
            ("Curve 2", "Curve (1 line, 1 arc, 2 curves)", RowKind::Curve),
        ]
    );
    // the legacy shapes keep their names
    assert_eq!(r[0].kind, "Rectangle");
    // "To polyline": a shape again
    d.loops[4].drop_native();
    let r = rows(&d);
    assert_eq!(
        (r[4].label.as_str(), r[4].kind.as_str()),
        ("Shape 1", "Shape")
    );
    assert_eq!(r[4].row_kind, RowKind::Shape);
    assert_eq!(r[5].label, "Curve 1");
}

/// Three kinds in one makeup, plural and singular mixed, in the order lines, arcs, curves (review of #257).
#[test]
fn a_makeup_of_three_kinds_lists_each_with_its_count() {
    let c = crate::curve::Contour::new([0.0, 0.0])
        .cubic([5.0, 5.0], [10.0, 5.0], [15.0, 0.0])
        .line([15.0, -10.0])
        .arc([0.0, -10.0], -1.0)
        .line([0.0, 0.0]);
    assert_eq!(curve_makeup(&c), "2 lines, 1 arc, 1 curve");
}

/// An exact circle (CV2d increment 4) is a "Circle" with the circle's icon, and nothing about its segments.
#[test]
fn a_native_circle_is_a_circle() {
    let mut d = project();
    d.loops
        .push(crate::shapes::circle_shape([50.0, 50.0], 5.0).expect("a circle"));
    crate::ids::normalize(&mut d);
    let r = rows(&d);
    let last = r.last().expect("a row");
    assert_eq!(
        (last.label.as_str(), last.kind.as_str(), last.row_kind),
        ("Circle 3", "Circle", RowKind::Circle)
    );
}

/// What the Line tool draws is called as the polylines it drew before are, not "Curve (1 line)".
#[test]
fn drawn_lines_are_named_as_paths_of_straight_lines() {
    let named = |points: &[[f64; 2]], closed| {
        let points = points.to_vec();
        let l = shapes::Drawing::Line { points, closed }.shape().unwrap();
        assert!(l.is_native());
        (shape_kind_text(&l), shape_row_kind(&l))
    };
    let v = [[0.0, 0.0], [30.0, 0.0], [30.0, 20.0]];
    assert_eq!(named(&v[..2], false), ("Line".into(), RowKind::Line));
    assert_eq!(named(&v, false), ("Open path".into(), RowKind::OpenPath));
    assert_eq!(named(&v, true), ("Shape".into(), RowKind::Shape));
}

/// A locked text is unlocked by its row in the list, and one of its shapes alone leaves the others locked.
#[test]
fn the_lock_of_a_text_is_its_rows_own() {
    let mut d = project();
    make_text(&mut d, &[0, 1]);
    d.groups[0].locked = true;
    let ids: Vec<ObjectId> = d.loops[..2].iter().map(|l| l.id).collect();
    let row = |d: &ProjectData| {
        let all = rows(d);
        let row = all.into_iter().find(|r| r.shapes.contains(&ids[0]));
        row.map(|r| (r.locked, r.layer_locked))
    };
    assert_eq!(row(&d), Some((true, false)));
    let mut one = d.clone();
    assert!(set_locked(&mut one, &ids[..1], false));
    assert!(!crate::locks::shape(&one, &one.loops[0]) && crate::locks::shape(&one, &one.loops[1]));
    assert!(set_locked(&mut d, &ids, false));
    assert!(d.loops[..2].iter().all(|l| !crate::locks::shape(&d, l)));
    assert_eq!(row(&d), Some((false, false)));
}

#[test]
fn many_names_at_once_are_the_same_as_one_by_one() {
    let mut d = project();
    for k in 0..12 {
        let at = 10.0 * k as f64;
        d.loops
            .push(shapes::new_rect([at, 0.0], [at + 5.0, 5.0], 0.0, None));
    }
    crate::ids::normalize(&mut d);
    let labels = ShapeLabels::new(&d);
    for l in &d.loops {
        assert_eq!(labels.of(l.id), shape_label(&d, l.id));
    }
}

/// What does not show is not selected with everything else, and its row says so: it could be moved or deleted unseen.
#[test]
fn a_group_with_only_hidden_layers_is_hidden() {
    let mut d = project();
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    let other = d.add_layer("Marks");
    let one: Selection = all.iter().copied().take(2).collect();
    for l in d.loops.iter_mut().filter(|l| one.contains(&l.id)) {
        l.lay = Some(other);
    }
    let mut both = one.clone();
    let first = both.pop_first().unwrap();
    both.insert(crate::parts::make_part(&mut d, &Selection::from([first]), "Marks").unwrap());
    let mut file = shapes::blank_project();
    file.data = d;
    let mut doc = crate::document::Document::new(file, String::new());
    // a group in a group: what shows is asked at every level
    let _ = crate::commands::groups::group(&mut doc, &both).unwrap();
    let mut d = doc.data().clone();
    assert!(crate::nesting::is_nested(&d));
    let g = d.instances[0].id;
    assert!(crate::selection::all_shown(&d).contains(&g));
    d.layers.iter_mut().find(|l| l.id == other).unwrap().hidden = true;
    let shown = crate::selection::all_shown(&d);
    assert!(!shown.contains(&g) && shown.len() == d.loops.len());
    let row = rows(&d).into_iter().find(|r| r.shapes == [g]).unwrap();
    assert!(row.layer_hidden && !row.hidden);
}
