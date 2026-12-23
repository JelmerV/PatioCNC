//! Units, names, counts and limits, in files that `build.rs` writes.
use super::build::*;
use super::*;
use std::fmt::Write;
use std::time::Instant;

#[test]
fn units_are_found_or_the_file_is_refused() {
    let whole = parts(&[square()]);
    let unit = "#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));";
    let top = |s: &str| floors(&body(s))[1].0;
    // the prism is 5 units thick
    for (text, mm) in [
        ("#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.,.METRE.));", 50.0),
        ("#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));", 5000.0),
        ("#2=(CONVERSION_BASED_UNIT('INCH',#4)LENGTH_UNIT()NAMED_UNIT(#9));#4=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(2.54),#5);#5=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.,.METRE.));", 127.0),
        // a foot of twelve inches, and the measure as a complex entity
        ("#2=(CONVERSION_BASED_UNIT('FOOT',#4)LENGTH_UNIT()NAMED_UNIT(#9));#4=(LENGTH_MEASURE_WITH_UNIT()MEASURE_WITH_UNIT(LENGTH_MEASURE(12.),#5));#5=(CONVERSION_BASED_UNIT('INCH',#6)LENGTH_UNIT()NAMED_UNIT(#9));#6=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.0254),#7);#7=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));", 1524.0),
    ] {
        assert!(near(top(&whole.replace(unit, text)), mm, 1e-6), "{text}");
    }
    let refused = |old: &str, new: &str| {
        assert!(whole.contains(old));
        solids(&whole.replace(old, new)).unwrap_err()
    };
    for (old, new, want) in [
        ("((#2,#3))", "((#3))", "#1 GLOBAL_UNIT_ASSIGNED_CONTEXT: the file does not say in which unit its lengths are"),
        ("GLOBAL_UNIT_ASSIGNED_CONTEXT((#2,#3))", "", "#1 GEOMETRIC_REPRESENTATION_CONTEXT+REPRESENTATION_CONTEXT: the file does not say in which unit its lengths are"),
        (".MILLI.", ".SMALL.", "#2 SI_UNIT: unknown prefix SMALL"),
        (".METRE.", ".GRAM.", "#2 SI_UNIT: should be in METRE"),
        (unit, "#2=(LENGTH_UNIT()NAMED_UNIT(#9));", "#2 LENGTH_UNIT+NAMED_UNIT: this unit is not supported"),
        (unit, "#2=(CONVERSION_BASED_UNIT('X',#4)LENGTH_UNIT());#4=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.),#2);", "#2 CONVERSION_BASED_UNIT+LENGTH_UNIT: refers to other units without end"),
        (unit, "#2=(CONVERSION_BASED_UNIT('X',#4)LENGTH_UNIT());#4=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.),#5);#5=(LENGTH_UNIT()SI_UNIT($,.METRE.));", "#2 CONVERSION_BASED_UNIT+LENGTH_UNIT: not a usable unit"),
        ("((#2,#3))", "((#2,#4,#3))", "#1 GLOBAL_UNIT_ASSIGNED_CONTEXT: refers to #4, which the file does not have"),
    ] {
        assert_eq!(refused(old, new), want);
    }
    let two = "((#2,#4,#3))";
    let s = whole.replace("((#2,#3))", two).replace(
        unit,
        &format!("{unit}#4=(LENGTH_UNIT()SI_UNIT($,.METRE.));"),
    );
    assert!(solids(&s).unwrap_err().contains("two different units"));
}

#[test]
fn a_cone_needs_the_unit_of_its_angle() {
    // the four sides on a cone: nothing evaluates a surface, so its edges need not fit
    let cone = |units: &str| {
        let s = parts(&[square()]).replace(
            "#10297=SURFACE_OF_LINEAR_EXTRUSION('',#10210,#10264)",
            "#10297=CONICAL_SURFACE('',#10113,3.,30.)",
        );
        s.replace(
            "#3=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));",
            units,
        )
    };
    let degree = "#3=(CONVERSION_BASED_UNIT('DEGREE',#4)NAMED_UNIT(#9)PLANE_ANGLE_UNIT());#4=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.0174532925199433),#5);#5=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));";
    let b = body(&cone(degree));
    let got = b.faces.iter().find_map(|f| match f.surface {
        Surface::Cone {
            half_angle_rad,
            radius_mm,
            ..
        } => Some((half_angle_rad, radius_mm)),
        _ => None,
    });
    let (a, r) = got.unwrap();
    assert!(near(a, PI / 6.0, 1e-9) && r == 3.0);
    assert!(reason(&cone(
        "#3=(NAMED_UNIT(*)SOLID_ANGLE_UNIT()SI_UNIT($,.STERADIAN.));"
    ))
    .contains("in which unit its angles are"));
    // 30 radians
    assert!(reason(&cone(
        "#3=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));"
    ))
    .contains("not a cone"));
}

/// Names and counts of a file whose only solid parts are `prisms` and which also has `more`.
fn structure(prisms: usize, more: &str) -> Result<Vec<(String, u32)>, String> {
    let whole = parts(&(0..prisms).map(|_| square()).collect::<Vec<_>>());
    let s = solids(&whole.replace("\nENDSEC;END-ISO", &format!("\n{more}\nENDSEC;END-ISO")))?;
    Ok(s.solids.into_iter().map(|s| (s.name, s.count)).collect())
}

fn named(want: &[(&str, u32)]) -> Vec<(String, u32)> {
    want.iter().map(|(n, c)| (n.to_string(), *c)).collect()
}

#[test]
fn an_assembly_of_mapped_items_is_counted_too() {
    // B holds three of A; an assembly without a product holds two of B
    let three = "#51=REPRESENTATION_MAP(#59,#10000);#52=MAPPED_ITEM('',#51,#59);#53=MAPPED_ITEM('',#51,#59);#54=MAPPED_ITEM('',#51,#59);\
                 #55=SHAPE_REPRESENTATION('',(#52,#53,#54),#1);#56=SHAPE_REPRESENTATION_RELATIONSHIP('','',#20000,#55);\
                 #61=REPRESENTATION_MAP(#59,#20000);#62=MAPPED_ITEM('',#61,#59);#63=MAPPED_ITEM('',#61,#59);#64=SHAPE_REPRESENTATION('',(#62,#63),#1);\
                 #59=AXIS2_PLACEMENT_3D('',#58,$,$);#58=CARTESIAN_POINT('',(0.,0.,0.));";
    assert_eq!(structure(2, three).unwrap(), named(&[("A", 6), ("B", 2)]));
    // a mapped item beside an occurrence of the same part says the same thing twice
    let both = "#51=REPRESENTATION_MAP(#59,#10000);#52=MAPPED_ITEM('',#51,#59);#55=SHAPE_REPRESENTATION('',(#52),#1);\
                #56=SHAPE_REPRESENTATION_RELATIONSHIP('','',#20000,#55);#57=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#20001,#10001,$);\
                #59=AXIS2_PLACEMENT_3D('',#58,$,$);#58=CARTESIAN_POINT('',(0.,0.,0.));";
    assert_eq!(structure(2, both).unwrap(), named(&[("A", 1), ("B", 1)]));
}

#[test]
fn a_solid_in_a_representation_of_its_own_belongs_to_the_product() {
    // as SolidWorks writes it: the product has a representation with only a placement, related to the one with the solid
    let whole = parts(&[square()]);
    let old = "#10005=SHAPE_DEFINITION_REPRESENTATION(#10004,#10000);";
    assert!(whole.contains(old));
    let s = whole.replace(
        old,
        "#10005=SHAPE_DEFINITION_REPRESENTATION(#10004,#50);#50=SHAPE_REPRESENTATION('',(),#1);#51=SHAPE_REPRESENTATION_RELATIONSHIP('','',#50,#10000);",
    );
    assert_eq!(solids(&s).unwrap().solids[0].name, "A");
    // one with a transformation places a part, and is not the same shape
    let more = "#50=(REPRESENTATION_RELATIONSHIP('','',#10000,#20000)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#51)SHAPE_REPRESENTATION_RELATIONSHIP());#51=ITEM_DEFINED_TRANSFORMATION('','',$,$);";
    assert_eq!(structure(2, more).unwrap(), named(&[("A", 1), ("B", 1)]));
}

#[test]
fn the_bodies_of_one_part_get_names_of_their_own() {
    let whole = parts(&[square()]);
    let two = |a: &str, b: &str| {
        let s = whole.replace(
            "MANIFOLD_SOLID_BREP('',",
            &format!("MANIFOLD_SOLID_BREP('{a}',"),
        );
        let s = s.replace("(#10100),#1)", "(#10100,#90),#1)");
        let s = s.replace(
            "\nENDSEC;END-ISO",
            &format!("\n#90=MANIFOLD_SOLID_BREP('{b}',#10101);\nENDSEC;END-ISO"),
        );
        let s = solids(&s).unwrap();
        s.solids.iter().map(|s| s.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(two("Top", "Leg"), ["A – Top", "A – Leg"]);
    assert_eq!(two("", " "), ["A – 1", "A – 2"]);
    assert_eq!(two("NONE", "NONE"), ["A – NONE – 1", "A – NONE – 2"]);
    // a product without a name goes by its number; without a product, by nothing
    let s = whole.replace("PRODUCT('id A','A'", "PRODUCT('id A',''");
    assert_eq!(solids(&s).unwrap().solids[0].name, "id A");
    let s = whole.replace("#10005=SHAPE_DEFINITION_REPRESENTATION(#10004,#10000);", "");
    assert_eq!(solids(&s).unwrap().solids[0].name, "unnamed part");
}

#[test]
fn a_solid_shown_again_in_a_detail_is_not_one_more() {
    // a detail of part A (as a tolerance or a check value has it) whose own representation holds the solid again
    let detail = "#50=SHAPE_ASPECT('','',#10004,.T.);#51=PRODUCT_DEFINITION_SHAPE('','',#50);\
                  #52=SHAPE_DEFINITION_REPRESENTATION(#51,#53);#53=SHAPE_REPRESENTATION('Body 1',(#10100),#1);";
    assert_eq!(structure(1, detail).unwrap(), named(&[("A", 1)]));
    // before the part in the file
    let first = parts(&[square()]).replace("DATA;\n", &format!("DATA;\n{detail}\n"));
    let s = solids(&first).unwrap();
    assert_eq!((s.solids[0].name.as_str(), s.solids[0].count), ("A", 1));
    // B holds two of A
    let used = "#57=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#20001,#10001,$);#58=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','','',#20001,#10001,$);";
    assert_eq!(
        structure(2, &format!("{detail}{used}")).unwrap(),
        named(&[("A", 2), ("B", 1)])
    );
}

#[test]
fn a_detail_that_shows_a_part_by_a_mapped_item_is_not_one_more() {
    let map = "#58=CARTESIAN_POINT('',(0.,0.,0.));#59=AXIS2_PLACEMENT_3D('',#58,$,$);\
               #51=REPRESENTATION_MAP(#59,#10000);#52=MAPPED_ITEM('',#51,#59);#61=REPRESENTATION_MAP(#59,#20000);#62=MAPPED_ITEM('',#61,#59);\
               #57=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#20001,#10001,$);#50=SHAPE_ASPECT('','',#10004,.T.);";
    let once = named(&[("A", 1), ("B", 1)]);
    // the shape of the occurrence itself, of a detail, and of a detail that also holds the solid
    for (of, items) in [
        ("#57", "#52"),
        ("#50", "#52"),
        ("#50", "#10100,#62"),
        ("#50", "#10100,#52,#62"),
    ] {
        for kind in [
            "SHAPE_DEFINITION_REPRESENTATION",
            "PROPERTY_DEFINITION_REPRESENTATION",
        ] {
            let detail = format!(
                "{map}#55=SHAPE_REPRESENTATION('',({items}),#1);#53=PRODUCT_DEFINITION_SHAPE('','',{of});#54={kind}(#53,#55);"
            );
            assert_eq!(structure(2, &detail).unwrap(), once, "{kind} {of} {items}");
        }
    }
    // the same one as the shape of a product does place its parts
    let product = format!(
        "{map}#55=SHAPE_REPRESENTATION('',(#62),#1);{}",
        product(300, "C", 55)
    );
    assert_eq!(structure(2, &product).unwrap(), once);
    let product = product.replace("(#62),#1)", "(#62,#62),#1)");
    assert_eq!(
        structure(2, &product).unwrap(),
        named(&[("A", 2), ("B", 2)])
    );
}

#[test]
fn parts_that_are_placed_without_an_occurrence_give_a_warning() {
    let more = "#50=(REPRESENTATION_RELATIONSHIP('','',#10000,#20000)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#51)SHAPE_REPRESENTATION_RELATIONSHIP());#51=ITEM_DEFINED_TRANSFORMATION('','',$,$);";
    let warnings = |more: &str| {
        let whole = parts(&[square(), square()]);
        solids(&whole.replace("\nENDSEC;END-ISO", &format!("\n{more}\nENDSEC;END-ISO")))
            .unwrap()
            .warnings
    };
    let got = warnings(more);
    assert!(
        got.len() == 1 && got[0].contains("counts may be too low"),
        "{got:?}"
    );
    let used = "#57=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#20001,#10001,$);";
    assert_eq!(warnings(&format!("{more}{used}")), [""; 0]);
}

#[test]
fn a_hollow_that_is_the_outside_again_is_refused() {
    for hollow in ["#10101", "#90"] {
        let s = parts(&[square()])
            .replace(
                "#10100=MANIFOLD_SOLID_BREP('',#10101);",
                &format!("#10100=BREP_WITH_VOIDS('',#10101,({hollow}));"),
            )
            .replace(
                "\nENDSEC;END-ISO",
                "\n#90=ORIENTED_CLOSED_SHELL('',*,#10101,.F.);\nENDSEC;END-ISO",
            );
        let got = reason(&s);
        assert!(
            got.starts_with("#10101 CLOSED_SHELL: edge #")
                && got.ends_with("belongs to another shell too"),
            "{got}"
        );
    }
}

#[test]
fn the_shape_of_a_product_may_be_a_complex_entity() {
    let whole = parts(&[square()]);
    let s = whole
        .replace(
            "#10005=SHAPE_DEFINITION_REPRESENTATION(#10004,#10000);",
            "#10005=(PROPERTY_DEFINITION_REPRESENTATION(#10004,#10000)SHAPE_DEFINITION_REPRESENTATION());",
        )
        .replace(
            "#10004=PRODUCT_DEFINITION_SHAPE('','',#10001);",
            "#10004=(PRODUCT_DEFINITION_SHAPE()PROPERTY_DEFINITION('','',#10001));",
        );
    assert_eq!(s.matches("=(PRO").count(), 2);
    assert_eq!(solids(&s).unwrap().solids[0].name, "A");
}

#[test]
fn what_is_not_an_exact_solid_is_named() {
    let whole = parts(&[square(), square()]);
    // a part that has only a surface model is listed with its reason
    let s = whole.replace("(#20100),#1)", "(#90),#1)").replace(
        "#20100=MANIFOLD_SOLID_BREP('',#20101);",
        "#90=SHELL_BASED_SURFACE_MODEL('',(#20101));",
    );
    let s = solids(&s).unwrap();
    assert_eq!(s.solids.len(), 2);
    assert_eq!(s.solids[1].name, "B");
    assert_eq!(
        s.solids[1].body.as_ref().unwrap_err(),
        "SHELL_BASED_SURFACE_MODEL is not supported (#90)"
    );
    // beside a solid it is left out, once with a word
    let s = whole.replace(
        "(#20100),#1)",
        "(#20100,#90,#91),#1);#90=TESSELLATED_SOLID('');#91=TESSELLATED_SOLID('')",
    );
    let s = solids(&s).unwrap();
    assert_eq!(
        (s.solids.len(), s.warnings),
        (2, vec!["B: TESSELLATED_SOLID is not read".to_string()])
    );
    // a solid that no representation holds has no unit
    let s = solids(&whole.replace("(#20100),#1)", "(),#1)")).unwrap();
    assert_eq!(
        s.solids[1].body.as_ref().unwrap_err(),
        "#20100 MANIFOLD_SOLID_BREP: belongs to no part of the file"
    );
    let s = solids(&file(MM)).unwrap();
    assert!(s.solids.is_empty() && s.warnings.is_empty());
}

#[test]
fn an_assembly_made_to_do_harm_is_refused() {
    let nauo = |i: usize, a: usize, b: usize| {
        format!("#{i}=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#{a},#{b},$);")
    };
    assert_eq!(
        structure(1, &nauo(50, 10001, 10001)).unwrap_err(),
        "#10000 ADVANCED_BREP_SHAPE_REPRESENTATION: an assembly contains itself"
    );
    let ring = nauo(50, 10001, 20001) + nauo(51, 20001, 10001).as_str();
    assert!(structure(2, &ring).unwrap_err().contains("contains itself"));
    // forty levels that each hold the next twice: 2^40 of the last
    let mut deep = String::new();
    for i in 0..40 {
        let p = 100_000 + 10 * i;
        write!(deep, "#{p}=PRODUCT_DEFINITION('','',#10002,$);").unwrap();
        let next = if i == 39 { 10001 } else { p + 10 };
        deep += &(nauo(p + 1, p, next) + nauo(p + 2, p, next).as_str());
    }
    assert_eq!(
        structure(1, &deep).unwrap_err(),
        "a part occurs more than 1000000 times"
    );
    // a hundred thousand levels, each holding the next once
    let mut long = String::new();
    for i in 0..100_000 {
        let p = 100_000 + 10 * i;
        let next = if i == 99_999 { 10001 } else { p + 10 };
        write!(
            long,
            "#{p}=PRODUCT_DEFINITION('','',#10002,$);{}",
            nauo(p + 1, p, next)
        )
        .unwrap();
    }
    assert_eq!(structure(1, &long).unwrap(), named(&[("A", 1)]));
    let scaled = "#50=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',$,$,#51,2.,$);";
    let whole =
        parts(&[square()]).replace("\nENDSEC;END-ISO", &format!("\n{scaled}\nENDSEC;END-ISO"));
    assert!(solids(&whole).unwrap().warnings[0].contains("scale or mirror"));
}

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
