//! The fillet record: on disk, and along with every move.
use super::*;
use crate::model::ProjectFile;
use crate::shapes::{self, round_corners, CornerKind};
use crate::{load_project, save_project};
use serde_json::{json, Value};

/// A plate with a line, an arc and a cubic, whose corners are rounded with 3 mm.
fn rounded() -> LoopData {
    let plate = Contour::new([0.0, 0.0])
        .line([60.0, 0.0])
        .line([60.0, 40.0])
        .arc([20.0, 40.0], -0.25)
        .cubic([10.0, 44.0], [-5.0, 30.0], [0.0, 0.0])
        .close()
        .expect("closes");
    let mut l = LoopData::default();
    l.set_native(plate, Some(0.002)).expect("valid");
    let (l, done, _) = round_corners(&l, CornerKind::Fillet, 3.0).expect("corners");
    assert_eq!(done, 3);
    l
}

fn file(l: LoopData) -> ProjectFile {
    let mut f = shapes::blank_project();
    f.data.loops.push(l);
    crate::persistence::validate_and_normalize(&mut f.data);
    f
}

fn json_of(f: &ProjectFile) -> Value {
    serde_json::from_str(&save_project(f).expect("saves")).expect("json")
}

/// The outline is what the record makes, with the numbers of the nodes that stayed.
fn holds(l: &LoopData) {
    let f = l.fillet().expect("a fillet");
    let c = l.native().expect("a curve").contour();
    let made = f.built_as(c).expect("what it makes");
    for (k, o) in made.from.iter().enumerate() {
        if o.n == 0 {
            assert_eq!(c.numbers().at(k), f.source().numbers().at(o.node));
        }
    }
}

#[test]
fn a_fillet_is_saved_with_its_outline_and_read_back_the_same() {
    for corners in [None, Some(vec![1, 2])] {
        let mut l = rounded();
        let f = Fillet {
            corners: corners.clone(),
            ..l.fillet().expect("a fillet").clone()
        };
        let numbers: Vec<u32> = (0..4).map(|k| f.source.numbers().at(k)).collect();
        let f = Fillet {
            corners: corners.map(|c| c.iter().map(|&k| numbers[k as usize]).collect()),
            ..f
        };
        l.set_fillet(f).expect("set").expect("corners");
        let f = file(l);
        let text = save_project(&f).expect("saves");
        let back = load_project(&text).expect("loads");
        assert_eq!(back.data.loops, f.data.loops);
        holds(&back.data.loops[0]);
        assert_eq!(save_project(&back).expect("saves"), text);
        // the radius changes after that as it does before
        let again = |f: &ProjectFile| round_corners(&f.data.loops[0], CornerKind::Fillet, 5.0);
        assert_eq!(again(&back), again(&f));
    }
}

#[test]
fn a_record_that_does_not_make_its_outline_is_refused() {
    let good = json_of(&file(rounded()));
    load_project(&good.to_string()).expect("as it was written");
    let wrong = |what: &str, change: &dyn Fn(&mut Value)| {
        let mut j = good.clone();
        change(&mut j["data"]["loops"][0]);
        let read = load_project(&j.to_string());
        assert!(read.is_err(), "{what} is read");
    };
    wrong("another radius", &|l| l["fillet"]["radius"] = json!(3.1));
    wrong("no radius", &|l| l["fillet"]["radius"] = json!(0.0));
    wrong("a radius below zero", &|l| {
        l["fillet"]["radius"] = json!(-3.0)
    });
    wrong("a radius that is a text", &|l| {
        l["fillet"]["radius"] = json!("3")
    });
    wrong("another source", &|l| l["fillet"]["g"][0][1] = json!(61.0));
    wrong("a source that is not closed", &|l| {
        l["fillet"]["g"].as_array_mut().expect("segments").pop();
    });
    wrong("fewer corners", &|l| l["fillet"]["corners"] = json!([1]));
    wrong("no corner", &|l| l["fillet"]["corners"] = json!([]));
    wrong("a corner that is not there", &|l| {
        l["fillet"]["corners"] = json!([9999])
    });
    wrong("other numbers", &|l| l["fillet"]["ids"] = json!([500, 4]));
    wrong("another bound", &|l| l["fillet"]["ce"] = json!(0.5));
    wrong("a key it does not know", &|l| {
        l["fillet"]["depth"] = json!(1.0)
    });
    wrong("another outline", &|l| l["cv"]["g"][0][1] = json!(50.0));
    wrong("a shape of points", &|l| {
        let l = l.as_object_mut().expect("a shape");
        for k in ["cv", "ce", "ids"] {
            l.remove(k);
        }
        l.insert(
            "pts".into(),
            json!([0, 0, 60000, 0, 60000, 40000, 0, 40000]),
        );
    });
    wrong("a primitive as well", &|l| {
        l["pr"] = json!({"kind": "rect", "c": [0.0, 0.0], "size": [60.0, 40.0]});
    });
}

#[test]
fn a_fillet_goes_along_with_every_move() {
    let was = rounded();
    type Move = (&'static str, fn(&mut LoopData), f64);
    let moves: [Move; 5] = [
        ("moved", |l| shapes::translate(l, 1234.567, -89.01), 3.0),
        ("turned", |l| shapes::rotate_about(l, 7.0, 3.0, 33.3), 3.0),
        ("mirrored", |l| shapes::mirror_x(l, 11.0), 3.0),
        (
            "scaled",
            |l| shapes::scale_about(l, 5.0, 5.0, 2.5, 2.5),
            7.5,
        ),
        ("run the other way", |l| drop(l.reverse_native()), 3.0),
    ];
    for (name, change, radius) in moves {
        let mut l = was.clone();
        change(&mut l);
        let f = l.fillet().unwrap_or_else(|| panic!("{name}: no fillet"));
        assert!((f.radius() - radius).abs() < 1e-9, "{name}: {}", f.radius());
        holds(&l);
        let back = load_project(&save_project(&file(l.clone())).expect("saves")).expect(name);
        assert!(back.data.loops[0].fillet().is_some(), "{name}");
        // the radius changed after the move is the move after the change
        let (after, ..) = round_corners(&l, CornerKind::Fillet, radius * 2.0).expect("corners");
        let (mut before, ..) = round_corners(&was, CornerKind::Fillet, 6.0).expect("corners");
        change(&mut before);
        let (a, b) = (after.native().expect("a"), before.native().expect("b"));
        let made = after.fillet().expect("a fillet").built_as(b.contour());
        assert!(
            made.is_some(),
            "{name}: {:?} {:?}",
            a.contour(),
            b.contour()
        );
    }
    // wider than high: its arcs are no arcs any more, and the outline stays
    let mut l = was;
    shapes::scale_about(&mut l, 0.0, 0.0, 2.0, 1.0);
    assert!(l.is_native() && l.fillet().is_none());
}

/// Between two corners a step of the grid apart the arcs are so short that both their ends lie where the outline begins.
#[test]
fn so_does_one_with_arcs_shorter_than_it_is_compared_with() {
    let mut l = LoopData::default();
    let c = Contour::new([15.0006, 37.5001]).line([-55.0, -27.5]);
    let c = c.line([55.0, -37.5]).line([14.9998, 37.4995]);
    let c = c.line([15.0006, 37.5001]);
    (l.set_native(c.close().expect("closes"), None)).expect("valid");
    let (mut l, done, limited) = round_corners(&l, CornerKind::Fillet, 4.0).expect("corners");
    assert_eq!((done, limited), (4, 2));
    for _ in 0..3 {
        l.reverse_native().expect("turned round");
        holds(&l);
        shapes::rotate_about(&mut l, 30.0, 20.0, 33.0);
        holds(&l);
    }
}

#[test]
fn an_edit_of_the_outline_lets_go_of_the_record() {
    let mut l = rounded();
    let c = l.native().expect("a curve").contour().split(0, 0.5);
    l.set_native(c.expect("splits").0, None).expect("valid");
    assert!(l.fillet().is_none());
    let mut l = rounded();
    let was = l.native().expect("a curve").contour().clone();
    assert!(l.drop_fillet() && !l.drop_fillet());
    assert_eq!(l.native().expect("a curve").contour(), &was);
}
