use super::*;
use crate::shapes;

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

/// A definition of one square, holding `children` (instance id, definition id).
fn def(n: u64, children: &[(u64, u64)]) -> PartDef {
    let mut l = shapes::new_rect([0.0, 0.0], [10.0, 5.0], 0.0, None);
    l.id = id(n + 1);
    PartDef {
        id: id(n),
        name: format!("G{n}"),
        loops: vec![l],
        children: children.iter().map(|&(i, p)| inst(i, p)).collect(),
        ..PartDef::default()
    }
}

fn inst(i: u64, part: u64) -> PartInstance {
    PartInstance {
        id: id(i),
        part: id(part),
        ..PartInstance::default()
    }
}

fn project(parts: Vec<PartDef>, instances: Vec<PartInstance>) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.parts = parts;
    d.instances = instances;
    d.sid = 100_000;
    d
}

/// `n` definitions, each holding the next one `times` times.
fn chain(n: u64, times: u64) -> ProjectData {
    let parts = (0..n)
        .map(|k| {
            let held: Vec<(u64, u64)> = (0..if k + 1 < n { times } else { 0 })
                .map(|t| (10_000 + 100 * k + t, 10 * (k + 2)))
                .collect();
            def(10 * (k + 1), &held)
        })
        .collect();
    project(parts, vec![inst(1, 10)])
}

#[test]
fn depth_and_size_are_bounded_before_anything_is_expanded() {
    assert_eq!(check(&chain(64, 1)), Ok(()));
    assert_eq!(Defs::new(&chain(64, 1)).levels(&inst(1, 10)).len(), 64);
    assert_eq!(check(&chain(65, 1)), Err(NestError::TooDeep));
    // 2^64 shapes from 64 small definitions
    let bomb = chain(64, 2);
    assert_eq!(check(&bomb), Err(NestError::TooMany));
    assert_eq!(Defs::new(&bomb).levels(&bomb.instances[0]).len(), 1);
    // 2^17 places are within the limit, 2^18 are not
    assert_eq!(check(&chain(17, 2)), Ok(()));
    assert_eq!(check(&chain(18, 2)), Err(NestError::TooMany));
}

#[test]
fn array_copies_count() {
    let mut d = chain(12, 2);
    assert_eq!(check(&d), Ok(()));
    d.arrays.push(GridArray {
        id: 1,
        cols: 10,
        rows: 10,
        ..GridArray::default()
    });
    d.instances[0].arr = Some(1);
    assert_eq!(check(&d), Err(NestError::TooMany));
    // the same array of a project without nested groups has no new limit
    d.parts.iter_mut().for_each(|p| p.children.clear());
    assert_eq!(check(&d), Ok(()));
}

#[test]
fn tabs_count() {
    // 2^11 places of the innermost group
    let mut d = chain(12, 2);
    let tab = crate::model::PartTabPt {
        op: crate::ids::OperationId::from_wire(1).unwrap(),
        s: d.parts[11].loops[0].id,
        place: crate::model::Place::new(1, 0.0),
    };
    d.parts[11].tabs = vec![tab; 200];
    assert_eq!(check(&d), Ok(()));
    d.parts[11].tabs = vec![tab; 300];
    assert_eq!(check(&d), Err(NestError::TooMany));
}

#[test]
fn placements_out_of_range_are_refused() {
    for bad in [f64::NAN, f64::INFINITY, 1e300, -2e9] {
        let mut d = chain(2, 1);
        d.parts[0].children[0].x = bad;
        assert_eq!(check(&d), Err(NestError::OutOfRange), "{bad}");
        assert_eq!(Defs::new(&d).levels(&d.instances[0]).len(), 1);
    }
    let mut d = chain(2, 1);
    d.parts[0].children[0].rot_deg = f64::NAN;
    assert_eq!(check(&d), Err(NestError::OutOfRange));
}

#[test]
fn repair_cuts_only_what_cannot_be_followed() {
    // 10 -> 20 -> 30 -> 10 and itself, and 20 -> nothing
    let mut d = project(
        vec![
            def(10, &[(1010, 20)]),
            def(20, &[(1020, 30), (1021, 999)]),
            def(30, &[(1030, 10), (1031, 30)]),
        ],
        vec![inst(1, 10)],
    );
    assert_eq!(check(&d), Err(NestError::Missing));
    assert_eq!(repair(&mut d), 3);
    assert_eq!(check(&d), Ok(()));
    let ids: Vec<u64> = Defs::new(&d)
        .levels(&d.instances[0])
        .iter()
        .map(|l| l.part.id.get())
        .collect();
    assert_eq!(ids, [10, 20, 30]);
    let once = d.clone();
    assert_eq!(repair(&mut d), 0);
    assert_eq!(d, once);
}

#[test]
fn a_group_only_a_broken_reference_reached_is_put_on_the_drawing_uncut() {
    // 20 and 30 hold each other, and nothing on the drawing reaches them
    let mut d = project(
        vec![def(10, &[]), def(20, &[(1020, 30)]), def(30, &[(1030, 20)])],
        vec![inst(1, 10)],
    );
    assert_eq!(repair(&mut d), 1);
    assert_eq!(place_lost(&mut d), ["G20"]);
    crate::ids::normalize(&mut d);
    let new = d.instances.last().unwrap();
    assert!(new.skip && new.id.is_real() && new.part == id(20));
    assert_eq!(new.x, d.stock.w / 2.0);
    assert_eq!(used(&d).len(), 3);
}

#[test]
fn counting_follows_every_place() {
    // 10 holds 20 twice, 20 holds 30 twice; 10 is placed twice and 30 once more
    let mut d = chain(3, 2);
    d.instances.push(inst(2, 10));
    d.instances.push(inst(3, 30));
    let all = placed_counts(&d, |_| true);
    assert_eq!((all[&id(10)], all[&id(20)], all[&id(30)]), (2, 4, 9));
    d.instances[0].skip = true;
    let cut = placed_counts(&d, |i| !i.skip);
    assert_eq!((cut[&id(10)], cut[&id(20)], cut[&id(30)]), (1, 2, 5));
    assert!(holds(&d, id(10), id(30)) && holds(&d, id(10), id(10)));
    assert!(!holds(&d, id(30), id(10)));
}

/// Each instance once read every definition of the project: 8000 groups took over half a minute.
#[test]
fn many_nested_groups_in_a_live_array_are_measured_in_one_pass() {
    let n = 4000;
    let mut parts = Vec::new();
    let mut instances = Vec::new();
    for k in 0..n {
        let base = 10 * (k + 1);
        parts.push(def(base, &[(base + 2, base + 5)]));
        parts.push(def(base + 5, &[]));
        let mut i = inst(base + 3, base);
        (i.x, i.arr) = (k as f64, Some(1));
        instances.push(i);
    }
    let mut d = project(parts, instances);
    d.arrays.push(GridArray {
        id: 1,
        cols: 2,
        rows: 1,
        ..GridArray::default()
    });
    let start = std::time::Instant::now();
    let b = crate::expand::originals_bbox(&d, &d.arrays[0]).unwrap();
    assert_eq!(b, [0.0, 0.0, (n - 1) as f64 + 10.0, 5.0]);
    assert_eq!(crate::expand::cutting(&d).loops.len(), 4 * n as usize);
    let rows = crate::objects::rows(&d);
    assert_eq!(rows.len(), n as usize);
    let took = start.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
}

#[test]
fn removing_a_definition_takes_its_places_and_what_that_empties() {
    // 10 (no shapes of its own) holds only 20
    let mut d = project(
        vec![def(10, &[(1010, 20)]), def(20, &[]), def(30, &[])],
        vec![inst(1, 10), inst(2, 30)],
    );
    d.parts[0].loops.clear();
    remove_definition(&mut d, id(20));
    assert_eq!(d.parts.len(), 1);
    assert_eq!(d.instances, [inst(2, 30)]);
}

#[test]
fn composing_places_points_as_placing_twice_does() {
    let place = |x, y, rot_deg, mirror| PartInstance {
        x,
        y,
        rot_deg,
        mirror,
        ..PartInstance::default()
    };
    let all = [
        place(3.0, -4.0, 0.0, false),
        place(-7.5, 2.0, 33.0, true),
        place(1.0, 9.0, 210.0, false),
        place(0.25, 0.5, 359.0, true),
    ];
    for a in &all {
        for b in &all {
            for c in &all {
                let abc = compose(&compose(a, b), c);
                assert!((0.0..360.0).contains(&abc.rot_deg));
                assert_eq!(abc.mirror, a.mirror ^ b.mirror ^ c.mirror);
                for p in [[0.0, 0.0], [10.0, 0.0], [-3.0, 8.0]] {
                    let w = to_world(a, to_world(b, to_world(c, p)));
                    let v = to_world(&abc, p);
                    assert!((w[0] - v[0]).hypot(w[1] - v[1]) < 1e-9);
                }
            }
        }
    }
}
