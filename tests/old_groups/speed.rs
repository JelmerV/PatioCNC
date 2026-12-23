//! Opening files with many old groups, Parts, texts or tabs takes seconds at most, not minutes with the window frozen.
use super::*;

/// Many groups are converted in one pass, not one by one.
#[test]
fn thousands_of_groups_open_quickly() {
    let mut d = shapes::blank_project().data;
    d.loops = (0..12_000u32)
        .map(|k| {
            let x = f64::from(k % 100) * 3.0;
            let y = f64::from(k / 100) * 3.0;
            let mut l = shapes::new_rect([x, y], [x + 2.0, y + 2.0], 0.0, None);
            l.id = id(u64::from(k) + 1);
            l.ug = Some(i64::from(k % 4000));
            l
        })
        .collect();
    d.sid = 12_000;
    let text = save_project(&file(d.clone())).unwrap();
    let start = std::time::Instant::now();
    let (f, notes) = load_project_with_report(&text).unwrap();
    let took = start.elapsed();
    assert_eq!((notes, f.data.parts.len()), (vec![], 4000));
    assert_eq!(sequence(&f.data), sequence(&d));
    assert!(took.as_secs() < 10, "{took:?}");
}

/// Measuring thousands of tabs on long outlines took minutes, with the window frozen.
#[test]
fn many_tabs_on_long_outlines_do_not_hold_up_opening() {
    let outline = |n: u64, x: f64, points: usize| {
        let at = |k: usize| {
            let a = std::f64::consts::TAU * k as f64 / points as f64;
            let r = 80.0 + (k % 2) as f64 * 0.05;
            [x + r * a.cos(), 100.0 + r * a.sin()]
        };
        let pts: Vec<[f64; 2]> = (0..points).map(at).collect();
        let op = grid(OpKind::Outside).ops[0].id;
        let mut l = shapes::new_poly(&pts, true, Some(op)).unwrap();
        (l.id, l.ug) = (id(n), Some(1));
        l
    };
    let project = |points: usize, tabs: u64| {
        let mut d = grid(OpKind::Outside);
        d.loops = vec![outline(1, 100.0, points), outline(2, 300.0, points)];
        let tab = |k: u64| TabPt {
            s: id(1 + k % 2),
            u: (k % 97) as f64 / 97.0,
            v: (k % 89) as f64 / 89.0,
        };
        d.ops[0].p.tabs = true;
        d.ops[0].p.tab_pts = Some((0..tabs).map(tab).collect());
        serde_json::to_string(&file(d)).unwrap()
    };
    for (points, tabs, stays) in [(20_000, 4000, Some(true)), (9_000, 1000, None)] {
        let text = project(points, tabs);
        let start = std::time::Instant::now();
        let (f, notes) = load_project_with_report(&text).unwrap();
        let took = start.elapsed();
        assert!(took.as_secs() < 20, "{took:?}");
        assert_eq!(f.data.parts.is_empty(), !notes.is_empty());
        assert!(stays.is_none_or(|s| s == f.data.parts.is_empty()));
        assert_eq!(self::tabs(&f.data), tabs as usize);
    }
}

/// Parts with an old group in between their shapes, and texts of one shape: each once searched the whole project.
#[test]
fn many_parts_and_texts_open_quickly() {
    let square = |n: u64| {
        let x = (n % 200) as f64 * 3.0;
        let mut l = shapes::new_rect([x, 0.0], [x + 2.0, 2.0], 0.0, None);
        l.id = id(n);
        l
    };
    let mut d = shapes::blank_project().data;
    for k in 0..8000 {
        let base = 10 * (k + 1);
        let mut loops: Vec<LoopData> = (1..=3).map(|i| square(base + i)).collect();
        loops[1].ug = Some(1);
        d.parts.push(PartDef {
            id: id(base),
            name: format!("Part {k}"),
            loops,
            ..PartDef::default()
        });
        d.instances.push(PartInstance {
            id: id(base + 5),
            part: id(base),
            ..PartInstance::default()
        });
    }
    let mut texts = shapes::blank_project().data;
    for k in 1..=20_000 {
        let mut l = square(k);
        (l.ug, l.grp) = (Some(k as i64), Some(k as i64));
        texts.loops.push(l);
        texts.groups.push(text(k as i64, None));
    }
    for (d, made) in [(d, 16_000), (texts, 20_000)] {
        let text = serde_json::to_string(&file(d.clone())).unwrap();
        let start = std::time::Instant::now();
        let (f, notes) = load_project_with_report(&text).unwrap();
        let took = start.elapsed();
        assert_eq!((notes, f.data.parts.len()), (vec![], made));
        assert_eq!(sequence(&f.data), sequence(&d));
        assert!(took.as_secs() < 10, "{took:?}");
    }
}
