//! The place of a plug that came out of a turned group (G15): it stays where it is, linked.
use super::super::group_order::Rng;
use super::*;
use patiocnc_core::commands::project::put_plug_on_piece;

/// Pockets of every kind of outline, one in the other, and their plug beside them or on a blank.
fn pockets(rng: &mut Rng, blank: bool) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    let at = |n: usize| 100.0 + n as f64 / 1000.0;
    let (x, y) = (at(rng.below(2000)), at(rng.below(2000)));
    let n = 3 + rng.below(40);
    let star = (0..n).map(|i| {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        let r = 10.0 + rng.below(9000) as f64 / 1000.0;
        [x + r * a.cos(), y + r * a.sin()]
    });
    let star: Vec<[f64; 2]> = star.collect();
    d.loops.push(shapes::new_poly(&star, true, None).unwrap());
    d.loops.push(shapes::new_circle(
        [x, y],
        4.0 + rng.below(3000) as f64 / 1000.0,
        None,
    ));
    if rng.below(2) == 0 {
        let r = [x + 30.0, y - 3.7, x + 41.3, y + 12.123];
        d.loops
            .push(shapes::new_rect([r[0], r[1]], [r[2], r[3]], 2.0, None));
    }
    patiocnc_core::ids::normalize(&mut d);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    linked::add_inlay(&mut d, &all, None).unwrap();
    if !blank {
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        shapes::put_plug_on_piece(&mut d, pocket, plug, None);
    }
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new()).data().clone()
}

fn plug(d: &ProjectData) -> &Feature {
    let mut all = d
        .groups
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.groups));
    all.find_map(|g| g.linked.as_ref()).unwrap()
}

/// What is cut, with the outlines in any order and from any point.
fn outlines(d: &ProjectData) -> Vec<Vec<[i64; 2]>> {
    let mut all: Vec<_> = sequence(d)
        .into_iter()
        .map(|l| {
            let mut p: Vec<[i64; 2]> = l.pts.chunks(2).map(|p| [p[0], p[1]]).collect();
            let first = (0..p.len()).min_by_key(|&k| p[k]).unwrap();
            p.rotate_left(first);
            p
        })
        .collect();
    all.sort();
    all
}

/// Whether the plug's outlines are, point for point, what its settings make now.
fn as_made(d: &ProjectData) -> bool {
    let own = d.loops.iter().filter(|l| l.grp.is_some());
    let made = plug(d).contours(d).unwrap();
    let made = made
        .iter()
        .map(|p| p.iter().flatten().copied().collect::<Vec<i64>>());
    own.map(|l| l.pts.clone()).eq(made)
}

/// `TURNED=20000` runs that many, `FROM=9000` starts there.
#[test]
fn a_group_with_an_inlay_is_broken_up_at_any_angle() {
    let n = std::env::var("TURNED").ok().and_then(|n| n.parse().ok());
    let mut placed = 0;
    let from = std::env::var("FROM").ok().and_then(|n| n.parse().ok());
    for seed in from.unwrap_or(0)..n.unwrap_or(150u64) {
        let mut rng = Rng(seed * 7919 + 5);
        let blank = rng.below(3) == 0;
        let d = pockets(&mut rng, blank);
        let mut held = doc(&d);
        let top = group(&mut held, &whole(&d));
        let turn = match rng.below(3) {
            0 => 90.0 * rng.below(4) as f64,
            1 => rng.below(360) as f64,
            _ => rng.below(360_000) as f64 / 1000.0,
        };
        let by = [rng.below(9999), rng.below(9999)].map(|n| n as f64 / 7919.0);
        edit(&mut held, |d| {
            let i = &mut d.instances[0];
            (i.x, i.y) = (i.x + 200.0 + by[0], i.y + 200.0 + by[1]);
            (i.rot_deg, i.mirror) = (turn, seed % 2 == 0);
        });
        assert_eq!(check_cutting(held.data()), Ok(()), "{seed}");
        let before = held.data().clone();
        let one: Selection = [top].into_iter().collect();
        assert_eq!(why::break_shapes(&before, &one), None, "{seed} {turn}");
        held.take_follow_note();
        commands::break_into_shapes(&mut held, &one).unwrap();
        assert_eq!(held.take_follow_note(), None, "{seed} {turn}");
        assert!(held.data().instances.is_empty(), "{seed} {turn}");
        assert!(outlines(held.data()) == outlines(&before), "{seed} {turn}");
        assert_eq!(check_cutting(held.data()), Ok(()), "{seed} {turn}");
        let broken = held.data().clone();
        assert!(broken.groups[0].linked.is_some(), "{seed} {turn}");
        placed += usize::from(matches!(
            plug(&broken),
            Feature::InlayPlug {
                turn_deg: Some(_),
                ..
            }
        ));
        // saved and opened, undone and done again
        let again = load_project_with_report(&save_project(held.file()).unwrap())
            .unwrap()
            .0;
        let again = Document::new(again, String::new());
        assert!(again.data().loops == broken.loops, "{seed} {turn}: opened");
        assert!(
            again.data().groups == broken.groups,
            "{seed} {turn}: opened"
        );
        there_and_back(&mut held, &before);
        // in a group again, and turned back there
        let g = group(&mut held, &whole(&broken));
        assert!(
            outlines(held.data()) == outlines(&broken),
            "{seed} {turn}: grouped"
        );
        assert_eq!(check_cutting(held.data()), Ok(()), "{seed} {turn}: grouped");
        commands::break_into_shapes(&mut held, &[g].into_iter().collect()).unwrap();
        assert!(held.data().instances.is_empty());
        assert!(
            outlines(held.data()) == outlines(&broken),
            "{seed} {turn}: out"
        );
        // moved together, it goes along
        let was = held.data().clone();
        edit(&mut held, |d| {
            for l in &mut d.loops {
                shapes::translate(l, 12.0, 7.0);
            }
        });
        assert_eq!(check_cutting(held.data()), Ok(()));
        if !blank {
            let boxes = |d: &ProjectData| -> Vec<[f64; 4]> {
                d.loops.iter().filter_map(shapes::bbox).collect()
            };
            let now = boxes(held.data());
            for a in boxes(&was) {
                let by = [12.0, 7.0, 12.0, 7.0];
                let near = |b: &[f64; 4]| (0..4).all(|k| (a[k] + by[k] - b[k]).abs() < 0.0205);
                assert!(now.iter().any(near), "{seed} {turn}: {a:?} {now:?}");
            }
        }
        assert!(as_made(held.data()), "{seed} {turn}");
        // to the other place and back: an ordinary plug
        let (pocket, op) = (d.ops[0].id, d.ops[1].id);
        let piece = patiocnc_core::pieces::default_piece(&d.stock);
        for to in [Some(piece.clone()), None, Some(piece), None] {
            put_plug_on_piece(&mut held, pocket, op, to).unwrap();
            assert_eq!(check_cutting(held.data()), Ok(()), "{seed} {turn}");
        }
        let plain = matches!(plug(held.data()), Feature::InlayPlug { turn_deg: None, .. });
        assert!(plain, "{seed} {turn}");
    }
    assert!(placed > 50);
}
