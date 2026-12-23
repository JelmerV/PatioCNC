//! The gallery's router bit holder and collet holder (`examples/gallery/tool_rack.rs`): they generate cleanly, their holes can be
//! changed in number and size, the tools fit, and the published files are the ones the example writes.
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{expand, generate, load_project, shapes, Units};

#[path = "../examples/gallery/tool_rack.rs"]
mod rack;
use rack::{Rack, BITS, COLLETS, HOLE_DEPTH, RIM};

fn built(r: &Rack) -> ProjectData {
    let mut d = shapes::blank_project().data;
    rack::build(&mut d, r).unwrap();
    d
}

/// Centre and diameter of every hole the project bores to the depth of the tool holes, copies included.
fn bored(d: &ProjectData) -> Vec<([f64; 2], f64)> {
    let cut = expand::for_cutting(d).data;
    let op = cut.ops.iter().find(|o| o.name == "Tool holes").unwrap();
    assert_eq!((op.p.kind, op.p.depth), (OpKind::Bore, HOLE_DEPTH));
    cut.loops
        .iter()
        .filter(|l| l.uses_operation(op.id))
        .map(|l| {
            let b = shapes::bbox(l).unwrap();
            ([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], b[2] - b[0])
        })
        .collect()
}

#[test]
fn both_racks_bore_every_hole_and_only_ask_for_the_cutting_length() {
    for r in [BITS, COLLETS] {
        let d = built(&r);
        assert_eq!(bored(&d).len(), rack::holes(&r).len(), "{}", r.title);
        let out = generate(&d, Units::Metric).unwrap();
        for (i, o) in d.ops.iter().enumerate() {
            assert!(out.moves.iter().any(|m| m.op == i), "{} cuts", o.name);
        }
        let other: Vec<_> = checks::run(&d, &out)
            .into_iter()
            .chain(checks::drawing(&d))
            .filter(|f| f.kind != Kind::TooDeep)
            .map(|f| f.msg)
            .collect();
        assert!(other.is_empty(), "{}: {other:?}", r.title);
    }
}

/// What the notes tell the user to do: the array's columns are the number of holes, and the first hole's size is that of all.
#[test]
fn a_live_array_changes_the_number_and_the_size_of_the_holes() {
    let mut d = built(&BITS);
    let first = d.loops.iter().position(|l| l.name == "8 mm hole").unwrap();
    let (b, id) = (shapes::bbox(&d.loops[first]).unwrap(), d.loops[first].arr);
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let bigger = shapes::new_circle(c, 5.125, None);
    d.loops[first].pts = bigger.pts;
    let array = d.arrays.iter_mut().find(|a| Some(a.id) == id).unwrap();
    array.cols = 3;
    array.sx = 30.0;
    let row: Vec<_> = bored(&d)
        .into_iter()
        .filter(|(_, dia)| (dia - 10.25).abs() < 0.01)
        .collect();
    assert_eq!(row.len(), 3);
    for x in [c[0], c[0] + 30.0, c[0] + 60.0] {
        assert!(row.iter().any(|(p, _)| (p[0] - x).abs() < 0.01), "{row:?}");
    }
    generate(&d, Units::Metric).unwrap();
}

/// ER collets (DIN 6499): body, length, and the gauge diameter with its distance from the face; the taper is 8° a side from there to the tail.
#[test]
fn collets_rest_on_their_taper() {
    for (name, body, length, gauge, face) in [
        ("ER11", 11.5, 18.0, 11.0, 3.8),
        ("ER16", 17.0, 27.5, 16.0, 6.3),
    ] {
        let (_, g) = rack::holes(&COLLETS)
            .into_iter()
            .find(|(_, g)| g.label == name)
            .unwrap();
        assert_eq!(g.body, body);
        let taper = length - face;
        let to_wall = (gauge - g.hole) / (2.0 * 8f64.to_radians().tan());
        assert!(to_wall > 0.0 && to_wall < taper, "{name} meets the wall");
        // the 60° V-bit's bevel puts the edge it rests on this far under the shelf's face
        let below = taper - to_wall + RIM / 30f64.to_radians().tan();
        assert!(below < HOLE_DEPTH - 1.0, "{name}: tail {below:.1} mm down");
        assert!(length - below > 7.0, "{name} can be picked up");
    }
}

#[test]
fn a_set_that_does_not_fit_is_refused() {
    let crowded = Rack {
        rows: &[rack::Row {
            y: 30.0,
            groups: &[rack::Group {
                label: "25 mm",
                hole: 25.0,
                body: 25.0,
                count: 9,
                sizes: &[],
            }],
        }],
        ..BITS
    };
    let mut d = shapes::blank_project().data;
    assert!(rack::build(&mut d, &crowded).is_err());
    assert!(d.loops.is_empty() && d.ops.is_empty());
}

#[test]
fn the_published_projects_are_up_to_date() {
    for (id, r) in [("bit-holder", BITS), ("collet-holder", COLLETS)] {
        let path = format!(
            "{}/website/gallery/{id}.project.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let file = load_project(&std::fs::read_to_string(path).unwrap())
            .unwrap()
            .data;
        let new = built(&r);
        assert_eq!(file.notes, new.notes);
        assert_eq!(file.arrays, new.arrays);
        assert_eq!(file.loops, new.loops);
        let ops = |d: &ProjectData| -> Vec<_> {
            d.ops
                .iter()
                .map(|o| (o.name.clone(), o.p.kind, o.p.depth))
                .collect()
        };
        assert_eq!(ops(&file), ops(&new), "run the gallery example");
    }
}
