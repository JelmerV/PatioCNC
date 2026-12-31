//! compat(L-PROJ-06): the manual tabs and chosen starts of PutiaCNC are put on the edges of their outlines when the project opens, where
//! they were.
use super::*;
use crate::common::putia;
use patiocnc_core::model::{LoopData, PartDef, PartInstance, PartTabPt, Place, ProjectData};
use patiocnc_core::shapes::places::{point_at, round, start_point};

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn outline(r: &mut Rng, k: usize, op: OperationId) -> LoopData {
    let (x, y) = (300.0 * r.unit(), 300.0 * r.unit());
    let (w, h) = (20.0 + 90.0 * r.unit(), 20.0 + 90.0 * r.unit());
    let mut l = match k % 4 {
        0 => shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op)),
        1 => shapes::new_rect([x, y], [x + w, y + h], 6.0, Some(op)),
        2 => shapes::new_circle([x, y], w, Some(op)),
        _ => {
            let pts: Vec<[f64; 2]> = (0..9)
                .map(|_| [x + w * r.unit(), y + h * r.unit()])
                .collect();
            shapes::new_poly(&pts, k % 8 == 3, Some(op)).unwrap()
        }
    };
    l.id = ObjectId::from_wire(k as u64 + 1);
    l.start = l.closed().then(|| round(&l, r.unit()).unwrap());
    l
}

/// Every tab and start of `d` in space: by shape.
fn all(loops: &[LoopData], tabs: &[(ObjectId, Place)]) -> Vec<[f64; 2]> {
    let on = |id: ObjectId| loops.iter().find(|l| l.id == id).unwrap();
    (tabs.iter())
        .map(|(s, t)| point_at(on(*s), t).unwrap().0)
        .chain(loops.iter().filter_map(start_point))
        .collect()
}

fn places(d: &ProjectData) -> Vec<Vec<[f64; 2]>> {
    let loose: Vec<_> = (d.ops[0].p.tab_pts.iter().flatten())
        .map(|t| (t.s, t.place))
        .collect();
    let parts = d.parts.iter().map(|p| {
        let tabs: Vec<_> = p.tabs.iter().map(|t| (t.s, t.place)).collect();
        all(&p.loops, &tabs)
    });
    [all(&d.loops, &loose)].into_iter().chain(parts).collect()
}

#[test]
fn tabs_and_starts_of_putiacnc_open_where_they_were() {
    let mut r = Rng(0x5eed);
    let mut seen = 0;
    for _ in 0..40 {
        let mut d = shapes::blank_project().data;
        let one = OperationId::from_wire(1).unwrap();
        d.loops
            .push(shapes::new_rect([0.0, 0.0], [9.0, 9.0], 0.0, None));
        patiocnc_core::ids::normalize(&mut d);
        let first = [d.loops[0].id].into();
        shapes::add_operation(&mut d, &first, patiocnc_core::opkind::OpKind::Outside);
        d.loops = (0..8).map(|k| outline(&mut r, k, one)).collect();
        d.sid = 30;
        let tab = |r: &mut Rng, l: &LoopData| (l.id, round(l, r.unit()).unwrap());
        let tabs: Vec<_> = (d.loops.iter())
            .flat_map(|l| [tab(&mut r, l), tab(&mut r, l)])
            .collect();
        let tabs = tabs.into_iter().map(|(s, place)| TabPt { s, place });
        (d.ops[0].p.tabs, d.ops[0].p.tab_pts) = (true, Some(tabs.collect()));
        // a Part with outlines of its own
        let mut loops: Vec<LoopData> = (0..8).map(|k| outline(&mut r, k, one)).collect();
        loops
            .iter_mut()
            .for_each(|l| l.id = ObjectId::from_wire(l.id.get() + 10));
        let tabs = loops.iter().map(|l| {
            let (s, place) = tab(&mut r, l);
            PartTabPt { op: one, s, place }
        });
        d.parts.push(PartDef {
            id: ObjectId::from_wire(20),
            name: "Part 1".into(),
            tabs: tabs.collect(),
            loops,
            ..Default::default()
        });
        d.instances.push(PartInstance {
            id: ObjectId::from_wire(21),
            part: ObjectId::from_wire(20),
            ..Default::default()
        });
        let was = places(&d);
        let now = load_project(&putia::written(&d).to_string()).unwrap().data;
        for (was, now) in was.iter().zip(places(&now)) {
            assert_eq!(was.len(), now.len());
            for (p, q) in was.iter().zip(now) {
                assert!(
                    (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-3,
                    "{p:?} opens at {q:?}"
                );
                seen += 1;
            }
        }
    }
    assert!(seen > 1000);
}

/// PutiaCNC put a tab on the place of the outline nearest to the point it had stored, also when a resize had left that beside it.
#[test]
fn a_tab_beside_its_outline_goes_to_the_place_nearest_to_it() {
    let mut d = shapes::blank_project().data;
    d.loops = vec![shapes::new_circle([50.0, 50.0], 20.0, None)];
    patiocnc_core::ids::normalize(&mut d);
    let all = [d.loops[0].id].into();
    shapes::add_operation(&mut d, &all, patiocnc_core::opkind::OpKind::Outside);
    let mut v = putia::written(&d);
    v["data"]["ops"][0]["p"]["tabPts"] = json!([{"s": d.loops[0].id, "u": 0.9, "v": 0.9}]);
    v["data"]["loops"][0]["start"] = json!(f64::MAX);
    let q = load_project(&v.to_string()).unwrap().data;
    let tabs = q.ops[0].p.tab_pts.as_ref().unwrap();
    let (p, _) = point_at(&q.loops[0], &tabs[0].place).unwrap();
    let (want, _, _) = shapes::nearest_on_loop(&q.loops[0], [66.0, 66.0]).unwrap();
    assert!((p[0] - want[0]).hypot(p[1] - want[1]) < 1e-6);
}
