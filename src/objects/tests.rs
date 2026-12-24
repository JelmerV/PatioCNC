use super::*;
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
fn instance_search_keeps_the_parent_without_matching_sibling_instances() {
    let mut d = project();
    let selected = [d.loops[0].id].into_iter().collect();
    let a = crate::parts::make_part(&mut d, &selected, "Bracket").unwrap();
    let b = crate::parts::duplicate_instance(&mut d, a, 120.0, 0.0).unwrap();
    set_name(&mut d, &[b], "Spare");
    let t = tree(&d, "spare", &HashSet::new());
    assert_eq!(t.items.len(), 3);
    assert!(matches!(
        t.items[0],
        TreeItem::PartsHeader {
            count: 1,
            expanded: true
        }
    ));
    assert!(
        matches!(t.items[1], TreeItem::Object { row_index } if t.rows[row_index].label == "Bracket")
    );
    assert_eq!(t.matched_rows.len(), 1);
}

#[test]
fn parts_are_listed_with_their_instances_under_them() {
    let mut d = project();
    let sel = [d.loops[1].id, d.loops[2].id].into_iter().collect();
    let a = crate::parts::make_part(&mut d, &sel, "Holes").unwrap();
    let b = crate::parts::duplicate_instance(&mut d, a, 0.0, 30.0).unwrap();
    let r = rows(&d);
    let labels: Vec<&str> = r.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Rectangle 1", "Point 1", "Holes", "Holes #1", "Holes #2"]
    );
    assert_eq!(
        (r[2].part, r[2].kind.as_str(), r[2].shapes.clone()),
        (
            d.parts.first().map(|p| p.id),
            "Part · 2 instances",
            vec![a, b]
        )
    );
    assert!(r[3].instance && r[3].depth == 1 && !r[3].skipped);
    assert!(set_hidden(&mut d, &[b], true) && set_locked(&mut d, &[b], true));
    assert!(crate::parts::set_skip(
        &mut d,
        &[b].into_iter().collect(),
        true
    ));
    let r = rows(&d);
    assert!(
        r[4].hidden && r[4].locked && r[4].skipped && !r[2].skipped,
        "the Part row is skipped only when all are"
    );
    assert!(set_name(&mut d, &[b], "Spare"));
    assert_eq!(rows(&d)[4].label, "Spare");
    let part = d.parts[0].id;
    assert!(rename_part(&mut d, part, "Bracket") && !rename_part(&mut d, part, " "));
    assert_eq!(rows(&d)[3].label, "Bracket #1");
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
fn tree_groups_objects_by_layer_respects_collapse_and_auto_expands_on_search() {
    let mut d = project();
    let cut = d.add_layer("Cut");
    d.active_layer = cut;
    d.loops[1].lay = Some(cut);
    d.loops[2].lay = Some(cut);

    let collapsed: HashSet<LayerId> = [LayerId::FIRST].into_iter().collect();
    let t = tree(&d, "", &collapsed);
    // Layer 1 (collapsed, 2 shapes), Cut (expanded, active, 2 shapes + 2 object items)
    assert_eq!(t.items.len(), 4);
    assert!(
        matches!(&t.items[0], TreeItem::Layer { layer, total_count: 2, shown_count: 2, expanded: false, active: false, .. } if layer.id == LayerId::FIRST)
    );
    assert!(
        matches!(&t.items[1], TreeItem::Layer { layer, total_count: 2, shown_count: 2, expanded: true, active: true, .. } if layer.id == cut)
    );
    assert!(matches!(t.items[2], TreeItem::Object { row_index: 1 }));
    assert!(matches!(t.items[3], TreeItem::Object { row_index: 2 }));

    // Searching "rect" hides Cut (0 matches) and auto-expands collapsed Layer 1
    let s = tree(&d, "rect", &collapsed);
    assert_eq!(s.items.len(), 2);
    assert!(
        matches!(&s.items[0], TreeItem::Layer { layer, total_count: 2, shown_count: 1, expanded: true, .. } if layer.id == LayerId::FIRST)
    );
    assert!(matches!(s.items[1], TreeItem::Object { row_index: 0 }));
    assert_eq!(s.matched_rows, vec![0]);

    // Searching an empty layer by its own name still shows its header
    let empty = d.add_layer("Guides");
    let g = tree(&d, "guides", &collapsed);
    assert_eq!(g.items.len(), 1);
    assert!(
        matches!(&g.items[0], TreeItem::Layer { layer, total_count: 0, shown_count: 0, .. } if layer.id == empty)
    );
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

    let t = tree(&d, "", &HashSet::new());
    assert!(t.items.iter().any(|i| matches!(
        i,
        TreeItem::MixedHeader {
            count: 1,
            expanded: true
        }
    )));

    // Moving any member moves the whole text onto one layer, removing the mixed bucket
    let id1 = d.loops[1].id;
    assert!(move_to_layer(&mut d, &[id1], lay));
    assert_eq!(d.loops[1].lay, Some(lay));
    assert_eq!(d.loops[2].lay, Some(lay));
    let t2 = tree(&d, "", &HashSet::new());
    assert!(!t2
        .items
        .iter()
        .any(|i| matches!(i, TreeItem::MixedHeader { .. })));
    assert_eq!(layer_object_count(&d, lay), 1);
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

/// The Circle tool's exact circle (CV2d increment 4) is a "Circle" with the circle's icon, its makeup said as a curve's is.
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
        ("Circle 3", "Circle (2 arcs)", RowKind::Circle)
    );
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
