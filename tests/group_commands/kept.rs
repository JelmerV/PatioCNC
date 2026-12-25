//! What the group commands hold themselves to: tabs that are switched off, rounding that reaches the program, and many groups at once.
use super::structure::with_points;
use super::*;
use patiocnc_core::parts;

/// The program with every operation's tabs switched on or off.
fn with_tabs(d: &ProjectData, on: bool) -> Vec<Result<String, String>> {
    let mut d = d.clone();
    d.ops.iter_mut().for_each(|o| o.p.tabs = on);
    let text = programs(&d).into_iter();
    text.map(|p| p.map(|(text, _)| text)).collect()
}

/// Tabs an operation keeps while "Holding tabs" is off are cut nowhere, but come back with it: they stay where they are.
#[test]
fn tabs_that_are_off_stay() {
    for seed in [3, 4] {
        let mut d = with_points(OpKind::Outside, seed);
        d.ops[0].p.tabs = false;
        let mut doc = document(d);
        let (off, on) = (with_tabs(doc.data(), false), with_tabs(doc.data(), true));
        assert!(off != on && on.iter().all(Result::is_ok));
        let check = |doc: &Document, step: &str| {
            assert!(!doc.data().ops[0].p.tabs);
            assert!(with_tabs(doc.data(), false) == off, "{step}");
            assert!(with_tabs(doc.data(), true) == on, "{step}: other tabs");
        };
        let g = one(&done(groups::group(&mut doc, &ids(&[2, 3]))));
        check(&doc, "group");
        done(groups::add_to_group(&mut doc, &ids(&[5]), g));
        check(&doc, "put into");
        done(groups::remove_from_group(&mut doc, &ids(&[2])));
        check(&doc, "take out of");
        done(groups::ungroup(&mut doc, &[g].into()));
        check(&doc, "ungroup");
        // grouped with tabs on and ungrouped with them off
        scripted::run(&mut doc, None, |d| d.ops[0].p.tabs = true).unwrap();
        let g = one(&done(groups::group(&mut doc, &ids(&[2, 3]))));
        scripted::run(&mut doc, None, |d| d.ops[0].p.tabs = false).unwrap();
        check(&doc, "group with tabs on");
        done(groups::ungroup(&mut doc, &[g].into()));
        check(&doc, "ungroup with tabs off");
    }
}

/// Several groups ungrouped at once are what they are one after another: linked copies of one another, turned ones and nested ones.
#[test]
fn many_at_once_are_ungrouped_as_one_by_one() {
    for (seed, kind) in [
        OpKind::Outside,
        OpKind::Online,
        OpKind::Draw,
        OpKind::Pocket,
    ]
    .into_iter()
    .enumerate()
    {
        let mut doc = document(with_points(kind, seed as u64));
        let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
        let b = one(&done(groups::group(&mut doc, &ids(&[3, 6]))));
        let far = [0.0, 400.0];
        let turned = one(&done(groups::duplicate_linked(&mut doc, &[a].into(), far)));
        let deg = [90.0, 37.0][seed % 2];
        let c = [81.125, 433.017];
        let turn = |d: &mut ProjectData| parts::rotate_instances(d, &[turned].into(), c, deg);
        scripted::run(&mut doc, None, turn).unwrap();
        let more = [200.0, 400.0];
        let linked = one(&done(groups::duplicate_linked(&mut doc, &[a].into(), more)));
        let mut inner: Selection = [b].into();
        inner.extend(ids(&[9]));
        let nested = one(&done(groups::group(&mut doc, &inner)));
        for sel in [vec![a, linked, nested], vec![a, turned, linked, nested]] {
            let sel: Selection = sel.into_iter().collect();
            let mut all = document(doc.data().clone());
            let mut each = document(doc.data().clone());
            let before = programs(doc.data());
            let one = done(groups::ungroup(&mut all, &sel));
            let mut several = Done::default();
            for id in &sel {
                let next = done(groups::ungroup(&mut each, &[*id].into()));
                several.selection.extend(next.selection);
                several.notices.extend(next.notices);
            }
            assert_eq!(one, several, "{kind:?}");
            assert!(programs(all.data()) == before, "{kind:?}: other program");
            assert!(same(all.data(), each.data()), "{kind:?}: not one by one");
        }
    }
}

/// One of the groups that cannot come apart stops the whole command, with its own reason.
#[test]
fn one_that_stays_keeps_the_others() {
    let (_, d) = super::super::features_in_groups::features()
        .into_iter()
        .find(|(n, _)| n.contains("inlay"))
        .unwrap();
    let all = super::super::features_in_groups::whole(&d);
    let mut doc = document(d);
    let inlay = one(&done(groups::group(&mut doc, &all)));
    let free: Selection = (doc.data().loops.iter().map(|l| l.id)).take(2).collect();
    let other = one(&done(groups::group(&mut doc, &free)));
    let skip = |d: &mut ProjectData| parts::set_skip(d, &[inlay].into(), true);
    scripted::run(&mut doc, None, skip).unwrap();
    let alone = refused(&mut doc, |d| groups::ungroup(d, &[inlay].into()));
    let both = refused(&mut doc, |d| groups::ungroup(d, &[other, inlay].into()));
    assert_eq!(alone, both);
}

/// The curves of an SVG file lie on no grid: in a group or a Part they are the same curves to the last bit, and so is the program.
#[test]
fn curves_of_a_drawing_are_not_rounded() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 170.079 113.386">
        <rect x="10.1" y="12.3" width="40.7" height="30.9"/><rect x="70.3" y="12.3" width="40.7" height="30.9"/>
        <path d="M20.3 60.1C40.7 50.3 60.9 100.7 90.1 70.3S130 60 140.7 100.1L30.3 99.9Z"/><circle cx="140.1" cy="30.7" r="11.3"/></svg>"#;
    for kind in [OpKind::Online, OpKind::Pocket] {
        let mut d = grid(kind);
        let op = d.ops[0].id;
        d.loops = patiocnc_core::svg::import_with(svg.as_bytes(), true)
            .unwrap()
            .loops;
        for (l, k) in d.loops.iter_mut().zip(20..) {
            l.id = ObjectId::from_wire(k);
            l.set_operation(Some(op));
        }
        d.sid = 900;
        let mut doc = document(d);
        let before = doc.data().clone();
        let native = before.loops.iter().filter(|l| l.is_native()).count();
        assert!(native > 1, "{native} curves");
        let all: Selection = before.loops.iter().map(|l| l.id).collect();
        let mut part = before.clone();
        parts::make_part(&mut part, &all, "P").unwrap();
        done(groups::group(&mut doc, &all));
        for d in [&part, doc.data()] {
            assert!(d.loops.is_empty());
            assert!(
                shapes_cut(d) == shapes_cut(&before),
                "{kind:?}: other curves"
            );
            assert!(programs(d) == programs(&before), "{kind:?}: other program");
        }
    }
}

/// A linked feature that would be drawn again otherwise becomes plain shapes, in no group.
#[test]
fn a_feature_that_is_unlinked_leaves_no_group_behind() {
    let mut unlinked = 0;
    for (name, d) in super::super::features_in_groups::features() {
        let all = super::super::features_in_groups::whole(&d);
        for deg in [37.0, 90.0] {
            let mut doc = document(d.clone());
            let g = one(&done(groups::group(&mut doc, &all)));
            let turn = |d: &mut ProjectData| {
                parts::rotate_instances(d, &[g].into(), [50.017, 50.0], deg);
                parts::mirror_instances(d, &[g].into(), true);
            };
            scripted::run(&mut doc, None, turn).unwrap();
            let Ok(out) = groups::ungroup(&mut doc, &[g].into()) else {
                continue;
            };
            let d = doc.data();
            let linked = d.groups.iter().filter(|g| g.linked.is_some()).count();
            assert_eq!(d.groups.len(), linked, "{name} {deg}: a bare group");
            let known = |l: &LoopData| l.grp.is_none_or(|k| d.groups.iter().any(|g| g.id == k));
            assert!(d.loops.iter().all(known), "{name} {deg}");
            unlinked += out.value.notices.len();
        }
    }
    assert!(unlinked > 0);
}
