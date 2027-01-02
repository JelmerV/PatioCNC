//! Fillet, Chamfer and Dogbone on an outline that passes one place more than once (curves everywhere AC3b): loops, figures of eight, a
//! path along itself, pinched outlines and nodes on one spot. What was cut of each edge is known, so every tab and the start stay on
//! their own edge, in their order, and none is looked for by where it lies.
use patiocnc_core::commands::{self, curves, linked, modify, scripted, tools::commit};
use patiocnc_core::curve::{Contour, Pt};
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Place, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, places};
use patiocnc_core::tools::{corners, ShapeTool, ToolContext};

/// How far (mm) a tab is at most from where it was: outlines are drawn with points within 0.005 mm of the curve.
pub(crate) const DERIVED: f64 = 0.012;
/// And where an area made the relief of a corner that it was on: an arc of a few lines.
const ROUND: f64 = 0.1;

pub(crate) fn far(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A place on a contour: the segment, and its parameter there.
type At = (usize, f64);

fn path(p: &[Pt]) -> Contour {
    p[1..].iter().fold(Contour::new(p[0]), |c, q| c.line(*q))
}

/// The outlines, and whether they are lines only.
fn outlines() -> Vec<(&'static str, Contour, bool)> {
    let close = |c: Contour| c.close().expect("closed");
    let begin = || path(&[[0.0, 0.0], [40.0, 0.0]]);
    let end = |c: Contour| c.line([110.0, -40.0]).line([0.0, -40.0]).line([0.0, 0.0]);
    let looped = || begin().cubic([130.0, 70.0], [-20.0, 70.0], [70.0, 0.0]);
    let round = || begin().cubic([90.0, 60.0], [-10.0, 60.0], [40.0, 0.0]);
    let eight = || {
        begin()
            .cubic([60.0, 60.0], [80.0, -60.0], [110.0, 0.0])
            .line([110.0, 40.0])
            .cubic([80.0, 60.0], [60.0, -90.0], [40.0, -40.0])
            .line([0.0, -40.0])
    };
    // two cubics that are nothing but the eight
    let knot = || {
        Contour::new([0.0, 0.0])
            .cubic([20.0, 60.0], [60.0, -60.0], [80.0, 0.0])
            .cubic([60.0, 60.0], [20.0, -60.0], [0.0, 0.0])
    };
    let waves = || {
        begin()
            .cubic([60.0, 60.0], [80.0, -60.0], [110.0, 0.0])
            .line([110.0, 40.0])
            .cubic([80.0, -60.0], [60.0, 90.0], [0.0, 40.0])
    };
    let along = [
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 50.0],
        [30.0, 50.0],
        [30.0, 0.0],
        [130.0, 0.0],
        [130.0, -40.0],
        [0.0, -40.0],
        [0.0, 0.0],
    ];
    let back = [
        [0.0, 0.0],
        [50.0, 0.0],
        [50.0, 40.0],
        [80.0, 40.0],
        [80.0, 0.0],
        [20.0, 0.0],
        [20.0, -40.0],
        [0.0, -40.0],
        [0.0, 0.0],
    ];
    let crossed = [
        [0.0, 0.0],
        [60.0, 40.0],
        [60.0, 0.0],
        [0.0, 40.0],
        [0.0, 0.0],
    ];
    let pinched = [
        [0.0, 0.0],
        [50.0, 30.0],
        [100.0, 0.0],
        [100.0, 80.0],
        [50.0, 30.0],
        [0.0, 80.0],
        [0.0, 0.0],
    ];
    // two walls that come within 0.002 mm of each other, without a corner
    let hair = Contour::new([0.0, 0.0])
        .line([30.0, 0.0])
        .cubic([50.0, 0.0], [50.0, 20.0], [50.0, 40.0])
        .cubic([50.002, 20.0], [50.002, 0.0], [70.0, 0.0])
        .line([100.0, 0.0])
        .line([100.0, 80.0])
        .line([0.0, 80.0])
        .line([0.0, 0.0]);
    vec![
        ("loop, open", looped().line([110.0, 0.0]), false),
        ("loop", close(end(looped())), false),
        ("one spot, open", round().line([110.0, 0.0]), false),
        ("one spot", close(end(round())), false),
        ("eight, open", eight(), false),
        ("eight", close(eight().line([0.0, 0.0])), false),
        ("eight of two", close(knot()), false),
        ("waves, open", waves(), false),
        ("waves", close(waves().line([0.0, 0.0])), false),
        ("eight of lines", close(path(&crossed)), true),
        ("along itself, open", path(&along[..8]), true),
        ("along itself", close(path(&along)), true),
        ("back over itself, open", path(&back[..8]), true),
        ("back over itself", close(path(&back)), true),
        ("pinched", close(path(&pinched)), true),
        ("hair", close(hair), false),
    ]
}

/// How much (mm) of its segment is before `at`, and how long that is.
fn before(c: &Contour, (seg, t): At) -> [f64; 2] {
    const STEPS: usize = 20_000;
    let p = |k: usize| c.eval(seg, k as f64 / STEPS as f64).expect("there");
    let (mut before, mut all) = (0.0, 0.0);
    for k in 1..=STEPS {
        let by = far(p(k - 1), p(k));
        all += by;
        before += if k as f64 <= t * STEPS as f64 {
            by
        } else {
            0.0
        };
    }
    [before, all]
}

/// `c` cut by two operations, with a tab of either at each of `tabs`, and the start at the second of them when it is closed.
fn document(c: &Contour, tabs: &[At], polyline: bool) -> (Document, ObjectId) {
    let mut file = shapes::blank_project();
    (file.data.stock.w, file.data.stock.h) = (400.0, 300.0);
    file.data.loops.clear();
    file.data.ops.clear();
    let mut doc = Document::new(file, String::new());
    let id = (curves::add_contour(&mut doc, c.clone()))
        .expect("added")
        .value;
    let sel = [id].into();
    for kind in [OpKind::Online, OpKind::Outside] {
        commands::add_operation(&mut doc, &sel, kind).expect("an operation");
    }
    if polyline {
        curves::convert_to_polylines(&mut doc, &sel).expect("a polyline");
    }
    mark(&mut doc, id, c, tabs);
    (doc, id)
}

fn mark(doc: &mut Document, id: ObjectId, c: &Contour, tabs: &[At]) {
    scripted::run(doc, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        let place = |at: &At| {
            let [before, all] = before(c, *at);
            Place::new(l.numbers().at(at.0), before / all)
        };
        let all: Vec<Place> = tabs.iter().map(place).collect();
        l.start = l.closed().then(|| all[1]);
        for o in &mut d.ops {
            o.p.tabs = true;
            let tabs = all.iter().map(|place| TabPt {
                s: id,
                place: *place,
            });
            o.p.tab_pts.get_or_insert_default().extend(tabs);
        }
    })
    .expect("marked");
    doc.take_follow_note();
}

/// A tab as it lies: where, which way the outline goes there, and how far along it is, in nodes.
type Seen = (Pt, Pt, f64);
/// The tabs of each operation, and the start.
type Tabs = (Vec<Vec<Seen>>, Option<Seen>);

fn seen(doc: &Document) -> Tabs {
    let x = patiocnc_core::expand::cutting(doc.data());
    let one = |l: &LoopData, place: &Place| {
        let (p, way) = places::point_at(l, place).expect("on it");
        let count = l
            .native()
            .map_or(l.pts.count(), |n| n.contour().node_count());
        let node = l.numbers().find(place.node, count).expect("a node");
        (p, way, node as f64 + place.at)
    };
    let of = |s: ObjectId| x.loops.iter().find(|l| l.id == s).expect("its shape");
    let tabs = (x.ops.iter())
        .map(|o| (o.p.tab_pts.iter().flatten()).map(|t| one(of(t.s), &t.place)))
        .map(Iterator::collect)
        .collect();
    let start = x.loops.iter().find_map(|l| Some(one(l, l.start.as_ref()?)));
    (tabs, start)
}

/// Whether the tool had anything to do.
pub(crate) fn corner(doc: &mut Document, how: &'static str, size: f64, around: bool) -> bool {
    let mut v = Values::defaults(corners::DESCRIPTOR.fields);
    let key = match how {
        corners::FILLET => corners::RADIUS,
        corners::CHAMFER => corners::DISTANCE,
        _ => corners::DIAMETER,
    };
    let cut = if around {
        corners::AROUND
    } else {
        corners::INSIDE
    };
    for (k, x) in [
        (corners::CORNER, FieldValue::Choice(how)),
        (corners::CUTTER, FieldValue::Choice(corners::FROM_SIZE)),
        (corners::CUT, FieldValue::Choice(cut)),
        (key, FieldValue::Length(size)),
    ] {
        v.set(k, x, &FieldContext::default()).expect("a value");
    }
    // (a wide corner that was bevelled has none left)
    let Ok(p) = corners::CORNERS_TOOL.plan(&ToolContext::of(doc), &v) else {
        return false;
    };
    commit(doc, &p).expect("applies");
    true
}

/// Whether the places `all` are in order along one outline, whichever way it goes round and wherever it begins.
fn in_order(all: &[f64]) -> bool {
    let n = all.len();
    let falls = |v: &[f64]| (0..n).filter(|&k| v[(k + 1) % n] < v[k] - 1e-9).count() <= 1;
    let back: Vec<f64> = all.iter().rev().copied().collect();
    falls(all) || falls(&back)
}

/// What is wrong with the tabs `now` that were `was`, of which `stays` says which are on a part that was not cut.
fn faults(what: &str, was: &[Seen], now: &[Seen], stays: &[bool], out: &mut Vec<String>) {
    if now.len() != was.len() {
        out.push(format!("{what}: {} tabs of {}", now.len(), was.len()));
        return;
    }
    if !in_order(&now.iter().map(|x| x.2).collect::<Vec<_>>()) {
        out.push(format!("{what}: not in order"));
    }
    for (k, (a, b)) in was.iter().zip(now).enumerate() {
        let (p, q) = (a.1, b.1);
        let turn = (p[0] * q[0] + p[1] * q[1]) / (p[0].hypot(p[1]) * q[0].hypot(q[1]));
        if stays[k] && (far(a.0, b.0) > DERIVED || turn < 0.9) {
            out.push(format!("{what}: tab {k} from {:.3?} to {:.3?}", a.0, b.0));
        }
    }
}

/// What is wrong after the area made polylines of an outline that meets itself: it says nothing of the edges, so each tab is on what
/// lies where it was, and what is said of the others is true.
fn joined(
    what: &str,
    (was, now): (&Tabs, &Tabs),
    made: &[LoopData],
    said: &Option<String>,
    out: &mut Vec<String>,
) {
    let (mut gone, mut off) = (0, 0);
    for (was, now) in was.0.iter().zip(&now.0) {
        for (k, a) in was.iter().enumerate() {
            let there = made.iter().any(|l| shapes::dist_to_loop(l, a.0) <= ROUND);
            off += usize::from(!there);
            if there != now.iter().any(|b| far(a.0, b.0) <= 2.0 * ROUND) {
                out.push(format!(
                    "{what}: tab {k} of {:.3?}, which is there: {there}",
                    a.0
                ));
            }
        }
        gone += was.len() - now.len();
    }
    let said = said.as_deref().unwrap_or_default();
    // how many holding tabs the sentence with these words is about
    let count = |words: &str| {
        let about = |s: &&str| s.contains("holding tab") && s.contains(words);
        let number = |s: &str| s.split_whitespace().next()?.parse::<usize>().ok();
        said.split('.').find(about).and_then(number).unwrap_or(0)
    };
    let (moved, went) = (count("moved along"), count("went with"));
    // every tab whose part is gone is one that moved or went, and the others that are not there came on another tab
    if moved + went != off || went > gone || (went < gone) != said.contains("became one") {
        out.push(format!("{what}: {off} off, {gone} gone, {said}"));
    }
    if was.1.is_some() && now.1.is_none() && !said.contains("start") {
        out.push(format!("{what}: no start, {said}"));
    }
}

/// Every step of `how` on a new drawing, loose and in a group that is turned and mirrored.
fn try_all(how: &[(&'static str, f64, bool)], out: &mut Vec<String>) {
    for (name, c, lines) in outlines() {
        let segs = c.segs.len();
        let tabs: Vec<At> = (0..segs)
            .flat_map(|k| [0.12, 0.31, 0.5, 0.69, 0.88].map(|t| (k, t)))
            .collect();
        // (a corner takes less than 14 mm of a side here)
        let stays = |at: &At| {
            let [s, long] = before(&c, *at);
            s.min(long - s) > 14.0
        };
        let stays: Vec<bool> = tabs.iter().map(stays).collect();
        for (polyline, grouped) in [(false, false), (false, true), (true, false), (true, true)] {
            if polyline && !lines {
                continue;
            }
            let (mut doc, id) = document(&c, &tabs, polyline);
            if grouped {
                let made = commands::parts::make_part(&mut doc, &[id].into()).expect("a group");
                let made = made.value.into_iter().collect();
                modify::mirror(&mut doc, &made, true).expect("mirrored");
                modify::rotate(&mut doc, &made, [30.0, 20.0], 33.0).expect("turned");
                doc.set_selection(made);
            }
            doc.take_follow_note();
            let was = seen(&doc);
            for (tool, size, around) in how {
                if *tool == corners::DOGBONE && !c.closed {
                    continue;
                }
                if !grouped {
                    doc.set_selection([id].into());
                }
                if !corner(&mut doc, tool, *size, *around) {
                    break;
                }
                let what =
                    format!("{name}, polyline {polyline}, group {grouped}, {tool} {size} {around}");
                let said = doc.take_follow_note();
                let now = seen(&doc);
                let x = patiocnc_core::expand::cutting(doc.data());
                if *tool == corners::DOGBONE && !x.loops.iter().all(LoopData::is_native) {
                    joined(&what, (&was, &now), &x.loops, &said, out);
                    continue;
                }
                if said.is_some() {
                    out.push(format!("{what}: {said:?}"));
                }
                for (was, now) in was.0.iter().zip(&now.0) {
                    faults(&what, was, now, &stays, out);
                }
                match (was.1, now.1) {
                    (None, None) => {}
                    (Some(a), Some(b)) => {
                        faults(&format!("{what}, start"), &[a], &[b], &stays[1..2], out)
                    }
                    other => out.push(format!("{what}: start {other:?}")),
                }
            }
        }
    }
}

fn no_faults(how: &[&[(&'static str, f64, bool)]]) {
    let mut out = vec![];
    how.iter().for_each(|how| try_all(how, &mut out));
    assert!(out.is_empty(), "{} faults:\n{}", out.len(), out.join("\n"));
}

#[test]
fn rounded_corners_keep_what_is_on_each_pass() {
    no_faults(&[&[
        (corners::FILLET, 2.0, false),
        (corners::FILLET, 3.0, false),
        (corners::FILLET, 1.0, false),
    ]]);
}

#[test]
fn bevelled_corners_keep_what_is_on_each_pass() {
    no_faults(&[
        &[(corners::CHAMFER, 3.0, false)],
        // on rounded corners there is nothing to bevel, but on bevelled ones there is to round
        &[
            (corners::CHAMFER, 5.0, false),
            (corners::FILLET, 1.0, false),
        ],
    ]);
}

#[test]
fn dogbones_keep_what_is_on_each_pass() {
    no_faults(&[
        &[(corners::DOGBONE, 3.0, false)],
        &[(corners::DOGBONE, 3.0, true)],
    ]);
}

/// The outline a linked fillet makes: with another radius, and when its source gets a node more, each time made again.
#[test]
fn a_linked_fillet_made_again_keeps_what_is_on_each_pass() {
    let mut out = vec![];
    for (name, c, _) in outlines().into_iter().filter(|x| x.1.closed) {
        let (mut doc, id) = document(&c, &[(0, 0.5), (0, 0.6)], false);
        let feature = |radius_mm| Feature::Fillet {
            source: id,
            radius_mm,
            corners: None,
        };
        let made = linked::put(&mut doc, None, feature(2.0), None)
            .expect("put")
            .value;
        let made = *(made.expect("made").first()).expect("one outline");
        scripted::run(&mut doc, None, |d| {
            let ops: Vec<_> = d.ops.iter().map(|o| o.id).collect();
            d.ops.iter_mut().for_each(|o| o.p.tab_pts = None);
            for l in &mut d.loops {
                (l.start, l.ops) = (None, if l.id == made { ops.clone() } else { vec![] });
            }
        })
        .expect("its operations");
        let l = doc
            .data()
            .loops
            .iter()
            .find(|l| l.id == made)
            .expect("there");
        let result = l.native().expect("a curve").contour().clone();
        let tabs: Vec<At> = (0..result.segs.len())
            .flat_map(|k| [0.12, 0.31, 0.5, 0.69, 0.88].map(|t| (k, t)))
            .collect();
        mark(&mut doc, made, &result, &tabs);
        let was = seen(&doc);
        let group = doc
            .data()
            .loops
            .iter()
            .find(|l| l.id == made)
            .and_then(|l| l.grp);
        let nothing = vec![false; tabs.len()];
        for step in 0..4 {
            let what = format!("{name}, linked, step {step}");
            match step {
                0 => drop(linked::put(&mut doc, group, feature(4.0), None).expect("put")),
                1 => drop(linked::put(&mut doc, group, feature(2.0), None).expect("put")),
                2 => {
                    let more = curves::contour_of(&doc, id).expect("a curve");
                    let more = more.split(0, 0.5).expect("a node more").0;
                    curves::set_contour(&mut doc, id, more, false).expect("set");
                }
                _ => {
                    let sel = [id].into();
                    commands::translate_selection(&mut doc, &sel, 3.0, 4.0).expect("moved");
                }
            }
            if let Some(said) = doc.take_follow_note() {
                out.push(format!("{what}: {said}"));
            }
            let now = seen(&doc);
            for (was, now) in was.0.iter().zip(&now.0) {
                // with the radius it had, every tab is where it was
                let stays = if step == 1 || step == 2 {
                    vec![true; tabs.len()]
                } else {
                    nothing.clone()
                };
                faults(&what, was, now, &stays, &mut out);
            }
        }
    }
    assert!(out.is_empty(), "{} faults:\n{}", out.len(), out.join("\n"));
}
