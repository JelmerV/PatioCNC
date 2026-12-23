//! Files that are made to take long, or to need much memory: each is read or refused quickly.
use super::build::*;
use super::*;
use std::fmt::Write;
use std::time::Instant;

/// Reads a file that is made to take long.
fn timed(what: &str, s: &str) -> Result<Solids, String> {
    let t = Instant::now();
    let r = solids(s);
    println!("{what}: {:?}", t.elapsed());
    // these take up to 10 seconds in the test build; without a limit, minutes to days
    assert!(t.elapsed().as_secs() < 60, "{what} took {:?}", t.elapsed());
    r
}

/// Part A of `prism` as `n` solids that all have its one shell.
fn copies(prism: Prism, n: usize, more: &str) -> String {
    let (mut many, mut items) = (String::new(), String::new());
    for i in 0..n {
        write!(many, "#{}=MANIFOLD_SOLID_BREP('',#10101);", 2_000_000 + i).unwrap();
        write!(items, ",#{}", 2_000_000 + i).unwrap();
    }
    parts(&[prism])
        .replace("(#10100),#1)", &format!("(#10100{items}),#1)"))
        .replace(
            "\nENDSEC;END-ISO",
            &format!("\n{many}{more}\nENDSEC;END-ISO"),
        )
}

#[test]
fn solids_that_share_one_large_curve_have_a_limit_together() {
    // a zigzag of 20 000 points along X, at both heights
    let zigzag = |z: f64, first: usize| {
        let (mut points, mut refs) = (String::new(), vec![]);
        for i in 0..20_000 {
            let (id, x) = (first + i, i as f64 / 100.0);
            write!(
                points,
                "#{id}=CARTESIAN_POINT('',({x:?},{}.,{z:?}));",
                i % 2
            )
            .unwrap();
            refs.push(format!("#{id}"));
        }
        (points, refs.join(","))
    };
    let (low, high) = (zigzag(0.0, 1_000_000), zigzag(T, 1_100_000));
    let p = || {
        Prism(vec![
            side([0.0, 0.0], "$0=POLYLINE('',(@$z@));", true, true),
            straight([199.99, 1.0], [0.0, 0.0]),
        ])
    };
    let file = |n| {
        copies(p(), n, &format!("{}{}", low.0, high.0))
            .replace("@0.0@", &low.1)
            .replace("@5.0@", &high.1)
    };
    let few = timed("three", &file(2)).unwrap();
    assert_eq!(few.solids.len(), 3);
    for s in &few.solids {
        let longest = s
            .body
            .as_ref()
            .unwrap()
            .edges
            .iter()
            .map(|e| e.points.len())
            .max();
        assert_eq!(longest, Some(20_000));
    }
    let e = timed("many", &file(50_000)).unwrap_err();
    assert_eq!(e, "the solids of this file are too large to read");
}

#[test]
fn a_file_of_very_many_solids_is_read_or_refused_quickly() {
    let s = timed("one shell", &copies(square(), 20_000, "")).unwrap();
    assert_eq!(s.solids.len(), 20_001);
    assert!(s.solids.iter().all(|s| s.body.is_ok()));
    // one solid named a million times is one solid
    let again = parts(&[square()]).replace(
        "(#10100),#1)",
        &format!("(#10100{}),#1)", ",#10100".repeat(1_000_000)),
    );
    let s = timed("one solid", &again).unwrap();
    assert_eq!((s.solids.len(), s.solids[0].count), (1, 1));
    let mut many = String::new();
    for i in 0..100_001 {
        write!(many, "#{i}=MANIFOLD_SOLID_BREP('',#9);").unwrap();
    }
    assert_eq!(
        timed("solids", &file(&many)).unwrap_err(),
        "the file has more than 100000 solids"
    );
}

#[test]
fn solids_that_are_refused_late_have_a_limit_together() {
    // each one flattens the whole curve before its vertex turns out to lie off it, so nothing of it is ever kept
    let mut points = String::new();
    let mut refs = vec![];
    for i in 0..20_000 {
        write!(
            points,
            "#{}=CARTESIAN_POINT('',({:?},{}.,0.));",
            1_000_000 + i,
            i as f64 / 100.0,
            i % 2
        )
        .unwrap();
        refs.push(format!("#{}", 1_000_000 + i));
    }
    let p = Prism(vec![
        side(
            [50.0, 9.0],
            &format!("$0=POLYLINE('',({}));", refs.join(",")),
            true,
            true,
        ),
        straight([199.99, 1.0], [50.0, 9.0]),
    ]);
    let e = timed("late", &copies(p, 50_000, &points)).unwrap_err();
    assert_eq!(e, "the solids of this file are too large to read");
}

#[test]
fn a_wide_unit_and_many_contexts_are_read_or_refused_quickly() {
    let whole = parts(&[square()]);
    let wide = format!("SI_UNIT({}.MILLI.,.METRE.)", "1,".repeat(1_000_000));
    let e = timed(
        "wide unit",
        &whole.replace("SI_UNIT(.MILLI.,.METRE.)", &wide),
    )
    .unwrap_err();
    assert_eq!(e, "#2 SI_UNIT: has 1000002 values, which no unit has");
    // 20 000 contexts that each name 63 units, each unit 60 steps from the metre, all for one solid
    let mut s = String::new();
    for u in 0..63 {
        for i in 0..60 {
            let id = 100_000 + 1000 * u + 2 * i;
            write!(
                s,
                "#{id}=(CONVERSION_BASED_UNIT('X',#{})LENGTH_UNIT());",
                id + 1
            )
            .unwrap();
            let next = if i == 59 { 2 } else { id + 2 };
            write!(
                s,
                "#{}=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.),#{next});",
                id + 1
            )
            .unwrap();
        }
    }
    let units: Vec<String> = (0..63)
        .map(|u| format!("#{}", 100_000 + 1000 * u))
        .collect();
    for i in 0..20_000 {
        let id = 1_000_000 + 2 * i;
        write!(
            s,
            "#{id}=SHAPE_REPRESENTATION('',(#10100),#{});#{}=GLOBAL_UNIT_ASSIGNED_CONTEXT('','',({}));",
            id + 1,
            id + 1,
            units.join(",")
        )
        .unwrap();
    }
    let s = whole.replace("\nENDSEC;END-ISO", &format!("\n{s}\nENDSEC;END-ISO"));
    let s = timed("many contexts", &s).unwrap();
    assert_eq!((s.solids.len(), s.solids[0].count), (1, 1));
    assert_eq!(s.solids[0].body.as_ref().err(), None);
}

#[test]
fn an_entity_of_many_long_types_costs_little_however_often_it_is_named() {
    let long = |i: usize| format!("{}{i:02}()", "X".repeat(126));
    let types: String = (0..63).map(long).collect();
    // two million times as an item of a part
    let whole = parts(&[square()]);
    let s = whole
        .replace(
            "(#10100),#1)",
            &format!("(#10100{}),#1)", ",#90".repeat(2_000_000)),
        )
        .replace(
            "\nENDSEC;END-ISO",
            &format!("\n#90=({types});\nENDSEC;END-ISO"),
        );
    assert_eq!(timed("many types", &s).unwrap().solids.len(), 1);
    // in the reason of a hundred thousand solids, as their shell
    let s = copies(square(), 99_000, "").replace(
        "#10101=CLOSED_SHELL(",
        &format!("#10101=({types});#91=CLOSED_SHELL("),
    );
    let s = timed("long reasons", &s).unwrap();
    assert_eq!(s.solids.len(), 99_001);
    assert!(s
        .solids
        .iter()
        .all(|s| s.body.as_ref().unwrap_err().len() < 300));
    // and in the warnings of as many parts
    let mut more = format!("#90=(TESSELLATED_SOLID(){types});");
    for i in 0..20_000 {
        write!(
            more,
            "#{}=SHAPE_REPRESENTATION('P{i}',(#10100,#90),#1);",
            1_000_000 + i
        )
        .unwrap();
    }
    let s = whole.replace("\nENDSEC;END-ISO", &format!("\n{more}\nENDSEC;END-ISO"));
    let s = timed("warnings", &s).unwrap();
    assert_eq!(s.warnings.len(), 101);
    assert_eq!(s.warnings[100], "19900 more shapes are not read");
    assert!(s.warnings.iter().all(|w| w.len() < 300));
}

#[test]
fn splines_of_a_high_degree_are_charged_for_their_work() {
    // 200 sides of degree 25, in 41 solids: few points, and a lot of work for each
    let (sides, degree) = (200, 25);
    let at = |i: usize| {
        let a = i as f64 * TAU / sides as f64;
        [500.0 * a.cos(), 500.0 * a.sin()]
    };
    let profile = (0..sides).map(|i| {
        let (a, b) = (at(i), at((i + 1) % sides));
        let refs: Vec<&str> = (0..=degree).map(|k| if k <= degree / 2 { "$1" } else { "$2" }).collect();
        let curve = format!(
            "$0=B_SPLINE_CURVE_WITH_KNOTS('',{degree},({}),.UNSPECIFIED.,.F.,.F.,({m},{m}),(0.,1.),.UNSPECIFIED.);\
             $1=CARTESIAN_POINT('',({:?},{:?},$z));$2=CARTESIAN_POINT('',({:?},{:?},$z));",
            refs.join(","), a[0], a[1], b[0], b[1], m = degree + 1
        );
        side(a, &curve, true, true)
    });
    let e = timed("degree", &copies(Prism(profile.collect()), 40, "")).unwrap_err();
    assert_eq!(e, "the solids of this file are too large to read");
}

#[test]
fn flattening_a_curve_of_a_high_degree_is_charged_for_its_work() {
    // one curve of degree 25 that takes many pieces, in very many solids
    let refs: Vec<String> = (1..=26).map(|i| format!("${i}")).collect();
    let mut curve = format!("$0=B_SPLINE_CURVE_WITH_KNOTS('',25,({}),.UNSPECIFIED.,.F.,.F.,(26,26),(0.,1.),.UNSPECIFIED.);", refs.join(","));
    for i in 0..26 {
        let y = if i % 2 == 1 && i < 25 { 300_000 } else { 0 };
        write!(
            curve,
            "${}=CARTESIAN_POINT('',({}.,{y}.,$z));",
            i + 1,
            40 * i
        )
        .unwrap();
    }
    let profile = || {
        Prism(vec![
            side([0.0, 0.0], &curve, true, true),
            straight([1000.0, 0.0], [1000.0, 400_000.0]),
            straight([1000.0, 400_000.0], [0.0, 400_000.0]),
            straight([0.0, 400_000.0], [0.0, 0.0]),
        ])
    };
    let s = timed("one", &copies(profile(), 0, "")).unwrap();
    let points = s.solids[0]
        .body
        .as_ref()
        .unwrap()
        .edges
        .iter()
        .map(|e| e.points.len())
        .max()
        .unwrap();
    // far fewer points than may be kept
    assert!((200..10_000).contains(&points));
    let e = timed("many", &copies(profile(), 200, "")).unwrap_err();
    assert_eq!(e, "the solids of this file are too large to read");
}
