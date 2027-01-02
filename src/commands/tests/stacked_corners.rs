//! Linked fillets of picked corners on the result of another linked fillet or a linked offset. Whatever is done to the first outline,
//! each one rounds the corner it was picked on, or is refused, or lets go and says so. What is compared is places on the stock.
use super::*;
use crate::commands::{curves, groups, linked, modify, parts as sessions};
use crate::curve::primitive::PrimitiveValue as Value;
use crate::curve::{Contour, Pt};
use crate::shapes::linked::{check_cutting, Feature};
use crate::shapes::{Drawing, LinkedOffset, OffsetSide};
use std::collections::{BTreeMap, BTreeSet};

const RECT: [Pt; 4] = [[20.0, 20.0], [80.0, 20.0], [80.0, 60.0], [20.0, 60.0]];
const SQUARE: [Pt; 4] = [[20.0, 20.0], [60.0, 20.0], [60.0, 60.0], [20.0, 60.0]];
/// Steps of 10 mm: moved or stretched by as much, many corners lie where another one was.
const STEPS: [Pt; 8] = [
    [20.0, 20.0],
    [80.0, 20.0],
    [80.0, 40.0],
    [60.0, 40.0],
    [60.0, 60.0],
    [40.0, 60.0],
    [40.0, 80.0],
    [20.0, 80.0],
];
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
    /// By the Rectangle tool.
    Drawn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    /// Of the corner with this number on the first outline.
    Fillet(usize, f64),
    /// Inwards, by less than the radius of any fillet.
    Offset(f64),
}

/// What became of the links of a chain.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Now {
    Right,
    Refused,
    Unlinked,
}

/// A chain of linked features on the outline called "first"; the others are called by their number in the chain.
struct Chain {
    d: Document,
    links: Vec<Link>,
    /// Where the corners of the first outline are now, in the order they were drawn in.
    at: Vec<Pt>,
    note: String,
    /// The first outline has nodes that are no corners.
    more: bool,
}

fn near(p: Pt, q: Pt) -> bool {
    (p[0] - q[0]).hypot(p[1] - q[1]) < 0.03
}

fn turn_at(a: Pt, b: Pt, c: Pt) -> f64 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

/// The corners of `at` that go in: an offset inwards rounds them.
fn hollow(at: &[Pt]) -> BTreeSet<usize> {
    let n = at.len();
    let area: f64 = (1..n - 1).map(|i| turn_at(at[0], at[i], at[i + 1])).sum();
    let turn = |i: usize| turn_at(at[(i + n - 1) % n], at[i], at[(i + 1) % n]);
    (0..n).filter(|&i| turn(i) * area < 0.0).collect()
}

/// `at` with every side `by` further in.
fn inwards(at: &[Pt], by: f64) -> Vec<Pt> {
    let n = at.len();
    let area: f64 = (1..n - 1).map(|i| turn_at(at[0], at[i], at[i + 1])).sum();
    let unit = |a: Pt, b: Pt| {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]) * area.signum();
        [(b[1] - a[1]) / l, (a[0] - b[0]) / l]
    };
    (0..n)
        .map(|i| {
            let (a, p, b) = (at[(i + n - 1) % n], at[i], at[(i + 1) % n]);
            let (u, v) = (unit(a, p), unit(p, b));
            let k = by / (1.0 + u[0] * v[0] + u[1] * v[1]);
            [p[0] - k * (u[0] + v[0]), p[1] - k * (u[1] + v[1])]
        })
        .collect()
}

impl Chain {
    fn new(kind: Kind, at: &[Pt], links: &[Link]) -> Self {
        let mut d = doc();
        crate::commands::run(&mut d, None, |d| {
            d.loops.clear();
            d.arrays.clear();
            d.parts.clear();
            d.instances.clear();
            d.ops[0].p.tab_pts = None;
            [d.stock.w, d.stock.h] = [900.0, 900.0];
        })
        .expect("empties");
        let mut on = match kind {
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
                let (a, b, radius) = (at[0], at[2], 0.0);
                let made = curves::add_drawn(&mut d, &Drawing::Rect { a, b, radius });
                made.expect("adds").value
            }
        };
        call(&mut d, on, "first");
        let mut there = at.to_vec();
        for (k, link) in links.iter().enumerate() {
            let feature = match *link {
                Link::Fillet(corner, radius_mm) => {
                    let l = d.data().loops.iter().find(|l| l.id == on).expect("made");
                    let p = l.nodes();
                    let mm = |q: &[i64; 2]| q.map(|v| v as f64 / shapes::S);
                    let i = p.iter().position(|q| near(mm(q), there[corner]));
                    Feature::Fillet {
                        source: on,
                        radius_mm,
                        corners: Some([l.numbers().at(i.expect("a corner"))].into()),
                    }
                }
                Link::Offset(distance_mm) => {
                    there = inwards(&there, distance_mm);
                    Feature::Offset {
                        offset: LinkedOffset {
                            source: on,
                            distance_mm,
                            side: OffsetSide::Inside,
                        },
                    }
                }
            };
            let made = linked::put(&mut d, None, feature, None).expect("puts");
            on = *made.value.expect("a result").first().expect("one");
            call(&mut d, on, &k.to_string());
        }
        let _ = d.take_follow_note();
        Chain {
            d,
            links: links.to_vec(),
            at: at.to_vec(),
            note: String::new(),
            more: false,
        }
    }

    fn id(&self, name: &str) -> ObjectId {
        let d = self.d.data();
        let mut all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
        all.find(|l| l.name == name).expect("there").id
    }

    fn first(&self) -> Selection {
        [self.id("first")].into()
    }

    fn all(&self) -> Selection {
        let d = self.d.data();
        let loose = d.loops.iter().map(|l| l.id);
        loose.chain(d.instances.iter().map(|i| i.id)).collect()
    }

    fn loose(&self) -> bool {
        self.d.data().loops.iter().any(|l| l.name == "first")
    }

    /// What of the chain is right in every place, or which corner is not.
    fn look(&mut self) -> Result<Now, String> {
        self.note
            .push_str(&self.d.take_follow_note().unwrap_or_default());
        let d = self.d.data();
        if check_cutting(d).is_err() {
            return Ok(Now::Refused);
        }
        let defs = crate::nesting::Defs::new(d);
        let mut places = vec![];
        for level in d.instances.iter().flat_map(|i| defs.levels(i)) {
            let place = level.place.clone().into_owned();
            places.push((Some(place), &level.part.loops, &level.part.groups));
        }
        places.push((None, &d.loops, &d.groups));
        places.retain(|p| p.1.iter().any(|l| l.name == "first"));
        let own = places[0].0.clone();
        let mut now = Now::Right;
        for (place, loops, groups) in places {
            let to = |p: Pt| match (&own, &place) {
                (Some(a), Some(b)) => crate::parts::to_world(b, crate::parts::to_local(a, p)),
                _ => p,
            };
            let points = |l: &LoopData| match &place {
                Some(i) => shapes::points(&crate::parts::shape_world(i, l)),
                None => shapes::points(l),
            };
            let mut sharp: Vec<Pt> = self.at.iter().map(|p| to(*p)).collect();
            let first = loops.iter().find(|l| l.name == "first").expect("there");
            let there = |p: Pt, l: &LoopData| points(l).iter().any(|q| near(p, *q));
            if let Some(p) = sharp.iter().find(|p| !there(**p, first)) {
                return Err(format!("the test lost the corner at {p:?}"));
            }
            let mut round = BTreeSet::new();
            for (k, link) in self.links.iter().enumerate() {
                let l = loops.iter().find(|l| l.name == k.to_string());
                let l = l.expect("a result");
                let group = groups.iter().find(|g| Some(g.id) == l.grp);
                if group.is_none_or(|g| g.linked.is_none()) {
                    now = Now::Unlinked;
                    break;
                }
                match *link {
                    Link::Fillet(corner, _) => drop(round.insert(corner)),
                    Link::Offset(by) => {
                        round.extend(hollow(&sharp));
                        sharp = inwards(&sharp, by);
                    }
                }
                if let Some(i) = (0..sharp.len()).find(|i| there(sharp[*i], l) == round.contains(i))
                {
                    return Err(format!("link {k}, corner {i} at {:?}", sharp[i]));
                }
            }
        }
        if now == Now::Unlinked
            && !["no longer follow", "are gone"]
                .iter()
                .any(|s| self.note.contains(s))
        {
            return Err(format!("unlinked without a word: {:?}", self.note));
        }
        Ok(now)
    }

    fn mirror(&mut self, sel: &Selection, left_right: bool) {
        let b = crate::parts::selection_bbox(self.d.data(), sel).expect("a box");
        modify::mirror(&mut self.d, sel, left_right).expect("mirrors");
        let k = usize::from(!left_right);
        for p in &mut self.at {
            p[k] = b[k] + b[k + 2] - p[k];
        }
    }

    fn turned(&mut self, c: Pt, deg: f64) {
        let (sin, cos) = deg.to_radians().sin_cos();
        for p in &mut self.at {
            let [x, y] = [p[0] - c[0], p[1] - c[1]];
            *p = [c[0] + x * cos - y * sin, c[1] + x * sin + y * cos];
        }
    }

    fn turn(&mut self, sel: &Selection, deg: f64) {
        let b = crate::parts::selection_bbox(self.d.data(), sel).expect("a box");
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        modify::rotate(&mut self.d, sel, c, deg).expect("turns");
        self.turned(c, deg);
    }

    /// By the handle, over places in between.
    fn turn_by_hand(&mut self, sel: &Selection, deg: f64) {
        let start = modify::TurnStart::of(self.d.data(), sel);
        for deg in [15.0, 100.0, 180.0, deg] {
            modify::rotate_drag(&mut self.d, sel, &start, [70.0, 50.0], deg).expect("turns");
        }
        self.d.end_continuous();
        self.turned([70.0, 50.0], deg);
    }

    /// Fits what is loose to a box so many times as wide and as high, by the handle or by its numbers.
    fn stretch(&mut self, sel: &Selection, by: Pt, hand: bool) {
        let b = crate::parts::selection_bbox(self.d.data(), sel).expect("a box");
        let to = |k: f64| {
            let of = |a: usize| b[a] + (1.0 + k * (by[a] - 1.0)) * (b[a + 2] - b[a]);
            [b[0], b[1], of(0), of(1)]
        };
        if hand {
            let own = self.d.data().loops.iter().filter(|l| sel.contains(&l.id));
            let start: Vec<_> = own.map(|l| (l.id, l.clone())).collect();
            for k in [0.3, 1.4, 0.7, 1.0] {
                modify::resize_drag(&mut self.d, sel, &start, b, to(k)).expect("fits");
            }
        } else {
            let e = modify::BarEdit {
                fit: Some((b, to(1.0))),
                ..Default::default()
            };
            modify::selection_bar_frame(&mut self.d, sel, e).expect("fits");
        }
        self.d.end_continuous();
        for p in &mut self.at {
            *p = [0, 1].map(|k| b[k] + by[k] * (p[k] - b[k]));
        }
    }

    /// The outline of the first shape through `edit`, which gets the number of the node at corner `corner`.
    fn redraw(&mut self, corner: usize, edit: impl FnOnce(&Contour, usize) -> Contour) {
        let id = self.id("first");
        let l = curves::shape_to_edit(&self.d, id).expect("opens");
        let c = l.native().expect("a curve").contour().clone();
        let mut nodes = (0..c.node_count()).filter_map(|k| Some((k, c.node(k)?)));
        let k = nodes.find(|(_, p)| near(*p, self.at[corner]));
        let k = k.expect("a node").0;
        curves::set_contour(&mut self.d, id, edit(&c, k), false).expect("sets");
    }

    fn one_more(&mut self, corner: usize) {
        self.redraw(corner, |c, k| c.split(k, 0.4).expect("splits").0);
        self.more = true;
    }

    fn move_node(&mut self, corner: usize) {
        // a node in the middle would bend the side
        if self.more {
            return;
        }
        self.redraw(corner, |c, k| {
            c.with_nodes_moved(&[k].into(), [1.2, 1.6]).expect("moves")
        });
        self.at[corner] = [self.at[corner][0] + 1.2, self.at[corner][1] + 1.6];
    }

    fn group(&mut self) {
        let all = self.all();
        assert!(groups::group(&mut self.d, &all).is_ok());
    }

    /// `edit` with the group that holds the chain open.
    fn open(&mut self, edit: &mut dyn FnMut(&mut Chain)) -> Result<(), String> {
        let inst = self.d.data().instances.first().expect("a group").id;
        let mut file = self.d.file().clone();
        file.data = crate::parts::edit_session(self.d.data(), inst).expect("opens");
        let mut sub = Chain {
            d: Document::new(file, String::new()),
            links: self.links.clone(),
            at: self.at.clone(),
            note: self.note.clone(),
            more: self.more,
        };
        if sub.loose() {
            sub.look().map_err(|e| format!("just opened: {e}"))?;
            edit(&mut sub);
            sub.look().map_err(|e| format!("while open: {e}"))?;
        } else {
            sub.open(edit)?;
        }
        (self.at, self.note, self.more) = (sub.at, sub.note, sub.more);
        let done = sessions::commit_session(&mut self.d, inst, "x", sub.d.data()).expect("writes");
        assert!(done.value);
        Ok(())
    }
}

fn call(d: &mut Document, id: ObjectId, name: &str) {
    edit_shapes(d, None, &[id].into(), false, |l| {
        (l.name, l.ops) = (name.into(), vec![op1()]);
    })
    .expect("names");
}

type Edit = fn(&mut Chain, usize);

/// Done where the chain is loose: on the drawing, or in its group while that is open. The number says which corner, or how far.
const EDITS: [(&str, Edit); 22] = [
    ("nothing", |_, _| ()),
    ("the first mirrored", |c, n| {
        c.mirror(&c.first(), n.is_multiple_of(2));
    }),
    ("all mirrored", |c, n| {
        c.mirror(&c.all(), n.is_multiple_of(2));
    }),
    ("reversed", |c, _| {
        let sel = c.first();
        let _ = curves::reverse_curves(&mut c.d, &sel);
    }),
    ("the first turned", |c, n| {
        let deg = [90.0, 180.0, 30.0, 270.0][n % 4];
        c.turn(&c.first(), deg);
    }),
    ("all turned", |c, n| {
        let deg = [90.0, 180.0, 30.0, 270.0][n % 4];
        c.turn(&c.all(), deg);
    }),
    ("the first turned by hand", |c, _| {
        c.turn_by_hand(&c.first(), 90.0);
    }),
    ("all turned by hand", |c, _| {
        c.turn_by_hand(&c.all(), 90.0);
    }),
    ("the first nested", |c, _| {
        let unit = c.first();
        let b = crate::parts::selection_bbox(c.d.data(), &unit).expect("a box");
        let (at, angle, bbox) = ([b[0] + 20.0, b[1]], 90.0, b);
        let moves = [modify::Placement {
            unit,
            bbox,
            angle,
            at,
        }];
        modify::nest(&mut c.d, &moves).expect("nests");
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        c.turned([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], 90.0);
        for p in &mut c.at {
            *p = [p[0] + 20.0 + (h - w) / 2.0, p[1] + (w - h) / 2.0];
        }
    }),
    ("the first to a curve", |c, _| {
        let sel = c.first();
        let _ = curves::convert_to_curves(&mut c.d, &sel, None);
    }),
    ("the first to a polyline", |c, _| {
        let sel = c.first();
        let _ = curves::convert_to_polylines(&mut c.d, &sel);
    }),
    ("all to paths", |c, _| {
        let sel = c.all();
        let _ = curves::convert_to_paths(&mut c.d, &sel);
    }),
    ("all to polylines", |c, _| {
        let sel = c.all();
        let _ = curves::convert_to_polylines(&mut c.d, &sel);
    }),
    ("the first moved", |c, n| {
        // by a step of the outline
        let by = [20.0, 40.0, -20.0, 3.3][n % 4];
        let sel = c.first();
        crate::commands::translate_selection(&mut c.d, &sel, by, 0.0).expect("moves");
        c.at.iter_mut().for_each(|p| p[0] += by);
    }),
    ("the first stretched", |c, n| {
        let by = [[2.0, 1.0], [0.5, 1.0], [1.2, 0.9]][n % 3];
        c.stretch(&c.first(), by, n.is_multiple_of(2));
    }),
    ("all stretched", |c, n| {
        let by = [[2.0, 1.0], [1.0, 1.5], [1.2, 0.9]][n % 3];
        c.stretch(&c.all(), by, n.is_multiple_of(2));
    }),
    ("a width typed", |c, n| {
        let id = c.id("first");
        let l = c.d.data().loops.iter().find(|l| l.id == id);
        let was = c.at.clone();
        if l.and_then(LoopData::primitive).is_none() {
            return;
        }
        let to = 50.0 + 5.0 * n as f64;
        curves::set_primitive_value(&mut c.d, &[id].into(), Value::Width(to), false).expect("sets");
        // it is wider along the side it was drawn with first, about its middle or from a corner
        let l = c.d.data().loops.iter().find(|l| l.id == id);
        let now = shapes::points(l.expect("there"));
        let side = [was[1][0] - was[0][0], was[1][1] - was[0][1]];
        let long = side[0].hypot(side[1]);
        let along = |p: Pt| (p[0] * side[0] + p[1] * side[1]) / long;
        let ends = |v: &[Pt]| {
            let all = v.iter().map(|p| along(*p));
            let all: Vec<f64> = all.collect();
            [
                all.iter().copied().fold(f64::MAX, f64::min),
                all.iter().copied().fold(f64::MIN, f64::max),
            ]
        };
        let (a, b) = (ends(&was), ends(&now));
        for p in &mut c.at {
            let k = usize::from(along(*p) > (a[0] + a[1]) / 2.0);
            let by = b[k] - a[k];
            *p = [0, 1].map(|x| p[x] + by * side[x] / long);
        }
    }),
    ("a node moved", |c, n| c.move_node(n % c.at.len())),
    ("a node more", |c, n| {
        c.one_more(n % c.at.len());
    }),
    ("another radius of the first fillet", |c, n| {
        let first = c.links.iter().position(|l| matches!(l, Link::Fillet(..)));
        let k = first.expect("a fillet");
        let id = c.id(&k.to_string());
        let d = c.d.data();
        let grp = d.loops.iter().find(|l| l.id == id).and_then(|l| l.grp);
        let group = d.groups.iter().find(|g| Some(g.id) == grp).expect("its");
        let Some(mut f @ Feature::Fillet { .. }) = group.linked.clone() else {
            return;
        };
        if let Feature::Fillet { radius_mm, .. } = &mut f {
            *radius_mm = 2.0 + (n % 3) as f64;
        }
        let _ = linked::put(&mut c.d, grp, f, None).expect("puts");
    }),
    ("a node more and one moved", |c, n| {
        c.move_node((n + 2) % c.at.len());
        c.one_more(n % c.at.len());
    }),
    ("saved and opened again", |c, _| {
        let text = crate::save_project(c.d.file()).expect("saves");
        let file = crate::load_project(&text).expect("loads");
        let shapes = |d: &ProjectData| (d.loops.clone(), d.groups.clone(), d.parts.clone());
        assert_eq!(
            shapes(&file.data),
            shapes(c.d.data()),
            "saved and opened again"
        );
        c.d = Document::new(file, String::new());
    }),
];

/// What is done around the chain, from outside: put in a group, mirrored, turned, copied, opened, taken out.
fn around(c: &mut Chain, n: usize) -> &'static str {
    if c.loose() {
        c.group();
        return "grouped";
    }
    let top = Selection::from([c.d.data().instances[0].id]);
    match n % 6 {
        0 | 1 => {
            c.mirror(&top, n.is_multiple_of(2));
            "the group mirrored"
        }
        2 => {
            c.turn(&top, [90.0, 30.0, 180.0][n / 6 % 3]);
            "the group turned"
        }
        3 if c.d.data().instances.len() < 2 => {
            assert!(groups::duplicate_linked(&mut c.d, &top, [150.0, 0.0]).is_ok());
            "a linked copy"
        }
        4 if c.d.data().instances.len() < 2 => {
            let l = shapes::new_rect([200.0, 20.0], [230.0, 40.0], 0.0, None);
            let other = modify::add_shape(&mut c.d, l).expect("adds").value;
            let mut both = top;
            both.insert(other);
            assert!(groups::group(&mut c.d, &both).is_ok());
            "in another group"
        }
        // of two copies one would stay
        _ if c.d.data().instances.len() > 1 => "nothing",
        _ => {
            if let Ok(o) = groups::ungroup(&mut c.d, &top) {
                c.note.push_str(&o.value.notices.concat());
            }
            "ungrouped"
        }
    }
}

/// Undoes and redoes the steps since there were `steps` of them: what was there comes back, and what is there now.
fn there_and_back(d: &mut Document, was: &ProjectData, steps: usize) -> Result<(), String> {
    let now = d.data().clone();
    let steps = d.history().undo_len().saturating_sub(steps);
    for _ in 0..steps {
        d.undo(Scope::All).ok_or("does not undo")?;
    }
    let same = |a: &ProjectData, b: &ProjectData| {
        (&a.loops, &a.groups, &a.parts) == (&b.loops, &b.groups, &b.parts)
    };
    if !same(d.data(), was) {
        return Err("undone, it is not as it was".into());
    }
    for _ in 0..steps {
        d.redo(Scope::All).ok_or("does not redo")?;
    }
    same(d.data(), &now)
        .then_some(())
        .ok_or("redone, it is not as it was".into())
}

/// One edit, loose or in the open group, with undo and redo.
fn done(c: &mut Chain, edit: Edit, n: usize) -> Result<Now, String> {
    let (was, steps) = (c.d.data().clone(), c.d.history().undo_len());
    if c.loose() {
        edit(c, n);
    } else {
        c.open(&mut |c| edit(c, n))?;
    }
    let now = c.look()?;
    if c.d.history().undo_len() >= steps {
        there_and_back(&mut c.d, &was, steps)?;
    }
    Ok(now)
}

type Put = fn(&mut Chain);

const PLACES: [(&str, Put); 6] = [
    ("loose", |_| ()),
    ("in a group", |c| c.group()),
    ("in a mirrored group", |c| {
        c.group();
        around(c, 0);
    }),
    ("in a mirrored and turned group", |c| {
        c.group();
        around(c, 1);
        around(c, 8);
    }),
    ("in a group in a mirrored one", |c| {
        c.group();
        around(c, 4);
        around(c, 0);
    }),
    ("in a mirrored group with a linked copy", |c| {
        c.group();
        around(c, 3);
        around(c, 0);
    }),
];

const F: fn(usize, f64) -> Link = Link::Fillet;

const OUTLINES: [(Kind, &[Pt]); 7] = [
    (Kind::Drawn, &RECT),
    (Kind::Drawn, &SQUARE),
    (Kind::Polyline, &RECT),
    (Kind::Polyline, &STEPS),
    (Kind::Curve, &STEPS),
    (Kind::Curve, &ODD),
    (Kind::Polyline, &ODD),
];

/// Two or three links on every pair of corners of every kind of outline, in every place, through every edit: those that `wanted` says
/// yes to, by the outline, the number of the chain, and the names of the place and the edit. How many are right, refused and
/// unlinked, and those that are wrong.
fn matrix(
    mut wanted: impl FnMut(Kind, &[Pt], usize, &str, &str) -> bool,
) -> (BTreeMap<String, [usize; 3]>, Vec<String>) {
    let mut seen: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut wrong = vec![];
    for (kind, at) in OUTLINES {
        let n = at.len();
        let pairs = (0..n).flat_map(|a| (0..n).map(move |b| (a, b)));
        for (pair, (a, b)) in pairs.filter(|(a, b)| a != b).enumerate() {
            let c = (0..n).find(|c| *c != a && *c != b).expect("three corners");
            let chains = [
                vec![F(a, 3.0), F(b, 5.0)],
                vec![F(a, 3.0), F(b, 5.0), F(c, 2.0)],
                vec![Link::Offset(1.5), F(b, 5.0)],
                vec![F(a, 3.0), Link::Offset(1.5), F(b, 5.0)],
            ];
            for (which, links) in chains.iter().enumerate() {
                if which > 1 && hollow(at).contains(&b) {
                    continue;
                }
                for (place, put) in PLACES {
                    for (name, edit) in EDITS {
                        if !wanted(kind, at, which, place, name) {
                            continue;
                        }
                        let mut c = Chain::new(kind, at, links);
                        put(&mut c);
                        let said = format!("{kind:?} of {n}, {links:?}, {place}: {name}");
                        assert_eq!(c.look(), Ok(Now::Right), "{said}: before");
                        let was = c.d.data().clone();
                        let r = done(&mut c, edit, pair + pair / 3);
                        if name == "nothing" {
                            assert!(*c.d.data() == was, "{said}: something changed");
                        }
                        match r {
                            Ok(now) => {
                                let of = ["fillets", "three fillets", "offset", "between"][which];
                                let slot = seen.entry(format!("{of}, {place}: {name}"));
                                slot.or_default()[now as usize] += 1;
                            }
                            Err(e) => wrong.push(format!("{said}: {e}")),
                        }
                    }
                }
            }
        }
    }
    (seen, wrong)
}

/// Series of edits on chains, loose and in groups. Right, refused and unlinked results, and those that are wrong.
fn series(rounds: u64) -> ([usize; 3], Vec<String>) {
    let (mut seen, mut wrong) = ([0; 3], vec![]);
    'rounds: for round in 0..rounds {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(round + 1) ^ 0x5bd1_e995;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 33) as usize % n
        };
        let (kind, at) = OUTLINES[next(OUTLINES.len())];
        let mut free: Vec<usize> = (0..at.len()).collect();
        let mut links = vec![];
        for _ in 0..2 + next(2) {
            let corner = free.swap_remove(next(free.len()));
            links.push(F(corner, 2.0 + next(3) as f64));
        }
        let k = next(links.len());
        let gone = |l: &Link| matches!(l, Link::Fillet(c, _) if hollow(at).contains(c));
        if next(3) == 0 && !links[k..].iter().any(gone) {
            links.insert(k, Link::Offset(1.5));
        }
        let mut c = Chain::new(kind, at, &links);
        let mut said = format!("round {round}, {kind:?} of {}, {links:?}", at.len());
        let mut now = Now::Right;
        for _ in 0..6 {
            let n = next(24);
            let r = if next(3) == 0 {
                let (was, steps) = (c.d.data().clone(), c.d.history().undo_len());
                let name = around(&mut c, n);
                said = format!("{said}, {name} ({n})");
                let r = c.look();
                r.and_then(|now| there_and_back(&mut c.d, &was, steps).map(|()| now))
            } else {
                let (name, edit) = EDITS[next(EDITS.len())];
                // a side can get too short for the corners rounded on it
                if name.contains("stretched") && said.contains("stretched") {
                    continue;
                }
                said = format!("{said}, {name} ({n})");
                done(&mut c, edit, n)
            };
            match r {
                Ok(n) => now = n,
                Err(e) => {
                    wrong.push(format!("{said}: {e}"));
                    continue 'rounds;
                }
            }
            if now != Now::Right {
                break;
            }
        }
        seen[now as usize] += 1;
    }
    (seen, wrong)
}

fn none_wrong(wrong: &[String]) {
    let shown: Vec<_> = wrong.iter().take(15).collect();
    assert!(wrong.is_empty(), "{} wrong: {shown:#?}", wrong.len());
}

/// For a run by hand with more rounds, and then with every case of [`matrix`].
fn rounds() -> Option<u64> {
    std::env::var("STACKED_ROUNDS").ok()?.parse().ok()
}

/// Two or three fillets of a different size on a drawn rectangle: what the reviews found, for all pairs of corners.
#[test]
fn a_fillet_on_another_ones_result_keeps_its_corner() {
    let edits = [
        "nothing",
        "the first mirrored",
        "reversed",
        "a width typed",
        "a node moved",
    ];
    let places = ["loose", "in a group", "in a mirrored group"];
    let (seen, wrong) = matrix(|kind, at, chain, place, edit| {
        (kind, at) == (Kind::Drawn, &RECT[..])
            && chain < 2
            && places.contains(&place)
            && edits.contains(&edit)
    });
    none_wrong(&wrong);
    assert_eq!(seen.len(), 30);
    for (what, [right, refused, unlinked]) in seen {
        // an offset that is drawn otherwise says nothing of the corner of the fillet on it
        let gone = match what.ends_with("a node moved") && !what.starts_with("fillets") {
            true => unlinked,
            false => 0,
        };
        assert_eq!([right, refused, unlinked], [12 - gone, 0, gone], "{what}");
    }
}

/// Fillets on fillets and on linked offsets, on every kind of outline, in every place and through every edit.
#[test]
fn a_fillet_on_a_linked_result_is_never_on_another_corner() {
    let mut k = 0;
    let (seen, wrong) = matrix(|_, _, _, _, _| {
        k += 1;
        rounds().is_some() || k % 211 == 0
    });
    for (what, n) in &seen {
        println!("{what}: {n:?}");
    }
    println!("wrong: {}", wrong.len());
    none_wrong(&wrong);
    // only moved nodes and a stretch can leave a corner that nothing tells
    let may =
        |what: &str| what.contains("moved") && what.contains("node") || what.contains("stretched");
    for (what, [_, refused, unlinked]) in seen {
        assert!(
            refused == 0 && (unlinked == 0 || may(&what)),
            "{what}: {refused} refused, {unlinked} unlinked"
        );
    }
}

#[test]
fn series_of_edits_never_move_a_fillet_to_another_corner() {
    let (seen, wrong) = series(rounds().unwrap_or(100));
    println!("right, refused, unlinked: {seen:?}, wrong: {}", wrong.len());
    none_wrong(&wrong);
}

/// The other shape of an open group is moved: a chain nobody touched keeps every point and number it had.
#[test]
fn a_chain_beside_an_edited_shape_stays_as_it_is() {
    let own = |c: &Chain| {
        let part = c.d.data().parts[0].clone();
        let loops = part.loops.into_iter().filter(|l| l.name != "other");
        (loops.collect::<Vec<_>>(), part.groups)
    };
    let chains = [
        [F(0, 3.0), F(1, 5.0), F(2, 2.0)],
        [F(0, 3.0), Link::Offset(1.5), F(1, 5.0)],
    ];
    let cases = OUTLINES
        .iter()
        .flat_map(|o| chains.iter().map(move |c| (o, c)));
    for ((kind, at), links) in cases.filter(|(o, _)| hollow(o.1).is_disjoint(&[1, 2].into())) {
        for way in 0..4 {
            let mut c = Chain::new(*kind, at, links);
            let l = shapes::new_rect([200.0, 20.0], [230.0, 40.0], 0.0, None);
            let other = modify::add_shape(&mut c.d, l).expect("adds").value;
            call(&mut c.d, other, "other");
            c.group();
            if way < 3 {
                around(&mut c, 0);
                if way > 0 {
                    around(&mut c, [8, 2][way - 1]);
                }
            } else {
                let top = c.all();
                let _ = curves::convert_to_curves(&mut c.d, &top, None);
                c.open(&mut |c| c.mirror(&c.all(), true)).expect("stays");
                modify::rotate(&mut c.d, &top, [100.0, 100.0], 30.0).expect("turns");
                c.turned([100.0, 100.0], 30.0);
            }
            let was = own(&c);
            c.open(&mut |c| {
                let other = Selection::from([c.id("other")]);
                modify::rotate(&mut c.d, &other, [250.0, 30.0], 90.0).expect("turns");
            })
            .expect("stays");
            assert!(own(&c) == was, "{kind:?} of {}, {links:?}, {way}", at.len());
        }
    }
}

/// The program goes round the corners that are picked, and up to the others.
#[test]
fn the_program_follows_the_corners_of_a_chain() {
    for name in [
        "a width typed",
        "the first mirrored",
        "all turned",
        "reversed",
    ] {
        let edit = EDITS.iter().find(|e| e.0 == name).expect("an edit").1;
        for (a, b) in [(0, 1), (1, 3), (2, 0), (3, 2)] {
            let mut c = Chain::new(Kind::Drawn, &RECT, &[F(a, 6.0), F(b, 5.0)]);
            PLACES[2].1(&mut c);
            assert_eq!(done(&mut c, edit, 5), Ok(Now::Right), "{name}");
            // the last result alone
            crate::commands::run(&mut c.d, None, |d| {
                for l in d.parts[0].loops.iter_mut().filter(|l| l.name != "1") {
                    l.ops.clear();
                }
            })
            .expect("cuts one");
            let made = crate::generate(c.d.data(), crate::Units::Metric).expect("a program");
            let (mut p, mut path) = ([f64::MAX; 2], vec![]);
            for line in made.gcode().lines() {
                for word in line.split_whitespace() {
                    let value = |axis| word.strip_prefix(axis).and_then(|v: &str| v.parse().ok());
                    p = [value('X').unwrap_or(p[0]), value('Y').unwrap_or(p[1])];
                }
                path.push(p);
            }
            let reach = |q: &Pt| {
                let far = path.iter().map(|p| (p[0] - q[0]).hypot(p[1] - q[1]));
                far.fold(f64::MAX, f64::min)
            };
            let reach: Vec<f64> = c.at.iter().map(reach).collect();
            // outside a sharp corner it stays the radius of the tool away, 1.6 mm
            for (k, far) in reach.iter().enumerate() {
                let round = *far < 1.2;
                assert_eq!(round, k == a || k == b, "{name}, {a} {b}: {reach:?}");
            }
        }
    }
}
