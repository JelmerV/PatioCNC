//! The reasons for many groups at once are those of the groups one by one, and are found in one pass over the project: the window asks
//! them on every frame.
use super::*;

/// `n` squares in a row, each a group of its own.
fn squares(n: usize) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    d.loops = (0..n)
        .map(|k| {
            let x = 10.0 + 12.0 * k as f64;
            crate::shapes::new_rect([x, 10.0], [x + 8.0, 18.0], 0.0, None)
        })
        .collect();
    crate::ids::normalize(&mut d);
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    for id in ids {
        parts::make_part(&mut d, &Selection::from([id]), "G").expect("a group");
    }
    d
}

fn all(d: &ProjectData) -> Selection {
    d.instances.iter().map(|i| i.id).collect()
}

/// Five groups on the drawing, changed as the bits of `how` say: linked copies, one group in another, locks and a live array.
fn variant(how: u32) -> ProjectData {
    let mut d = squares(5);
    let on = |bit: u32| how & (1 << bit) != 0;
    if on(0) {
        d.instances[1].part = d.instances[0].part;
    }
    if on(1) {
        // also where the drawing has it once more
        let mut inner = d.instances[3].clone();
        inner.id = crate::ids::fresh(&mut d);
        d.parts[2].children.push(inner);
    }
    if on(2) {
        let inner = d.instances.remove(4);
        d.parts[3].children.push(inner);
    }
    if on(3) {
        d.instances[2].lock = true;
    }
    if on(4) {
        d.parts[3].loops[0].lock = true;
    }
    if on(5) {
        if let Some(c) = d.parts[3].children.first_mut() {
            c.lock = true;
        }
    }
    if on(6) {
        d.arrays.push(crate::model::GridArray {
            id: 1,
            cols: 2,
            rows: 1,
            ..Default::default()
        });
        d.instances[0].arr = Some(1);
    }
    d
}

/// Why `i` is locked, looking at that group alone.
fn locked_alone(d: &ProjectData, i: &PartInstance) -> Reason {
    if i.lock {
        return Some(GROUP_LOCKED);
    }
    let held = nesting::reachable_from(d, [i.part]);
    let inside = d.parts.iter().filter(|p| held.contains(&p.id));
    let locked = |p: &PartDef| {
        let of_shapes = |l: &LoopData| shape_locked(d, Some(p.id), l);
        p.children.iter().any(|c| c.lock) || p.loops.iter().any(of_shapes)
    };
    inside.clone().any(locked).then_some(HOLDS_LOCKED)
}

#[test]
fn several_groups_get_the_answers_of_the_groups_one_by_one() {
    let mut seen = HashSet::new();
    for how in 0..128 {
        let d = variant(how);
        for mask in 1u32..1 << d.instances.len() {
            let tops: Vec<&PartInstance> = (d.instances.iter().enumerate())
                .filter(|(k, _)| mask & (1 << k) != 0)
                .map(|(_, i)| i)
                .collect();
            let sel: Selection = tops.iter().map(|i| i.id).collect();
            let locked = tops.iter().find_map(|i| locked_alone(&d, i));
            assert_eq!(locked_group(&d, None, &sel), locked, "{how} {mask}");
            assert_eq!(any_locked(&d, None, &sel), locked.is_some());
            let linked = tops.iter().any(|i| !shared(&d, i).is_empty());
            let why = unlink(&d, &sel);
            match (locked, linked) {
                (Some(_), _) => assert_eq!(why, locked, "{how} {mask}"),
                (None, true) => assert_eq!(why, None, "{how} {mask}"),
                (None, false) => assert!(why.is_some(), "{how} {mask}"),
            }
            let parts = inside(&d, &sel).into_iter();
            let mut parts = parts.filter_map(|id| Some(placed(&d, id)?.part));
            let keeps = locked.is_some() || parts.any(|p| path(&d, Some(p)).is_err());
            assert_eq!(resize(&d, &sel).is_some(), keeps, "{how} {mask}");
            seen.insert((locked, linked, keeps));
        }
    }
    assert!(seen.len() >= 6, "the projects are too much alike: {seen:?}");
}

#[test]
fn an_unlinked_inlay_is_still_refused_among_other_groups() {
    let mut d = squares(4);
    d.instances[1].part = d.instances[0].part;
    let sel = all(&d);
    assert_eq!(unlink(&d, &sel), None);
    let part = d.instances[0].part;
    let p = d.parts.iter_mut().find(|p| p.id == part).expect("a group");
    let source = p.loops[0].id;
    p.groups.push(crate::model::ShapeGroup {
        id: 1,
        linked: Some(linked::Feature::InlayPlug {
            pocket: crate::ids::OperationId::from_wire(1).expect("an id"),
            plug: crate::ids::OperationId::from_wire(1).expect("an id"),
            sources: vec![source],
            center_mm: [0.0; 2],
            turn_deg: None,
        }),
        name: String::new(),
        locked: false,
        text: None,
        generated: None,
    });
    assert!(unlink(&d, &sel).is_some_and(|why| why.contains("plug")));
}

#[test]
fn the_reasons_for_many_groups_take_one_pass() {
    let work = |n: usize, why: fn(&ProjectData, &Selection) -> Reason| {
        let d = squares(n);
        nesting::REACHED.set(0);
        why(&d, &all(&d));
        nesting::REACHED.get()
    };
    for (name, why) in [
        ("unlink", unlink as fn(&ProjectData, &Selection) -> Reason),
        ("resize", resize),
        ("ungroup", ungroup),
    ] {
        let (few, many) = (work(50, why), work(200, why));
        assert!(many <= 5 * few, "{name}: {few} for 50, {many} for 200");
    }
}
