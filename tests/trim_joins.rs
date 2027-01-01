//! What Trim joins (curves everywhere AC3a): a piece, and at the cut only. Every other shape stays what it is.
use patiocnc_core::commands::{self, curves, generate, groups, scripted, trim};
use patiocnc_core::curve::{Contour, Pt};
use patiocnc_core::document::Document;
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::linetext::line_text_loops;
use patiocnc_core::model::{Layer, LoopData, ProjectData, TextSpec};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes;
use patiocnc_core::text::{Align, Flow, TextStyle};
use patiocnc_core::trim::plan_trim;

fn line(a: Pt, b: Pt) -> Contour {
    Contour::new(a).line(b)
}

fn arc(a: Pt, b: Pt, bulge: f64) -> Contour {
    Contour::new(a).arc(b, bulge)
}

/// A drawing of `all`, each with its own name and layer, of which those with `true` are cut by one operation.
fn drawing(all: &[(Contour, bool)]) -> (Document, Vec<ObjectId>) {
    let mut file = shapes::blank_project();
    (file.data.stock.w, file.data.stock.h) = (400.0, 300.0);
    file.data.loops.clear();
    file.data.ops.clear();
    let mut doc = Document::new(file, String::new());
    let add = |(c, _): &(Contour, bool)| curves::add_contour(&mut doc, c.clone()).unwrap().value;
    let ids: Vec<ObjectId> = all.iter().map(add).collect();
    let cut = ids.iter().zip(all).filter(|x| x.1 .1).map(|x| *x.0);
    commands::add_operation(&mut doc, &cut.collect(), OpKind::Online).unwrap();
    scripted::run(&mut doc, None, |d| {
        for (k, l) in d.loops.iter_mut().enumerate() {
            let id = LayerId::from_wire(50 + k as i64);
            (l.name, l.lay) = (format!("shape {k}"), Some(id));
            d.layers.push(Layer {
                id,
                name: format!("layer {k}"),
                color: String::new(),
                hidden: false,
                locked: false,
            });
        }
    })
    .unwrap();
    doc.take_follow_note();
    (doc, ids)
}

/// The loose shapes and those in groups.
fn shapes_of(d: &ProjectData) -> impl Iterator<Item = &LoopData> {
    d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops))
}

fn of(d: &ProjectData, id: ObjectId) -> Option<&LoopData> {
    shapes_of(d).find(|l| l.id == id)
}

fn ends(l: &LoopData) -> [Pt; 2] {
    let c = l.outline().unwrap();
    [c.start, c.end()]
}

/// A click of Trim at `at` on shape `id`, as on the canvas.
fn click(doc: &mut Document, id: ObjectId, at: Pt) {
    let view = trim::in_view(doc).to_vec();
    let t = view.iter().position(|l| l.id == id).unwrap();
    let l = match trim::from_group(doc, id) {
        Some(l) => l.unwrap(),
        None => view[t].clone(),
    };
    let plan = plan_trim(&l, &view, t, at).unwrap();
    trim::trim(doc, id, plan).unwrap();
}

/// Two that meet at an end of the trimmed line, which is not cut there, or at the cut, where the line is cut by something else: they
/// are no business of the trim.
#[test]
fn a_trim_does_not_join_two_other_shapes_to_each_other() {
    let bent = |y: f64| {
        Contour::new([200.0, 200.0])
            .line([170.0, y])
            .line([140.0, 200.0])
    };
    let (a, b) = ([200.0, 200.0], [140.0, 200.0]);
    for (what, two) in [
        ("half circles", vec![arc(a, b, 1.0), arc(a, b, -1.0)]),
        ("arcs", vec![arc(a, b, 0.4), arc(a, [150.0, 260.0], -0.3)]),
        ("lines", vec![line(a, b), line(a, [150.0, 260.0])]),
        ("bent lines", vec![bent(230.0), bent(170.0)]),
        (
            "three",
            vec![line(a, b), line(a, [150.0, 260.0]), line([150.0, 90.0], a)],
        ),
    ] {
        for polyline in [false, true] {
            for (trimmed_too, grouped) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                for at in [[290.0, 200.0], [210.0, 200.0]] {
                    let mut all = vec![(line([200.0, 200.0], [300.0, 200.0]), trimmed_too)];
                    all.extend(two.iter().map(|c| (c.clone(), true)));
                    all.push((line([250.0, 170.0], [250.0, 230.0]), false));
                    let (mut doc, ids) = drawing(&all);
                    if polyline {
                        scripted::run(&mut doc, None, |d| {
                            d.loops.iter_mut().for_each(LoopData::drop_native);
                        })
                        .unwrap();
                    }
                    if grouped {
                        groups::group(&mut doc, &ids.iter().copied().collect()).unwrap();
                    }
                    doc.take_follow_note();
                    let was = doc.data().clone();
                    click(&mut doc, ids[0], at);
                    let what = format!("{what}, {polyline} {trimmed_too} {grouped} {at:?}");
                    assert_eq!(shapes_of(doc.data()).count(), all.len(), "{what}");
                    for id in &ids[1..] {
                        assert_eq!(of(doc.data(), *id), of(&was, *id), "{what}");
                    }
                    assert!(doc.take_follow_note().is_none(), "{what}");
                }
            }
        }
    }
}

fn near(a: Pt, b: Pt) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
}

/// Trims `all`, all cut alike: the click at `at` on the one listed at `own`. What each of them is now.
fn trimmed(all: &[Contour], own: usize, at: Pt) -> (Document, Vec<Option<LoopData>>, usize) {
    let all: Vec<_> = all.iter().map(|c| (c.clone(), true)).collect();
    let (mut doc, ids) = drawing(&all);
    let was = doc.data().clone();
    click(&mut doc, ids[own], at);
    let changed = ids.iter().map(|id| of(doc.data(), *id).cloned()).collect();
    let untouched = ids
        .iter()
        .filter(|id| of(doc.data(), **id) == of(&was, **id));
    let untouched = untouched.count();
    (doc, changed, untouched)
}

/// The path goes on with what ends at the cut, not with what that ends on, and is the shape that is listed first.
#[test]
fn a_piece_joins_what_ends_at_the_cut_and_goes_no_further() {
    let own = line([0.0, 50.0], [100.0, 50.0]);
    let side = line([40.0, 90.0], [40.0, 50.0]);
    let on = line([40.0, 90.0], [90.0, 120.0]);
    let (doc, now, same) = trimmed(&[own.clone(), side.clone(), on.clone()], 0, [10.0, 50.0]);
    assert_eq!((doc.data().loops.len(), same), (2, 1));
    let l = now[0].as_ref().unwrap();
    // (it runs the way the line did)
    assert!(near(ends(l)[0], [40.0, 90.0]) && near(ends(l)[1], [100.0, 50.0]));
    assert_eq!((l.name.as_str(), now[1].is_none()), ("shape 0", true));
    assert!(doc.selection().contains(&l.id));
    // the other way round in the list
    let (doc, now, same) = trimmed(&[side, on, own], 2, [10.0, 50.0]);
    assert_eq!((doc.data().loops.len(), same), (2, 1));
    let l = now[0].as_ref().unwrap();
    assert!(near(ends(l)[0], [40.0, 90.0]) && near(ends(l)[1], [100.0, 50.0]));
    assert_eq!((l.name.as_str(), now[2].is_none()), ("shape 0", true));
    assert!(doc.selection().contains(&l.id));
}

/// Of more that end at the cut, the first goes on with the piece, and the others stay what they are.
#[test]
fn of_three_that_meet_at_the_cut_one_joins_the_piece() {
    let all = [
        line([0.0, 50.0], [100.0, 50.0]),
        arc([40.0, 50.0], [40.0, 90.0], 0.5),
        line([10.0, 90.0], [40.0, 50.0]),
        line([40.0, 50.0], [70.0, 90.0]),
    ];
    let (doc, now, same) = trimmed(&all, 0, [10.0, 50.0]);
    assert_eq!((doc.data().loops.len(), same), (3, 2));
    assert!(now[1].is_none() && now[2].is_some() && now[3].is_some());
}

#[test]
fn a_path_that_comes_round_is_closed_and_one_that_was_open_stays_apart() {
    let closed = |d: &ProjectData| d.loops.iter().filter(|l| l.closed()).count();
    // the other end of what joins is on the end of the line that was not cut
    let bow = arc([40.0, 50.0], [100.0, 50.0], 0.8);
    let (doc, ..) = trimmed(&[line([0.0, 50.0], [100.0, 50.0]), bow], 0, [10.0, 50.0]);
    assert_eq!((doc.data().loops.len(), closed(doc.data())), (1, 1));
    // one at each end of what stays of a circle, and they end on each other
    let c = Contour::circle_of([60.0, 60.0], 30.0).unwrap();
    let all = [
        line([30.0, 60.0], [20.0, 10.0]).line([60.0, 0.0]),
        c,
        line([60.0, 0.0], [100.0, 10.0]).line([90.0, 60.0]),
    ];
    let (doc, now, _) = trimmed(&all, 1, [60.0, 30.0]);
    assert_eq!((doc.data().loops.len(), closed(doc.data())), (1, 1));
    assert_eq!(now[0].as_ref().unwrap().name, "shape 0");
    // a ring that was open where its ends meet: nothing was cut there
    let ring = arc([90.0, 60.0], [30.0, 60.0], 1.0).arc([90.0, 60.0], 1.0);
    let all = [
        ring,
        line([50.0, 80.0], [50.0, 100.0]),
        line([70.0, 80.0], [70.0, 100.0]),
    ];
    let (doc, _, same) = trimmed(&all, 0, [60.0, 90.0]);
    assert_eq!(
        (doc.data().loops.len(), closed(doc.data()), same),
        (4, 0, 2)
    );
}

/// The two pieces that are left when a loop goes are one path again, also where another shape ends.
#[test]
fn what_a_loop_was_in_goes_on_as_one_path() {
    let own = Contour::new([0.0, 50.0])
        .line([80.0, 50.0])
        .line([80.0, 90.0])
        .line([50.0, 90.0])
        .line([50.0, 0.0]);
    let all = [line([50.0, 50.0], [20.0, 20.0]), own];
    let (doc, now, same) = trimmed(&all, 1, [80.0, 70.0]);
    assert_eq!((doc.data().loops.len(), same), (2, 1));
    let l = now[1].as_ref().unwrap();
    assert!(near(ends(l)[0], [0.0, 50.0]) && near(ends(l)[1], [50.0, 0.0]));
}

fn text(content: &str) -> TextSpec {
    TextSpec {
        content: content.into(),
        font: "futural".into(),
        size: 20.0,
        spacing: 0.0,
        word_spacing: 0.0,
        kerning: false,
        align: Align::Left,
        flow: Flow::Straight,
        radius: 0.0,
        arc_deg: 90.0,
        arc_in: false,
        fit_width: 0.0,
        shadow: [0.0; 2],
        path: vec![],
        outside: false,
        path_src: None,
    }
}

/// A letter is made from its text: one of a single stroke that ends at the cut stays what it is, and the text a text.
#[test]
fn a_letter_at_the_cut_stays_one_of_its_text() {
    let own = line([0.0, 50.0], [200.0, 50.0]);
    let (mut doc, ids) = drawing(&[(own, true)]);
    let style = TextStyle::plain(20.0, 0.0, Align::Left);
    let letters = line_text_loops("futural", "l", style, [100.0, 50.0], None).unwrap();
    let spec = text("l");
    generate::place_text(&mut doc, letters, spec, "Text: l".into(), None, None).unwrap();
    scripted::run(&mut doc, None, |d| {
        let ops = d.loops[0].ops.clone();
        d.loops.iter_mut().for_each(|l| l.ops = ops.clone());
    })
    .unwrap();
    doc.take_follow_note();
    let was = doc.data().clone();
    assert_eq!(was.loops.len(), 2);
    let letter = was.loops[1].clone();
    let foot = ends(&letter)
        .into_iter()
        .find(|p| (p[1] - 50.0).abs() < 0.01);
    let foot = foot.expect("it stands on the line");
    click(&mut doc, ids[0], [10.0, 50.0]);
    assert!(near(ends(&doc.data().loops[0])[0], foot));
    assert_eq!(of(doc.data(), letter.id), Some(&letter));
    assert_eq!(doc.data().groups, was.groups);
    assert!(doc.take_follow_note().is_none());
}
