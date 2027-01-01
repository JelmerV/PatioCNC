//! Every edit once more, with boxes, finger joints and fitted sets that it can bring to a sheet of another thickness: there they are made
//! again in the same step. The places are then where they are when the edit is made over sheets that are equally thick and the sheet gets
//! its thickness after that, and the same is said.
use super::drawing::{document, drawing_with, follow, Rng};
use super::{boards, edits, from_env, Edit, Stage};
use patiocnc_core::commands::{groups, sheets};
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, Place, ProjectData, ShapeGroup, Sheet, Stock};
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::{self, places};
use patiocnc_core::sheets::all;
use std::collections::{BTreeMap, BTreeSet};

type P = [f64; 2];

/// As good as the same (mm): the rounding of a shape in a turned group.
const SAME: f64 = 0.003;

type Outline = (ObjectId, Vec<P>);

/// The outlines, by their points in any order (made again, one can begin at another of them), and the places on them.
type Held = (Vec<Outline>, Vec<Vec<P>>);

fn held(d: &ProjectData) -> Held {
    let (mut lines, mut on) = (vec![], vec![]);
    let mut put = |l: &LoopData, tabs: Vec<Place>| {
        let at = |t: &Place| places::point_at(l, t).expect("on the outline").0;
        let mut points = shapes::points(l);
        points.sort_by(|p, q| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])));
        lines.push((l.id, points));
        on.push(l.start.iter().chain(&tabs).map(at).collect());
        on.push(l.start.iter().map(at).collect());
    };
    for l in &d.loops {
        let tabs = d.ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
        put(l, tabs.filter(|t| t.s == l.id).map(|t| t.place).collect());
    }
    for p in &d.parts {
        for l in &p.loops {
            let tabs = p.tabs.iter().filter(|t| t.s == l.id);
            put(l, tabs.map(|t| t.place).collect());
        }
    }
    (lines, on)
}

fn far(a: &[P], b: &[P]) -> f64 {
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    let off = a
        .iter()
        .zip(b)
        .map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]));
    off.fold(0.0, f64::max)
}

fn thick(s: &mut Stage, k: usize, t: f64) {
    let (id, stock) = {
        let on = &all(s.doc.data())[k];
        (
            on.id,
            Stock {
                t,
                ..on.stock.clone()
            },
        )
    };
    sheets::set_stock(&mut s.doc, id, stock).expect("another thickness");
}

/// What was said of tabs and starts.
fn said(s: &mut Stage) -> Vec<String> {
    let note = s.doc.take_follow_note().unwrap_or_default();
    (note.lines().flat_map(|x| x.split_inclusive(". ")))
        .map(|x| x.trim().to_string())
        .filter(|x| x.contains("tab") || x.contains("start"))
        .collect()
}

/// Puts linked outlines on some plates of the sets that lie loose. These hold no places: turned and made again in one step, an
/// outline that is drawn from a plate can put its own elsewhere than two steps do (`KNOWN`).
fn followed(s: &mut Stage) {
    let d = s.doc.data();
    let sets = boards::made_for(d);
    let loose = d.loops.iter().map(|l| l.id);
    let plates: Vec<ObjectId> = loose.filter(|id| sets.contains_key(id)).collect();
    for kind in 0..3 {
        if let Some(id) = s.r.of(&plates).filter(|_| !s.r.chance(3)) {
            follow(&mut s.doc, &mut s.r, id, kind);
        }
    }
}

/// The sets of the drawing, loose or in a group, mostly with something beside them: what is mirrored alone stays where it is.
fn taken(s: &mut Stage) -> Selection {
    let d = s.doc.data();
    let sets = boards::made_for(d);
    let loose: Selection = (d.loops.iter().map(|l| l.id))
        .filter(|id| sets.contains_key(id))
        .collect();
    let mut sel = loose.clone();
    if !loose.is_empty() && s.r.chance(2) {
        // with what is drawn from them
        let of = |g: &&ShapeGroup| {
            let linked = g.linked.as_ref();
            linked.is_some_and(|f| f.sources().any(|id| loose.contains(&id)))
        };
        let drawn: Vec<i64> = d.groups.iter().filter(of).map(|g| g.id).collect();
        let drawn = d
            .loops
            .iter()
            .filter(|l| l.grp.is_some_and(|g| drawn.contains(&g)));
        let all: Selection = loose.iter().copied().chain(drawn.map(|l| l.id)).collect();
        if let Ok(made) = groups::group(&mut s.doc, &all) {
            sel = made.value.selection;
        }
    }
    let d = s.doc.data();
    sel.extend(
        d.instances
            .iter()
            .map(|i| i.id)
            .filter(|_| loose.is_empty()),
    );
    let others = d
        .loops
        .iter()
        .filter(|l| l.grp.is_none() && !sel.contains(&l.id));
    let others: Vec<ObjectId> = others.map(|l| l.id).collect();
    if !s.r.chance(4) {
        sel.extend(s.r.of(&others));
    }
    sel
}

/// A drawing with sets at the edge of the first sheet, now with room for copies on one sheet beside it and one above, all as thick.
fn over_three_sheets(doc: &Document) -> Document {
    let mut d = doc.data().clone();
    let sheet = |x: f64, y: f64, w: f64| Sheet {
        id: ObjectId::NONE,
        x,
        y,
        stock: Stock {
            w,
            ..d.stock.clone()
        },
        clamps: None,
    };
    let above = d.stock.h + 5.0;
    d.sheets = vec![
        sheet(boards::EDGE + 5.0, 0.0, 2000.0),
        sheet(0.0, above, 2290.0),
    ];
    document(d)
}

/// How often an edit made sets for another sheet, and how often the outlines were others, so that there was nothing to compare.
#[derive(Default, Debug)]
struct Ran(usize, usize);

/// One drawing with its sheets equally thick, and with the others `t` mm: none when that changes a set already.
struct Start {
    even: ProjectData,
    other: ProjectData,
    t: f64,
    sets: Selection,
}

fn start(seed: u64) -> Option<Start> {
    let mut r = Rng::new(seed);
    let sizes = [90.0, 76.0, 131.0, 104.0].map(|v| v + 7.0 * (seed % 5) as f64);
    let size = [r.of(&sizes)?, r.of(&sizes)?, r.of(&sizes)? - 30.0];
    let doc = over_three_sheets(&drawing_with(&mut r, 8 * seed + 4, Some(size)));
    let mut s = stage(doc.data(), r, None);
    followed(&mut s);
    let sets = taken(&mut s);
    let t = s.r.of(&[3.0, 5.0, 9.0, 16.0, 20.0])?;
    let even = s.doc.data().clone();
    thick(&mut s, 1, t);
    thick(&mut s, 2, t);
    let other = s.doc.data().clone();
    let same =
        even.loops == other.loops && even.groups == other.groups && even.parts == other.parts;
    same.then_some(Start {
        even,
        other,
        t,
        sets,
    })
}

fn stage(d: &ProjectData, r: Rng, sets: Option<Selection>) -> Stage {
    Stage {
        doc: document(d.clone()),
        r,
        said: false,
        before: d.clone(),
        sets,
    }
}

fn twice(start: &Start, r: &Rng, name: &str, edit: Edit, ran: &mut Ran) -> Option<String> {
    let of = |d| stage(d, r.clone(), Some(start.sets.clone()));
    let (mut want, mut one, t) = (of(&start.even), of(&start.other), start.t);
    want.settled();
    one.settled();
    let was = boards::made_for(one.doc.data());
    let there: BTreeSet<ObjectId> = held(one.doc.data()).0.iter().map(|x| x.0).collect();
    for s in [&mut want, &mut one] {
        edit(s);
        s.doc.end_continuous();
    }
    let before = said(&mut want);
    let new: Vec<f64> = all(one.doc.data()).iter().map(|s| s.stock.t).collect();
    if new.len() != all(want.doc.data()).len() {
        ran.1 += 1;
        return None;
    }
    let mut then = vec![];
    for (k, t) in new.into_iter().enumerate() {
        if all(want.doc.data())[k].stock.t != t {
            thick(&mut want, k, t);
            then.extend(said(&mut want));
        }
    }
    let (now, is) = (said(&mut one), boards::made_for(one.doc.data()));
    let (a, b) = (held(want.doc.data()), held(one.doc.data()));
    let other = |((id, p), (of, q)): (&Outline, &Outline)| id != of || far(p, q) > SAME;
    if a.0.len() != b.0.len() || a.0.iter().zip(&b.0).any(other) {
        ran.1 += 1;
        return None;
    }
    // fingers that the edit cuts into a plate without any, for the thin sheet and then for the other, are made twice, and that is another
    // share of a side than when they are cut once: nothing was moved here, and the judge says where the places are
    if is
        .keys()
        .any(|id| !was.contains_key(id) && there.contains(id))
    {
        ran.1 += 1;
        return None;
    }
    let again = |(id, now): (&ObjectId, &f64)| was.get(id).map_or(*now == t, |was| was != now);
    ran.0 += usize::from(is.iter().any(again));
    let off = a.1.iter().zip(&b.1).map(|(a, b)| far(a, b));
    let off = off.fold(0.0, f64::max);
    if off > SAME {
        return Some(format!("{name}, {t} mm: {off:.3} mm off, {now:?}"));
    }
    (before.is_empty() && then != now).then(|| format!("{name}, {t} mm: {now:?}, not {then:?}"))
}

#[test]
fn an_edit_that_makes_sets_for_another_sheet_keeps_their_places() {
    let (from, seeds) = (from_env("KEPT_PLACES_FROM"), from_env("KEPT_PLACES_SEEDS"));
    let (from, seeds) = (from.unwrap_or(0), seeds.map_or(20, |n| n.div_ceil(10)));
    let mut all: BTreeMap<&str, Ran> = BTreeMap::new();
    let mut wrong = vec![];
    for seed in from..from + seeds {
        let Some(start) = start(seed) else { continue };
        for (k, (name, edit)) in edits().into_iter().enumerate() {
            let r = Rng::new(1000 * seed + k as u64);
            let bad = twice(&start, &r, name, edit, all.entry(name).or_default());
            wrong.extend(bad.map(|b| format!("{seed}: {b}")));
        }
    }
    for (name, Ran(made, other)) in &all {
        println!("{name}: made again {made}, other outlines {other} of {seeds}");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let made: usize = all.values().map(|r| r.0).sum();
    assert!(made as u64 >= seeds, "only {made} edits made a set again");
}
