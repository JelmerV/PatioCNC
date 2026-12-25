//! The one project format (decision G21, G5 of the [model plan](../../docs/plans/model.md#r24-persistence)): what PatioCNC writes and
//! reads, and why it refuses anything else. PutiaCNC projects are read whatever their versions wrote.
use super::{from_putia, root, value};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::persistence::CURRENT_VERSION;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::{LinkedOffset, OffsetSide};
use patiocnc_core::{load_project, parts, project_for_save, save_project, shapes, ProjectData};
use serde_json::{json, Value};

fn plain() -> Value {
    value(&std::fs::read_to_string(root().join("tests/data/outside_holes.project.json")).unwrap())
}

fn refused(v: &Value) -> String {
    load_project(&v.to_string()).unwrap_err()
}

#[test]
fn one_format_is_written_and_read() {
    assert_eq!(CURRENT_VERSION, 6);
    let mut f = shapes::blank_project();
    assert_eq!(f.v, 6);
    // whatever number the project has in memory, also without `project_for_save`
    f.v = 2;
    assert_eq!(value(&save_project(&f).unwrap())["v"], json!(6));
    let saved = save_project(&project_for_save(&f, "x")).unwrap();
    assert_eq!(value(&saved)["v"], json!(6));
    assert_eq!(load_project(&saved).unwrap().v, 6);
    // the `data.v` that files of PutiaCNC carry is no field of the project: it is dropped on save
    let mut old = plain();
    from_putia(&mut old);
    old["data"]["v"] = json!(1);
    let saved = value(&save_project(&load_project(&old.to_string()).unwrap()).unwrap());
    assert_eq!(
        (&saved["app"], &saved["v"]),
        (&json!("patio-cnc"), &json!(6))
    );
    assert!(saved["data"].get("v").is_none());
}

#[test]
fn other_patiocnc_formats_are_refused_by_name() {
    let earlier = |v: &str| {
        format!(
            "This project was saved by an earlier version of PatioCNC (project format {v}; this version reads only format 6). \
             Projects of earlier PatioCNC versions are not supported."
        )
    };
    let newer = |v: u32| {
        format!(
            "This project was saved by a newer version of PatioCNC (project format {v}; this version reads only format 6). \
             Open it with that version or a newer one."
        )
    };
    let mut none = plain();
    none.as_object_mut().unwrap().remove("v");
    assert_eq!(refused(&none), earlier("none"));
    for (version, want) in (0..6)
        .map(|v| (v, earlier(&v.to_string())))
        .chain([7, 99].map(|v| (v, newer(v))))
    {
        let mut v = plain();
        v["v"] = json!(version);
        assert_eq!(refused(&v), want);
        // also when its content no longer decodes as this version's
        v["data"]["ops"][0]["p"]["type"] = json!("another kind");
        assert_eq!(refused(&v), want);
        v["data"] = json!("no longer an object");
        assert_eq!(refused(&v), want);
    }
    for bad in [json!(-1), json!("6"), json!(6.5)] {
        let mut v = plain();
        v["v"] = bad;
        let said = refused(&v);
        assert!(said.contains("no valid format number") && !said.contains("earlier"));
    }
    let mut other = plain();
    other["app"] = json!("another-program");
    assert_eq!(refused(&other), "This is not a PatioCNC project file.");
}

#[test]
fn putiacnc_projects_of_each_version_are_read_alike() {
    let mut newest = plain();
    from_putia(&mut newest);
    let want = load_project(&newest.to_string()).unwrap();
    assert_eq!(want, load_project(&plain().to_string()).unwrap());
    let mut old = newest.clone();
    old["v"] = json!(1);
    assert_eq!(load_project(&old.to_string()).unwrap(), want);
    old.as_object_mut().unwrap().remove("v");
    assert_eq!(load_project(&old.to_string()).unwrap(), want);
    for never in [json!(3), json!(6), json!("2")] {
        old["v"] = never;
        assert!(refused(&old).contains("which PutiaCNC never wrote"));
    }
}

/// The keys of older files could change what is cut when they are passed over, so a PatioCNC file that has one is refused.
#[test]
fn keys_only_putiacnc_wrote_are_refused_in_a_patiocnc_file() {
    let set = |edit: &dyn Fn(&mut Value)| {
        let mut v = plain();
        edit(&mut v["data"]);
        v
    };
    let cases = [
        ("job.air", set(&|d| d["job"]["air"] = json!(true))),
        ("job.air", set(&|d| d["job"]["air"] = json!(false))),
        ("job.post", set(&|d| d["job"]["post"] = json!("mach"))),
        (
            "tabPts.l",
            set(&|d| d["ops"][0]["p"]["tabPts"] = json!([{"l": 0, "u": 0.5, "v": 0.0}])),
        ),
        (
            "loops.ops",
            set(&|d| {
                let op = d["loops"][0].as_object_mut().unwrap().remove("op");
                d["loops"][0]["ops"] = op.unwrap();
            }),
        ),
        ("loops.ug", set(&|d| d["loops"][0]["ug"] = json!(3))),
        (
            "piece",
            set(&|d| {
                d["ops"][0]["p"]["piece"] =
                    json!({"x": 200.0, "y": 0.0, "w": 60.0, "h": 40.0, "t": 6.0})
            }),
        ),
    ];
    for (key, mut v) in cases {
        let e = refused(&v);
        assert!(e.contains(&format!("({key})")), "{key}: {e}");
        from_putia(&mut v);
        load_project(&v.to_string()).unwrap_or_else(|e| panic!("{key}: {e}"));
    }
}

/// A file with something PutiaCNC never had was not written by it, and would not be read by its rules.
#[test]
fn a_putiacnc_file_with_what_it_never_had_is_refused() {
    let id = ObjectId::from_wire;
    let file = |edit: &dyn Fn(&mut ProjectData)| {
        let mut f = shapes::blank_project();
        f.data.loops = [0.0, 40.0, 80.0]
            .map(|x| shapes::new_rect([x, 0.0], [x + 20.0, 20.0], 0.0, None))
            .into();
        patiocnc_core::persistence::validate_and_normalize(&mut f.data);
        edit(&mut f.data);
        let mut v = value(&save_project(&f).unwrap());
        load_project(&v.to_string()).unwrap();
        from_putia(&mut v);
        v
    };
    let curve = file(&|d| {
        let c = patiocnc_core::curve::Contour::circle_of([5.0, 5.0], 4.0).unwrap();
        d.loops[0].set_native(c, None).unwrap();
    });
    let nested = file(&|d| {
        let a = parts::make_part(d, &[id(1)].into(), "A").unwrap();
        parts::make_part(d, &[id(2)].into(), "B").unwrap();
        let at = d.instances.iter().position(|i| i.id == a).unwrap();
        let child = d.instances.remove(at);
        d.parts[1].children.push(child);
    });
    let linked = file(&|d| {
        let offset = LinkedOffset {
            source: id(1),
            distance_mm: 2.0,
            side: OffsetSide::Outside,
        };
        linked::put(d, None, Feature::Offset { offset }, None).unwrap();
    });
    let ordered = file(&|d| {
        let sel: Selection = [id(1), id(3)].into();
        let order = patiocnc_core::cut_order::explicit(d);
        parts::make_part(d, &sel, "").unwrap();
        patiocnc_core::cut_order::record(d, order);
        assert!(!d.cut_order.is_empty());
    });
    let sheets = file(&|d| {
        let mut board = d.stock.clone();
        board.name = "Oak".into();
        d.sheets.push(patiocnc_core::model::Sheet {
            id: id(9),
            x: d.stock.w + 50.0,
            y: 0.0,
            stock: board,
            clamps: None,
        });
    });
    for (what, v) in [
        ("curves", curve),
        ("several sheets", sheets),
        ("groups in groups", nested),
        ("linked or generated shapes", linked),
        ("a cutting order", ordered),
    ] {
        let e = refused(&v);
        assert!(e.contains(&format!("but it has {what}, which")), "{e}");
    }
}
