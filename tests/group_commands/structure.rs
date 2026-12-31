//! Group, ungroup, put into and take out of a group: the program stays the same to the last byte.
use super::*;

/// Every way a drawing is grouped, nested, regrouped and ungrouped, one step at a time, with the program after each.
fn walk(mut d: ProjectData, what: &str) {
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    let mut doc = document(d);
    let start = doc.data().clone();
    let shapes = shapes_cut(&start);
    let check = |doc: &Document, step: &str| {
        let d = doc.data();
        assert!(shapes_cut(d) == shapes, "{what} {step}: other shapes");
        assert!(keeps_program(&start, d), "{what} {step}: other program");
    };
    let a = one(&done(groups::group(&mut doc, &ids(&[2, 6]))));
    check(&doc, "group");
    let b = one(&done(groups::group(&mut doc, &ids(&[1, 4, 9]))));
    check(&doc, "second group");
    let outer = one(&done(groups::group(
        &mut doc,
        &[a, ObjectId::from_wire(7)].into(),
    )));
    check(&doc, "nest");
    done(groups::add_to_group(&mut doc, &ids(&[5]), a));
    check(&doc, "add deep");
    done(groups::add_to_group(&mut doc, &[b].into(), outer));
    check(&doc, "add group");
    let text = save_project(&project_for_save(doc.file(), "x")).unwrap();
    let back = load_project(&text).unwrap();
    assert_eq!(back.v, patiocnc_core::persistence::CURRENT_VERSION);
    assert!(
        keeps_program(&start, &back.data),
        "{what}: other program when opened"
    );
    let inner = one(&done(groups::group(&mut doc, &ids(&[1, 9]))));
    check(&doc, "group in a group");
    done(groups::add_to_group(&mut doc, &[inner].into(), a));
    check(&doc, "to a sister");
    done(groups::remove_from_group(&mut doc, &ids(&[6])));
    check(&doc, "out one level");
    done(groups::remove_from_group(&mut doc, &[inner].into()));
    done(groups::remove_from_group(&mut doc, &[inner].into()));
    check(&doc, "out on the drawing");
    done(groups::ungroup(&mut doc, &[inner].into()));
    let out = done(groups::ungroup(&mut doc, &[outer].into()));
    assert!(out.selection.contains(&a) && out.selection.contains(&b));
    check(&doc, "ungroup");
    done(groups::ungroup(&mut doc, &[a, b].into()));
    check(&doc, "ungroup all");
    assert!(
        same(&start, doc.data()),
        "{what}: the project is not given back"
    );
    let mut steps = 0;
    while doc.undo(Scope::All).is_some() {
        check(&doc, "undo");
        steps += 1;
    }
    assert_eq!(steps, 13);
    assert!(same(&start, doc.data()));
}

#[test]
fn the_program_of_every_kind_stays_through_every_step() {
    for kind in shape_kinds() {
        walk(grid(kind), &format!("{kind:?}"));
    }
}

/// Start points in the middle of edges and tabs, at odd sizes: halfway between two of the program's digits.
pub(crate) fn with_points(kind: OpKind, seed: u64) -> ProjectData {
    let mut d = grid(kind);
    let mut rng = Rng(seed);
    let op = d.ops[0].id;
    d.ops[0].p.tabs = true;
    d.ops[0].p.depth = d.stock.t;
    for (i, l) in d.loops.iter_mut().enumerate() {
        let (x, y) = (30.0 + (i % 3) as f64 * 50.0, 30.0 + (i / 3) as f64 * 50.0);
        let mut size = || 20.0 + rng.below(9000) as f64 / 1000.0;
        let (w, h) = (size(), size());
        let id = l.id;
        *l = match i % 3 {
            0 => shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op)),
            1 => shapes::new_circle([x + 12.0, y + 12.0], w / 2.0, Some(op)),
            _ => shapes::new_poly(
                &[[x, y], [x + w, y + 3.3], [x + 7.7, y + h]],
                true,
                Some(op),
            )
            .unwrap(),
        };
        l.id = id;
        l.start = shapes::places::round(l, rng.below(1000) as f64 / 1000.0);
        if i % 2 == 0 {
            l.start = shapes::places::nearest(l, [x + w / 2.0, y]);
        }
    }
    let mut tabs = vec![];
    for l in &d.loops {
        let b = shapes::bbox(l).unwrap();
        for at in [[b[2], (b[1] + b[3]) / 2.0], [(b[0] + b[2]) / 2.0, b[3]]] {
            tabs.extend(shapes::tab_anchor(&d.loops, l.id, at));
        }
    }
    d.ops[0].p.tab_pts = Some(tabs);
    d
}

#[test]
fn start_points_and_tabs_do_not_move() {
    let mut refused = 0;
    let n = 60;
    for seed in 0..n {
        let kind = [OpKind::Outside, OpKind::Online, OpKind::Inside][seed as usize % 3];
        let mut doc = document(with_points(kind, seed));
        let before = programs(doc.data());
        let mut rng = Rng(seed + 77);
        let sel: Selection = doc
            .data()
            .loops
            .iter()
            .map(|l| l.id)
            .filter(|_| rng.below(2) == 0)
            .collect();
        if sel.len() < 2 {
            continue;
        }
        match groups::group(&mut doc, &sel) {
            Ok(g) => {
                assert!(programs(doc.data()) == before, "{seed}: other program");
                done(groups::ungroup(&mut doc, &g.value.selection));
                assert!(programs(doc.data()) == before, "{seed}: other program");
            }
            Err(e) => {
                println!("{seed}: {e}");
                refused += 1
            }
        }
    }
    println!("{refused} of {n} refused");
    assert_eq!(refused, 0);
}
