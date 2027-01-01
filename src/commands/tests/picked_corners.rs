//! A linked fillet keeps the corners it was picked on by point number. Whatever is done to its source, it rounds those corners, or
//! it says that it cannot tell them any more; it never rounds another one. What is compared is places on the drawing, for a polyline
//! and for the curves that list a mirrored outline otherwise.
use super::*;
use crate::commands::{curves, drawing, groups, linked, modify, parts as sessions};
use crate::curve::primitive::PrimitiveValue as Value;
use crate::curve::{Contour, JoinEnds, Pt, SegKind};
use crate::shapes::linked::{check_cutting, Feature};
use crate::shapes::Drawing;
use std::collections::BTreeSet;

const RECT: [Pt; 4] = [[20.0, 20.0], [80.0, 20.0], [80.0, 60.0], [20.0, 60.0]];
/// Every angle and side another one, and a corner that goes in.
const ODD: [Pt; 6] = [
    [20.0, 20.0],
    [75.0, 26.0],
    [90.0, 70.0],
    [60.0, 52.0],
    [44.0, 81.0],
    [12.0, 57.0],
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Polyline,
    Curve,
    /// The rectangle of the Rectangle tool.
    Drawn,
}

/// A drawing with one outline and a linked fillet of 3 mm on the corner at `pick`.
struct Rig {
    d: Document,
    pick: Pt,
    /// What the group commands said.
    notices: Vec<String>,
}

impl Rig {
    fn new(kind: Kind, at: &[Pt], corner: usize) -> Self {
        let mut d = doc();
        let id = match kind {
            Kind::Polyline => {
                let l = shapes::new_poly(at, true, None).expect("an outline");
                modify::add_shape(&mut d, l).expect("adds").value
            }
            Kind::Curve => {
                let c = at[1..].iter().fold(Contour::new(at[0]), |c, p| c.line(*p));
                let c = c.line(at[0]).close().expect("closes");
                curves::add_contour(&mut d, c).expect("adds").value
            }
            Kind::Drawn => {
                let (a, b) = (at[0], at[2]);
                let radius = 0.0;
                curves::add_drawn(&mut d, &Drawing::Rect { a, b, radius })
                    .expect("adds")
                    .value
            }
        };
        let mut r = Rig {
            d,
            pick: at[corner],
            notices: vec![],
        };
        r.link(id);
        r
    }

    fn link(&mut self, source: ObjectId) {
        let l = super::curve_nodes::shape(&self.d, source);
        let at = points(l);
        let k = at.iter().position(|p| near(*p, self.pick)).expect("there");
        let f = Feature::Fillet {
            source,
            radius_mm: 3.0,
            corners: Some(BTreeSet::from([l.numbers().at(k)])),
        };
        let made = linked::put(&mut self.d, None, f, None).expect("puts");
        let made = made.value.expect("a result");
        // cut, so that one that is out of date is refused
        edit_shapes(&mut self.d, None, &made, false, |l| l.ops = vec![op1()]).expect("cut");
    }

    /// The source of the fillet and the group of its result, when it is linked.
    fn feature(&self) -> Option<(ObjectId, i64)> {
        let mut found = (self.d.data().groups.iter()).filter_map(|g| match &g.linked {
            Some(Feature::Fillet { source, .. }) => Some((*source, g.id)),
            _ => None,
        });
        found.next()
    }

    fn source(&self) -> ObjectId {
        self.feature().expect("linked").0
    }

    fn sel(&self) -> Selection {
        Selection::from([self.source()])
    }

    /// The source and the result.
    fn both(&self) -> Selection {
        let (source, group) = self.feature().expect("linked");
        let own = |l: &&LoopData| l.id == source || l.grp == Some(group);
        let d = self.d.data();
        d.loops.iter().filter(own).map(|l| l.id).collect()
    }

    fn box_of(&self, sel: &Selection) -> [f64; 4] {
        crate::parts::selection_bbox(self.d.data(), sel).expect("a box")
    }

    /// Why nothing is rounded, or that the corner at `pick` is, and no other.
    fn look(&self, said: &str) -> Result<(), String> {
        let (source, group) = self.feature().ok_or("unlinked")?;
        check_cutting(self.d.data())?;
        let d = self.d.data();
        let mut made = d.loops.iter().filter(|l| l.grp == Some(group));
        let made = points(made.next().expect("a result"));
        let l = d.loops.iter().find(|l| l.id == source).expect("a source");
        let there = |p: Pt, all: &[Pt]| all.iter().any(|q| near(p, *q));
        let mut seen = false;
        for p in points(l) {
            let picked = near(p, self.pick);
            seen |= picked;
            // a node put on an edge right beside it goes with the corner
            if !picked && (p[0] - self.pick[0]).hypot(p[1] - self.pick[1]) < 5.0 {
                continue;
            }
            assert_eq!(there(p, &made), !picked, "{said}: the corner at {p:?}");
        }
        assert!(seen, "{said}: no corner at {:?}", self.pick);
        Ok(())
    }

    fn holds(&self, said: &str) {
        if let Err(e) = self.look(said) {
            panic!("{said}: {e}");
        }
    }

    fn contour(&self) -> Option<Contour> {
        curves::contour_of(&self.d, self.source()).cloned()
    }

    fn set(&mut self, c: Contour) {
        let id = self.source();
        curves::set_contour(&mut self.d, id, c, false).expect("sets");
    }

    /// Mirrors `sel` about its centre, and the place of the corner with it.
    fn mirror(&mut self, sel: &Selection, left_right: bool) {
        let b = self.box_of(sel);
        modify::mirror(&mut self.d, sel, left_right).expect("mirrors");
        let k = usize::from(!left_right);
        self.pick[k] = b[k] + b[k + 2] - self.pick[k];
    }

    fn turn(&mut self, sel: &Selection, deg: f64) {
        let c = [50.0, 40.0];
        modify::rotate(&mut self.d, sel, c, deg).expect("turns");
        let (sin, cos) = deg.to_radians().sin_cos();
        let [x, y] = [self.pick[0] - c[0], self.pick[1] - c[1]];
        self.pick = [c[0] + x * cos - y * sin, c[1] + x * sin + y * cos];
    }

    fn group(&mut self) -> Selection {
        let both = self.both();
        assert!(groups::group(&mut self.d, &both).is_ok());
        self.d.selection().clone()
    }

    fn ungroup(&mut self, sel: &Selection) {
        match groups::ungroup(&mut self.d, sel) {
            Ok(o) => self.notices.extend(o.value.notices),
            Err(e) => panic!("{e}"),
        }
    }
}

fn near(p: Pt, q: Pt) -> bool {
    (p[0] - q[0]).hypot(p[1] - q[1]) < 0.02
}

/// The nodes: a side that is cut off somewhere else is drawn with other points.
fn points(l: &LoopData) -> Vec<Pt> {
    let mm = |p: [i64; 2]| p.map(|v| v as f64 / shapes::S);
    l.nodes().into_iter().map(mm).collect()
}

fn value(r: &mut Rig, v: Value) {
    let sel = r.sel();
    curves::set_primitive_value(&mut r.d, &sel, v, false).expect("sets");
}

type Edit = fn(&mut Rig);

/// What moves, turns or lists the outline otherwise and keeps every corner.
const KEEP: [(&str, Edit); 17] = [
    ("mirror left to right", |r| {
        let sel = r.sel();
        r.mirror(&sel, true);
    }),
    ("mirror top to bottom", |r| {
        let sel = r.sel();
        r.mirror(&sel, false);
    }),
    ("mirror with its result", |r| {
        let sel = r.both();
        r.mirror(&sel, true);
    }),
    ("reverse", |r| {
        let sel = r.sel();
        let _ = curves::reverse_curves(&mut r.d, &sel);
    }),
    ("turn 90", |r| {
        let sel = r.sel();
        r.turn(&sel, 90.0);
    }),
    ("turn 30", |r| {
        let sel = r.both();
        r.turn(&sel, 30.0);
    }),
    ("to curve", |r| {
        let sel = r.sel();
        let _ = curves::convert_to_curves(&mut r.d, &sel, None);
    }),
    ("to path", |r| {
        let sel = r.sel();
        let _ = curves::convert_to_paths(&mut r.d, &sel);
    }),
    ("to polyline", |r| {
        let sel = r.sel();
        let _ = curves::convert_to_polylines(&mut r.d, &sel);
    }),
    ("group and ungroup", |r| {
        let g = r.group();
        r.ungroup(&g);
    }),
    ("group, mirror, ungroup", |r| {
        let g = r.group();
        r.mirror(&g, true);
        r.ungroup(&g);
    }),
    ("linked copy, mirrored and ungrouped", |r| {
        let g = r.group();
        let copy = groups_copy(r, &g);
        r.mirror(&copy, false);
        crate::commands::delete_selection(&mut r.d, &g).expect("deletes");
        r.ungroup(&copy);
    }),
    (
        "group, mirror, mirror and reverse while open, ungroup",
        |r| {
            let g = r.group();
            r.mirror(&g, true);
            opened(r, &g, |r| {
                let sel = r.sel();
                r.mirror(&sel, false);
                let _ = curves::reverse_curves(&mut r.d, &sel);
            });
            r.ungroup(&g);
        },
    ),
    ("a node more", |r| {
        let id = r.source();
        if let Some(c) = r.contour() {
            let (c, _) = c.split(1, 0.4).expect("splits");
            r.set(c);
        } else {
            drawing::edit_points(&mut r.d, id, false, |l| {
                let p = points(l);
                let at = [0, 1].map(|k| p[1][k] * 0.6 + p[2][k] * 0.4);
                shapes::insert_point(l, at, 0.1).expect("on an edge");
            })
            .expect("inserts");
        }
    }),
    ("the corner moved", |r| {
        let id = r.source();
        let at = points(super::curve_nodes::shape(&r.d, id));
        let k = at.iter().position(|p| near(*p, r.pick)).expect("there");
        if let Some(c) = r.contour() {
            let c = c.with_nodes_moved(&BTreeSet::from([k]), [1.5, 1.0]);
            r.set(c.expect("moves"));
        } else {
            drawing::edit_points(&mut r.d, id, false, |l| {
                shapes::move_points(l, &BTreeSet::from([k]), 1.5, 1.0);
            })
            .expect("moves");
        }
        r.pick = [r.pick[0] + 1.5, r.pick[1] + 1.0];
    }),
    ("stretch", |r| {
        let sel = r.sel();
        let b = r.box_of(&sel);
        let to = [b[0] + 5.0, b[1], b[0] + 5.0 + 1.2 * (b[2] - b[0]), b[3]];
        let e = modify::BarEdit {
            fit: Some((b, to)),
            ..Default::default()
        };
        modify::selection_bar_frame(&mut r.d, &sel, e).expect("fits");
        r.d.end_continuous();
        r.pick[0] = to[0] + 1.2 * (r.pick[0] - b[0]);
    }),
    ("opened at a node and closed again", |r| {
        if r.contour().is_none() {
            return;
        }
        let id = r.source();
        curves::break_at_node(&mut r.d, id, 2).expect("opens");
        assert!(r.look("open").is_err(), "an open outline");
        let n = r.contour().expect("a curve").segs.len();
        curves::join_nodes(&mut r.d, (id, 0), (id, n), JoinEnds::Middle).expect("closes");
    }),
];

fn groups_copy(r: &mut Rig, g: &Selection) -> Selection {
    modify::duplicate(&mut r.d, g).expect("copies").value
}

/// `edit` with the group `g` open, and closed again.
fn opened(r: &mut Rig, g: &Selection, edit: impl FnOnce(&mut Rig)) {
    let inst = *g.first().expect("a group");
    let sub = crate::parts::edit_session(r.d.data(), inst).expect("opens");
    let mut file = r.d.file().clone();
    file.data = sub;
    let mut inside = Rig {
        d: Document::new(file, String::new()),
        pick: r.pick,
        notices: vec![],
    };
    edit(&mut inside);
    inside.holds("in the open group");
    r.pick = inside.pick;
    let done = sessions::commit_session(&mut r.d, inst, "x", inside.d.data()).expect("writes");
    assert!(done.value);
}

fn outlines() -> Vec<(Kind, &'static [Pt])> {
    vec![
        (Kind::Polyline, &RECT[..]),
        (Kind::Curve, &RECT[..]),
        (Kind::Drawn, &RECT[..]),
        (Kind::Polyline, &ODD[..]),
        (Kind::Curve, &ODD[..]),
    ]
}

/// Every corner of every kind of outline, turned first or not, through every edit; undo gives back what was there.
#[test]
fn picked_corners_go_along_with_every_edit_of_their_shape() {
    for (kind, at) in outlines() {
        for corner in 0..at.len() {
            for turned in [0.0, 90.0, 33.0] {
                for (name, edit) in &KEEP {
                    let said = format!(
                        "{kind:?} of {}, corner {corner}, turned {turned}: {name}",
                        at.len()
                    );
                    let mut r = Rig::new(kind, at, corner);
                    if turned != 0.0 {
                        let both = r.both();
                        r.turn(&both, turned);
                    }
                    r.holds(&said);
                    let (was, pick, steps) = (r.d.data().clone(), r.pick, r.d.history().undo_len());
                    edit(&mut r);
                    r.holds(&said);
                    let now = r.d.data().clone();
                    let steps = r.d.history().undo_len() - steps;
                    for _ in 0..steps {
                        r.d.undo(Scope::All).expect("undoes");
                    }
                    assert_eq!(r.d.data().groups, was.groups, "{said}");
                    let after = std::mem::replace(&mut r.pick, pick);
                    r.holds(&said);
                    for _ in 0..steps {
                        r.d.redo(Scope::All).expect("redoes");
                    }
                    assert_eq!(r.d.data().groups, now.groups, "{said}");
                    r.pick = after;
                    r.holds(&said);
                }
            }
        }
    }
}

/// The edits one after the other, in any order: a number followed wrongly once is wrong from then on.
#[test]
fn picked_corners_go_along_with_many_edits_in_a_row() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as usize % n
    };
    let mut lost = 0;
    for round in 0..300 {
        let all = outlines();
        let (kind, at) = all[next(all.len())];
        let mut r = Rig::new(kind, at, next(at.len()));
        let mut said = format!("round {round}, {kind:?}");
        for _ in 0..8 {
            let (name, edit) = KEEP[next(KEEP.len())];
            said = format!("{said}, {name}");
            edit(&mut r);
            let look = r.look(&said);
            // taken out of a group at a place between two thousandths, it can come out otherwise by one: then it lets go, as any linked
            // feature does, and says so
            if look.is_err() && name.contains("group") {
                let_go(&mut r);
                lost += 1;
                break;
            }
            look.unwrap_or_else(|e| panic!("{said}: {e}"));
        }
    }
    assert!(lost < 60, "{lost} of 300");
}

/// Breaking a mirrored group changes nothing that is cut, also where the outline of the fillet is listed otherwise from then on.
#[test]
fn a_fillet_that_comes_out_of_a_mirrored_group_is_cut_as_it_was() {
    for kind in [Kind::Polyline, Kind::Curve, Kind::Drawn] {
        for op in OpKind::ALL {
            let mut r = Rig::new(kind, &RECT, 1);
            let result = &r.both() - &r.sel();
            if add_operation(&mut r.d, &result, op).is_err() {
                continue;
            }
            // the last operation is the one that cuts it
            let g = r.group();
            r.mirror(&g, true);
            let program = |d: &Document| {
                let made = crate::generate(d.data(), crate::Units::Metric);
                made.map(|p| p.gcode()).map_err(|e| e.to_string())
            };
            let was = program(&r.d);
            r.ungroup(&g);
            r.holds(&format!("{kind:?}, {op:?}"));
            let is = program(&r.d);
            assert!(was == is, "{kind:?}, {op:?}:\n{was:?}\n{is:?}");
        }
    }
}

/// Round corners of its own take the corners of a drawn rectangle away, and with them what was picked. While the radius is dragged or
/// typed nothing is decided.
#[test]
fn a_typed_radius_takes_the_picked_corner_away() {
    for corner in 0..4 {
        let mut r = Rig::new(Kind::Drawn, &RECT, corner);
        value(&mut r, Value::Radius(5.0));
        unlinked(&mut r);
        r.holds("undone");
        let sel = r.sel();
        for radius in [5.0, 8.0, 0.0] {
            let v = Value::Radius(radius);
            curves::set_primitive_value(&mut r.d, &sel, v, true).expect("a frame");
        }
        r.d.end_continuous();
        assert_eq!(r.d.take_follow_note(), None);
        r.holds("there and back");
    }
}

/// The side before a corner that is not rounded stays as it was when the side after it becomes an arc: so does a tab on it.
#[test]
fn a_tab_on_a_fillet_stays_when_the_next_side_of_the_source_becomes_an_arc() {
    use super::curve_nodes::{put_tabs, tab_places};
    for corner in [0, 3] {
        let mut r = Rig::new(Kind::Curve, &RECT, corner);
        let (source, group) = r.feature().expect("linked");
        let own = |l: &&LoopData| l.grp == Some(group);
        let made = (r.d.data().loops.iter().find(own)).expect("a result").id;
        put_tabs(&mut r.d, 0, made, &[[70.0, 20.0]]);
        let arc = crate::curve::SegType::Arc;
        curves::set_seg_kinds(&mut r.d, source, &BTreeSet::from([2]), arc).expect("an arc");
        let now = tab_places(&r.d, 0, made);
        assert!(
            now.len() == 1 && near(now[0], [70.0, 20.0]),
            "{corner}: {now:?}"
        );
    }
}

/// A node more on a curved side changes nothing on the fillet, also when what is left of that side is drawn with as many points as
/// all of it was.
#[test]
fn a_tab_on_a_fillet_stays_when_a_side_of_the_source_is_split() {
    use super::curve_nodes::{put_tabs, tab_places};
    for t in 1..20 {
        let mut d = doc();
        let c = crate::curve::Contour::new([20.0, 20.0]).line([80.0, 20.0]);
        let c = c.cubic([88.0, 30.0], [80.0, 58.0], [20.0, 60.0]);
        let c = c.line([20.0, 20.0]).close().expect("closes");
        let source = curves::add_contour(&mut d, c.clone()).expect("adds").value;
        let l = d.data().loops.iter().find(|l| l.id == source);
        let picked = l.expect("there").numbers_of_nodes(&BTreeSet::from([0]));
        let feature = Feature::Fillet {
            source,
            radius_mm: 3.0,
            corners: Some(picked),
        };
        let made = linked::put(&mut d, None, feature, None).expect("a step");
        let made = *made.value.expect("a fillet").first().expect("one");
        let one = Selection::from([made]);
        edit_shapes(&mut d, None, &one, false, |l| l.ops = vec![op1()]).expect("cut");
        let tabs = [0.1, 0.4, 0.7, 0.9].map(|t| c.eval(1, t).expect("a point"));
        put_tabs(&mut d, 0, made, &tabs);
        let was = tab_places(&d, 0, made);
        let new = c.split(1, f64::from(t) / 20.0).expect("splits").0;
        curves::set_contour(&mut d, source, new, false).expect("sets");
        let now = tab_places(&d, 0, made);
        let off = |(p, q): (&Pt, &Pt)| (p[0] - q[0]).hypot(p[1] - q[1]);
        let same = now.len() == 4 && now.iter().zip(&was).all(|x| off(x) < 0.05);
        assert!(same, "{t}: {was:?} {now:?}");
    }
}

/// Two sides of the source became one: a tab on the fillet there has its share of the length of both, and the others stay.
#[test]
fn a_tab_on_a_fillet_keeps_its_share_when_the_source_loses_a_corner() {
    use super::curve_nodes::{put_tabs, tab_places};
    for kind in [Kind::Polyline, Kind::Curve, Kind::Drawn] {
        let mut r = Rig::new(kind, &RECT, 0);
        let (source, group) = r.feature().expect("linked");
        let own = |l: &&LoopData| l.grp == Some(group);
        let made = (r.d.data().loops.iter().find(own)).expect("a result").id;
        // the sides of 40 and 60 mm at the corner that goes: 10 mm and 70 mm from where they begin
        let tabs = [[50.0, 20.0], [80.0, 30.0], [50.0, 60.0], [20.0, 40.0]];
        put_tabs(&mut r.d, 0, made, &tabs);
        let corner = BTreeSet::from([2]);
        if kind == Kind::Polyline {
            let gone = |l: &mut LoopData| assert!(shapes::delete_points(l, &corner));
            drawing::edit_points(&mut r.d, source, false, gone).expect("deletes");
        } else {
            curves::delete_nodes(&mut r.d, source, &corner, true).expect("deletes");
        }
        let now = tab_places(&r.d, 0, made);
        // from (80, 20) to (20, 60): a tenth of the way, and seven
        let want = [[50.0, 20.0], [74.0, 24.0], [38.0, 48.0], [20.0, 40.0]];
        let same = now.len() == 4 && now.iter().zip(want).all(|(p, q)| near(*p, q));
        assert!(same, "{kind:?}: {now:?}");
    }
}

/// A tab and the start on a fillet stay on its sides when it is made again: at the same share of a side that got shorter with another
/// radius, and along with its source; mirroring its outline alone comes to nothing.
#[test]
fn a_fillet_that_is_made_again_keeps_its_tabs_and_start() {
    use super::curve_nodes::{put_tabs, shape, tab_places};
    for kind in [Kind::Polyline, Kind::Curve, Kind::Drawn] {
        for corner in 0..4 {
            let mut r = Rig::new(kind, &RECT, corner);
            let (source, group) = r.feature().expect("linked");
            let own = |l: &&LoopData| l.grp == Some(group);
            let made = (r.d.data().loops.iter().find(own)).expect("a result").id;
            let mut tabs = vec![[50.0, 20.0], [80.0, 40.0], [50.0, 60.0]];
            put_tabs(&mut r.d, 0, made, &tabs);
            crate::commands::run(&mut r.d, None, |d| {
                let l = d.loops.iter_mut().find(|l| l.id == made).expect("there");
                l.start = shapes::places::nearest(l, [20.0, 40.0]);
            })
            .expect("a start");
            let there = |r: &Rig, tabs: &[Pt], start: Pt, said: &str| {
                let now = tab_places(&r.d, 0, made);
                let same = now.len() == 3 && now.iter().zip(tabs).all(|(p, q)| near(*p, *q));
                assert!(same, "{kind:?} {corner} {said}: {now:?}");
                let now = shapes::places::start_point(shape(&r.d, made)).expect("a start");
                assert!(near(now, start), "{kind:?} {corner} {said}: {now:?}");
            };
            let f = Feature::Fillet {
                source,
                radius_mm: 6.0,
                corners: Some(BTreeSet::from([shape(&r.d, source).numbers().at(corner)])),
            };
            linked::put(&mut r.d, Some(group), f, None).expect("another radius");
            let now = tab_places(&r.d, 0, made);
            let mut start = shapes::places::start_point(shape(&r.d, made)).expect("a start");
            let all = now.iter().chain([&start]);
            for (p, q) in all.zip(tabs.iter().chain([&[20.0, 40.0]])) {
                let off = [(p[0] - q[0]).abs(), (p[1] - q[1]).abs()];
                assert!(
                    off[0].min(off[1]) < 0.002 && off[0].max(off[1]) < 2.0,
                    "{p:?} {q:?}"
                );
            }
            tabs = now;
            modify::mirror(&mut r.d, &Selection::from([made]), true).expect("mirrors");
            there(&r, &tabs, start, "its outline mirrored");
            r.d.undo(Scope::Drawing);
            let sel = r.sel();
            edit_shapes(&mut r.d, None, &sel, false, |l| {
                shapes::translate(l, 7.0, 5.0)
            })
            .expect("moves");
            for p in tabs.iter_mut().chain([&mut start]) {
                *p = [p[0] + 7.0, p[1] + 5.0];
            }
            there(&r, &tabs, start, "its source moved");
            assert_eq!(r.d.take_follow_note(), None);
        }
    }
}

/// The fillet has let go of its source, said so, and its outline is as it was.
fn unlinked(r: &mut Rig) {
    let_go(r);
    r.d.undo(Scope::All).expect("undoes");
    assert!(r.feature().is_some(), "Undo links it again");
}

fn let_go(r: &mut Rig) {
    assert_eq!(r.feature(), None);
    let note = r.d.take_follow_note().unwrap_or_default();
    let note = format!("{note}{}", r.notices.concat());
    let says = |s| note.contains(s);
    assert!(
        says("no longer follows its source") || says("rounded are gone"),
        "{note}"
    );
}

#[test]
fn a_polygon_with_other_values_keeps_its_picked_corner_while_it_has_as_many() {
    for (sides, ratio) in [(6, None), (5, Some(0.5))] {
        let mut d = doc();
        let drawing = Drawing::Polygon {
            centre: [60.0, 60.0],
            radius: 25.0,
            angle: 0.4,
            corners: sides,
            ratio,
        };
        let id = curves::add_drawn(&mut d, &drawing).expect("adds").value;
        let pick = points(super::curve_nodes::shape(&d, id))[2];
        let mut r = Rig {
            d,
            pick,
            notices: vec![],
        };
        r.link(id);
        r.holds("drawn");
        // the outer corners of a star stay where they are
        value(&mut r, Value::Ratio(ratio.map(|_| 0.3)));
        r.holds("another ratio");
        value(&mut r, Value::Corners(sides + 2));
        unlinked(&mut r);
    }
}

/// A corner that is gone is not another corner. One beside a curve is still there.
#[test]
fn a_fillet_lets_go_of_a_corner_that_is_gone() {
    for (kind, at) in outlines() {
        for corner in 0..at.len() {
            let mut r = Rig::new(kind, at, corner);
            let id = r.source();
            if kind == Kind::Polyline {
                drawing::edit_points(&mut r.d, id, false, |l| {
                    let gone = BTreeSet::from([corner]);
                    assert!(shapes::delete_points(l, &gone));
                })
                .expect("deletes");
            } else {
                curves::delete_nodes(&mut r.d, id, &BTreeSet::from([corner]), false)
                    .expect("deletes");
            }
            unlinked(&mut r);
            // another one gone: this one stays
            let other = BTreeSet::from([(corner + 2) % at.len()]);
            if kind == Kind::Polyline {
                drawing::edit_points(&mut r.d, id, false, |l| {
                    assert!(shapes::delete_points(l, &other));
                })
                .expect("deletes");
            } else {
                curves::delete_nodes(&mut r.d, id, &other, false).expect("deletes");
                r.holds("without another corner");
                let c = r.contour().expect("a curve");
                r.set(c.with_kind(0, SegKind::Arc(0.2), 0.01).expect("an arc"));
                assert!(r.feature().is_some());
            }
            r.holds("without another corner");
        }
    }
}

/// A drag counts from where it began: over a place where the corner cannot be told and on, it is followed.
#[test]
fn a_drag_counts_the_corners_from_where_it_began() {
    let mut r = Rig::new(Kind::Curve, &RECT, 2);
    let id = r.source();
    let c = r.contour().expect("a curve");
    let arc = c.with_kind(0, SegKind::Arc(0.2), 0.01).expect("an arc");
    let there = c.with_nodes_moved(&BTreeSet::from([2]), [4.0, 5.0]);
    for c in [arc, there.expect("moves")] {
        curves::set_contour(&mut r.d, id, c, true).expect("a frame");
    }
    r.d.end_continuous();
    assert_eq!(r.d.take_follow_note(), None);
    r.pick = [84.0, 65.0];
    r.holds("after the drag");
}

/// A side bent, or handles pulled out of a corner: the picked corner is still there, and the fillet goes on with it.
#[test]
fn a_side_that_is_bent_keeps_the_picked_corner() {
    for kind in [Kind::Polyline, Kind::Curve, Kind::Drawn] {
        for side in 0..4 {
            let mut r = Rig::new(kind, &RECT, 2);
            let id = r.source();
            let c = curves::shape_to_edit(&r.d, id).expect("editable");
            let c = c.native().expect("a curve").contour().clone();
            let groups = r.d.data().groups.clone();
            let bent = |by: f64| c.with_seg_bent(side, 0.4, [by, by]).expect("bends");
            for by in [3.0, 6.0, 0.0] {
                curves::set_contour(&mut r.d, id, bent(by), true).expect("a frame");
            }
            r.d.end_continuous();
            r.holds("bent and put back");
            curves::set_contour(&mut r.d, id, bent(6.0), true).expect("a frame");
            r.d.end_continuous();
            r.holds("bent");
            let at = c.node(side).expect("a corner");
            let to = [at[0] + 5.0, at[1] + 9.0];
            let c = c.with_handles_pulled(side, crate::curve::Handle::Start, to);
            curves::set_contour(&mut r.d, id, c.expect("pulls"), true).expect("a frame");
            r.d.end_continuous();
            assert_eq!(r.d.data().groups, groups);
            assert_eq!(r.d.take_follow_note(), None);
        }
    }
}

/// Every angle and side twice, and a square box: only the place says which corner is rounded.
const EVEN: [Pt; 6] = [
    [20.0, 20.0],
    [80.0, 20.0],
    [80.0, 40.0],
    [40.0, 40.0],
    [40.0, 80.0],
    [20.0, 80.0],
];

/// The corners on the stock that a linked fillet in a group rounds, once for each copy that is placed.
fn rounded(d: &ProjectData) -> Vec<Pt> {
    let defs = crate::nesting::Defs::new(d);
    let mut out = vec![];
    for level in d.instances.iter().flat_map(|i| defs.levels(i)) {
        let there = |l: &LoopData| points(&crate::parts::shape_world(&level.place, l));
        for g in &level.part.groups {
            let Some(Feature::Fillet { source, .. }) = &g.linked else {
                continue;
            };
            let mut own = level.part.loops.iter();
            let made = own.clone().find(|l| l.grp == Some(g.id));
            let made = there(made.expect("a result"));
            let source = there(own.find(|l| l.id == *source).expect("a source"));
            let gone = |p: &Pt| !made.iter().any(|q| near(*p, *q));
            out.extend(source.into_iter().filter(gone));
        }
    }
    out
}

/// `edit` in the group that holds the fillet: `inst` is opened, and in it the first group of each level, and all are closed again.
fn inside(d: &mut Document, inst: ObjectId, edit: &dyn Fn(&mut Document, ObjectId)) {
    let mut file = d.file().clone();
    file.data = crate::parts::edit_session(d.data(), inst).expect("opens");
    let mut sub = Document::new(file, String::new());
    let source = sub.data().groups.iter().find_map(|g| match &g.linked {
        Some(Feature::Fillet { source, .. }) => Some(*source),
        _ => None,
    });
    match source {
        Some(id) => edit(&mut sub, id),
        None => {
            let next = sub.data().instances.first().expect("a group in it").id;
            inside(&mut sub, next, edit);
        }
    }
    let done = sessions::commit_session(d, inst, "x", sub.data()).expect("writes");
    assert!(done.value);
}

type InGroup = fn(&mut Document, &Selection);

const CONVERT: [(&str, InGroup); 3] = [
    ("to curve", |d, s| {
        let _ = curves::convert_to_curves(d, s, None);
    }),
    ("to path", |d, s| {
        let _ = curves::convert_to_paths(d, s);
    }),
    ("to polyline", |d, s| {
        let _ = curves::convert_to_polylines(d, s);
    }),
];

/// Edit points in the group: a node that is not picked goes 2 mm, and a polyline becomes a curve.
fn drag_node(d: &mut Document, id: ObjectId) {
    let mut fillets = d.data().groups.iter().filter_map(|g| match &g.linked {
        Some(Feature::Fillet { corners, .. }) => corners.as_ref()?.first(),
        _ => None,
    });
    let picked = *fillets.next().expect("a corner");
    let l = curves::shape_to_edit(d, id).expect("opens");
    let c = l.native().expect("a curve").contour();
    let picked = c.numbers().find(picked, c.segs.len());
    let k = (picked.expect("the corner") + 2) % c.segs.len();
    let c = c.with_nodes_moved(&BTreeSet::from([k]), [1.2, 1.6]);
    curves::set_contour(d, id, c.expect("moves"), false).expect("sets");
}

/// The outline without its last side, which is as many points.
fn open_up(d: &mut Document, id: ObjectId) {
    let l = curves::shape_to_edit(d, id).expect("opens");
    let sides = l.native().expect("a curve").contour().segs.len();
    curves::delete_segment(d, id, sides - 1).expect("deletes");
}

fn close_up(d: &mut Document, id: ObjectId) {
    let c = curves::contour_of(d, id).expect("a curve");
    let c = c.with_closed(true).expect("closes");
    curves::set_contour(d, id, c, false).expect("sets");
}

/// A group, which may be mirrored, stores its corners as it lists them itself. When its source becomes a curve or a polyline, or is
/// opened, a mirrored one lists them otherwise, though on the drawing they have the numbers they had.
#[test]
fn a_mirrored_group_rounds_the_same_corner_after_its_source_changes_its_kind() {
    let nested = |r: &mut Rig, g: &Selection| {
        let l = shapes::new_rect([200.0, 20.0], [230.0, 40.0], 0.0, None);
        let other = modify::add_shape(&mut r.d, l).expect("adds").value;
        assert!(groups::group(&mut r.d, &(g | &[other].into())).is_ok());
        r.d.selection().clone()
    };
    type Place<'a> = &'a dyn Fn(&mut Rig, Selection) -> Vec<Selection>;
    // each gives the groups to work on
    let places: [(&str, Place); 7] = [
        ("as it was", &|_, g| vec![g]),
        ("mirrored", &|r, g| {
            r.mirror(&g, true);
            vec![g]
        }),
        ("mirrored and turned", &|r, g| {
            r.mirror(&g, false);
            r.turn(&g, 90.0);
            vec![g]
        }),
        ("in a mirrored group", &|r, g| {
            let outer = nested(r, &g);
            r.mirror(&outer, true);
            vec![outer]
        }),
        ("mirrored in a group", &|r, g| {
            r.mirror(&g, true);
            vec![nested(r, &g)]
        }),
        ("mirrored in a mirrored group", &|r, g| {
            r.mirror(&g, false);
            let outer = nested(r, &g);
            r.mirror(&outer, true);
            vec![outer]
        }),
        ("mirrored, with a linked copy that is not", &|r, g| {
            assert!(groups::duplicate_linked(&mut r.d, &g, [150.0, 0.0]).is_ok());
            let copy = r.d.selection().clone();
            r.mirror(&g, true);
            vec![g, copy]
        }),
    ];
    let (mut wrong, mut tried) = (vec![], 0);
    for (kind, at) in [
        (Kind::Polyline, &RECT[..]),
        (Kind::Curve, &RECT[..]),
        (Kind::Drawn, &RECT[..]),
        (Kind::Polyline, &EVEN[..]),
        (Kind::Curve, &EVEN[..]),
        (Kind::Polyline, &ODD[..]),
        (Kind::Curve, &ODD[..]),
    ] {
        for corner in 0..at.len() {
            for (place, put) in &places {
                let mut r = Rig::new(kind, at, corner);
                let g = r.group();
                let on = put(&mut r, g);
                let was = rounded(r.d.data());
                assert_eq!(was.len(), on.len(), "{place}");
                assert!(near(was[0], r.pick), "{place}");
                let file = r.d.file().clone();
                for (n, g) in on.iter().enumerate() {
                    let mut look = |edit: &str, f: &dyn Fn(&mut Document)| {
                        let mut d = Document::new(file.clone(), String::new());
                        f(&mut d);
                        let is = rounded(d.data());
                        let cut = check_cutting(d.data()).is_ok();
                        tried += 1;
                        while d.undo(Scope::All).is_some() {}
                        assert_eq!(d.data().parts, file.data.parts, "{edit}: undone");
                        let same = cut
                            && was.len() == is.len()
                            && was.iter().zip(&is).all(|(p, q)| near(*p, *q));
                        if !same {
                            wrong.push(format!(
                                "{kind:?} of {}, corner {corner}, {place}, {n}: {edit}: {was:?} {is:?}",
                                at.len()
                            ));
                        }
                    };
                    let inst = *g.first().expect("a group");
                    for (name, f) in CONVERT {
                        look(&format!("closed, {name}"), &|d| f(d, g));
                        let f = |d: &mut Document, id: ObjectId| f(d, &[id].into());
                        look(&format!("open, {name}"), &|d| inside(d, inst, &f));
                    }
                    look("open, a node dragged", &|d| inside(d, inst, &drag_node));
                    look("a side deleted, drawn again the next time", &|d| {
                        inside(d, inst, &open_up);
                        inside(d, inst, &close_up);
                    });
                }
            }
        }
    }
    let shown: Vec<_> = wrong.iter().take(20).collect();
    assert!(wrong.is_empty(), "{} of {tried}: {shown:#?}", wrong.len());
}
