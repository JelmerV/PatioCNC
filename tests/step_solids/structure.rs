//! Units, names and counts, in files that `build.rs` writes.
use super::build::*;
use super::*;
use std::fmt::Write;

#[test]
fn units_are_found_or_the_file_is_refused() {
    let whole = parts(&[square()]);
    let unit = "#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));";
    let top = |s: &str| floors(&body(s))[1].0;
    // the prism is 5 units thick
    for (text, mm) in [
        ("#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.,.METRE.));", 50.0),
        ("#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));", 5000.0),
        ("#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.DECI.,.METRE.));", 500.0),
        ("#2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.DECA.,.METRE.));", 50_000.0),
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
    // written as a complex entity
    let whole = "#52=MAPPED_ITEM('',#51,#59);";
    let complex =
        "#52=(GEOMETRIC_REPRESENTATION_ITEM()MAPPED_ITEM(#51,#59)REPRESENTATION_ITEM(''));";
    assert!(three.contains(whole));
    assert_eq!(
        structure(2, &three.replace(whole, complex)).unwrap(),
        named(&[("A", 6), ("B", 2)])
    );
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

/// The counts of A and B with `more` in the file, and its warnings.
fn counts(whole: &str, more: &str) -> (Vec<(String, u32)>, Vec<String>) {
    let s = whole.replace("\nENDSEC;END-ISO", &format!("\n{more}\nENDSEC;END-ISO"));
    let s = solids(&s).unwrap();
    (
        s.solids.into_iter().map(|s| (s.name, s.count)).collect(),
        s.warnings,
    )
}

#[test]
fn a_count_is_right_or_comes_with_a_warning() {
    // #55 holds A three times
    let map = "#58=CARTESIAN_POINT('',(0.,0.,0.));#59=AXIS2_PLACEMENT_3D('',#58,$,$);#51=REPRESENTATION_MAP(#59,#10000);\
               #52=MAPPED_ITEM('',#51,#59);#53=MAPPED_ITEM('',#51,#59);#54=MAPPED_ITEM('',#51,#59);#55=SHAPE_REPRESENTATION('',(#52,#53,#54),#1);";
    let c = product(300, "C", 55);
    let plain = "#300=PRODUCT_DEFINITION('design','',#301,$);";
    assert!(c.contains(plain));
    let aspect = |rep: &str| {
        format!("#90=SHAPE_ASPECT('','',#10004,.T.);#91=PRODUCT_DEFINITION_SHAPE('','',#90);#92=SHAPE_DEFINITION_REPRESENTATION(#91,{rep});")
    };
    let check = |of: &str| {
        format!("#80=PROPERTY_DEFINITION('geometric validation property','',{of});#81=PROPERTY_DEFINITION_REPRESENTATION(#80,#55);")
    };
    let whole = parts(&[square(), square()]);
    let three = named(&[("A", 3), ("B", 1)]);
    for more in [
        c.clone(),
        c.replace(plain, "#300=(PRODUCT_DEFINITION('design','',#301,$)PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS(()));"),
        c.replace(plain, "#300=(CHARACTERIZED_OBJECT('','')PRODUCT_DEFINITION('design','',#301,$));"),
        c.replace(plain, "#300=PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS('design','',#301,$,());"),
        // the shape of C has a check value, or shows a detail of A as well
        format!("{c}{}", check("#300")),
        format!("{c}{}", aspect("#55")),
    ] {
        assert_eq!(counts(&whole, &format!("{map}{more}")), (three.clone(), vec![]), "{more}");
    }
    // it belongs to nothing the file names
    let open = "the file places parts outside its named assemblies; the counts may be wrong";
    for more in [
        String::new(),
        check("#20001"),
        c.replace(
            "SHAPE_DEFINITION_REPRESENTATION",
            "PROPERTY_DEFINITION_REPRESENTATION",
        ),
    ] {
        assert_eq!(
            counts(&whole, &format!("{map}{more}")),
            (three.clone(), vec![open.to_string()]),
            "{more}"
        );
    }
    // a detail shows it, and so shows A
    let through = format!("#61=REPRESENTATION_MAP(#59,#55);#62=MAPPED_ITEM('',#61,#59);#63=SHAPE_REPRESENTATION('',(#62),#1);{}", aspect("#63"));
    assert_eq!(counts(&whole, &format!("{map}{through}")).1, [open]);
    let once = named(&[("A", 1), ("B", 1)]);
    assert_eq!(
        counts(&whole, &format!("{map}{}", aspect("#55"))),
        (once, vec![])
    );
}

#[test]
fn an_occurrence_finds_its_part_however_the_definition_is_written() {
    let used: String = (0..3)
        .map(|i| format!("#5{i}=NEXT_ASSEMBLY_USAGE_OCCURRENCE('{i}','','',#20001,#10001,$);"))
        .collect();
    let whole = parts(&[square(), square()]);
    let plain = "#10001=PRODUCT_DEFINITION('design','',#10002,$);";
    assert!(whole.contains(plain));
    for d in [
        plain,
        "#10001=(PRODUCT_DEFINITION('design','',#10002,$)PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS(()));",
        "#10001=(PRODUCT_DEFINITION('design','',#10002,$));",
    ] {
        let got = counts(&whole.replace(plain, d), &used);
        assert_eq!(got, (named(&[("A", 3), ("B", 1)]), vec![]), "{d}");
    }
    // one of a kind this reader does not know is not lost without a word
    let (got, warnings) = counts(
        &whole.replace(plain, "#10001=PART_VIEW('design','',#10002,$);"),
        &used,
    );
    assert_eq!(got[0].1, 1);
    assert_eq!(
        warnings,
        [
            "1 of the assembly's parts have no shape in this file, the first is unnamed part",
            "solids that belong to no part the file names: 1, the first is #10100; their counts may be too low"
        ]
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
    // a second placement of A, or an occurrence of something else, does not name them all
    let again = more.replace("#50=", "#52=").replace("#51=ITEM", "#53=ITEM");
    let map = "#58=CARTESIAN_POINT('',(0.,0.,0.));#59=AXIS2_PLACEMENT_3D('',#58,$,$);#61=REPRESENTATION_MAP(#59,#10000);\
               #62=MAPPED_ITEM('',#61,#59);#63=MAPPED_ITEM('',#61,#59);#64=SHAPE_REPRESENTATION('',(#62,#63),#1);\
               #65=SHAPE_REPRESENTATION_RELATIONSHIP('','',#20000,#64);";
    let other = format!(
        "{}#57=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#20001,#301,$);",
        product(301, "C", 310) + shape(310, "").as_str()
    );
    for (more, want) in [
        (format!("{more}{again}{used}"), true),
        (format!("{map}{used}"), true),
        (format!("{more}{other}"), true),
        (
            format!("{more}{again}{used}{}", used.replace("#57", "#56")),
            false,
        ),
        (format!("{map}{used}{}", used.replace("#57", "#56")), false),
    ] {
        let got = warnings(&more);
        let low = got
            .iter()
            .any(|w| w.contains("without naming their occurrences"));
        assert_eq!(low, want, "{more}: {got:?}");
    }
}

/// Three of A in B; what B's file says about A is `old` turned into `new`.
fn three_of_a(old: &str, new: &str) -> (Vec<(String, u32)>, Vec<String>) {
    let used: String = (0..3)
        .map(|i| format!("#5{i}=NEXT_ASSEMBLY_USAGE_OCCURRENCE('{i}','','',#20001,#10001,$);"))
        .collect();
    let whole = parts(&[square(), square()]);
    assert!(whole.contains(old), "{old}");
    counts(&whole.replace(old, new), &used)
}

#[test]
fn a_solid_that_no_part_claims_is_not_counted_without_a_word() {
    let old = "#10005=SHAPE_DEFINITION_REPRESENTATION(#10004,#10000);";
    let related = |by: &str| {
        three_of_a(old, &format!("#10005=SHAPE_DEFINITION_REPRESENTATION(#10004,#60);#60=SHAPE_REPRESENTATION('',(#10100),#1);#61={by}('','',#60,#10000);")
            .replace("(#10100)", "()"))
    };
    // declared to be the same shape it is A; only related to it, nobody says whose it is
    let three = named(&[("A", 3), ("B", 1)]);
    assert_eq!(
        related("SHAPE_REPRESENTATION_RELATIONSHIP"),
        (three, vec![])
    );
    let (got, warnings) = related("REPRESENTATION_RELATIONSHIP");
    assert_eq!(got[0], ("unnamed part".to_string(), 1));
    assert_eq!(
        warnings,
        [
            "parts without a solid that is read: 1, the first is A",
            "solids that belong to no part the file names: 1, the first is #10100; their counts may be too low"
        ]
    );
}

#[test]
fn a_part_of_a_shape_this_reader_does_not_know_is_named() {
    for shape in ["FACE_BASED_SURFACE_MODEL", "GEOMETRIC_SET", "SOMETHING_NEW"] {
        let (got, warnings) = three_of_a(
            "(#10100),#1)",
            &format!("(#90),#1);#90={shape}('',(#10101))"),
        );
        // (the solid is still in the file, in no representation)
        assert_eq!(got.last().unwrap().0, "B", "{shape}");
        assert_eq!(
            warnings,
            ["parts without a solid that is read: 1, the first is A"],
            "{shape}"
        );
    }
}

#[test]
fn a_product_with_the_shape_of_another_is_mentioned() {
    let whole = parts(&[square()]);
    let (got, warnings) = counts(&whole, &product(300, "C", 10000));
    assert_eq!(got, named(&[("A", 1)]));
    assert_eq!(
        warnings,
        ["products that have the shape of another one and are not listed: 1, the first is C"]
    );
}

#[test]
fn every_part_has_the_units_of_its_own_context() {
    let inch = "#4=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#5))REPRESENTATION_CONTEXT('',''));\
                #5=(CONVERSION_BASED_UNIT('INCH',#6)LENGTH_UNIT()NAMED_UNIT(*));#6=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#2);";
    let whole = parts(&[square(), square(), square()]);
    let s = whole
        .replace("(#20100),#1)", "(#20100),#4)")
        .replace("\nENDSEC;END-ISO", &format!("\n{inch}\nENDSEC;END-ISO"));
    let s = solids(&s).unwrap();
    let thick: Vec<f64> = s
        .solids
        .iter()
        .map(|s| floors(s.body.as_ref().unwrap())[1].0)
        .collect();
    assert!(near(thick[0], 5.0, 1e-9) && near(thick[1], 127.0, 1e-9));
    assert!(near(thick[2], 5.0, 1e-9), "{thick:?}");
    // one solid cannot have both
    let both = format!("{inch}#70=SHAPE_REPRESENTATION('',(#10100),#4);#71=SHAPE_REPRESENTATION_RELATIONSHIP('','',#10000,#70);");
    let s =
        solids(&whole.replace("\nENDSEC;END-ISO", &format!("\n{both}\nENDSEC;END-ISO"))).unwrap();
    let why = s.solids[0].body.as_ref().unwrap_err();
    assert!(why.contains("is given in two different units"), "{why}");
    // a detail that shows it again without a unit does not take away its own
    let bare = "#70=SHAPE_REPRESENTATION('x',(#10100),#72);#72=REPRESENTATION_CONTEXT('','');";
    let s =
        solids(&whole.replace("\nENDSEC;END-ISO", &format!("\n{bare}\nENDSEC;END-ISO"))).unwrap();
    assert!(s.solids.iter().all(|s| s.body.is_ok()));
}

#[test]
fn the_name_of_many_solids_stays_short() {
    // one directive stands for 200 characters, 200 times over
    let long = format!("\\X2\\{}\\X0\\", "4E00".repeat(200)).repeat(200);
    let whole = parts(&[square()]).replace("'A'", &format!("'{long}'"));
    let s = solids(&whole).unwrap();
    assert_eq!(s.solids[0].name, "一".repeat(200));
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
        "#10000 ADVANCED_BREP_SHAPE_REPRESENTATION: an assembly contains itself, or has the shape of a part in it"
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
