//! The place of a fitted set of curve shapes: what is moved, mirrored or turned by quarters stays upright and where it was put, and a
//! small turn that is really there stays.
use crate::commands::{self, fit_joints::fit_selection, modify, project::set_stock};
use crate::document::Document;
use crate::fit_joints::Fit;
use crate::generators::fit_joints::{FitParams, SetGroup};
use crate::ids::ObjectId;
use crate::model::LoopData;
use crate::selection::Selection;
use crate::settings::{FieldContext, FieldValue, Values};
use crate::shapes::{self, drawn_as, Drawing, DrawnAs};
use crate::tools::{boxes, fingers, ShapeTool, ToolContext};

/// A 6 mm box of polylines with, as curves, a rounded plate, a mortise in it, a plate with a tab and an ellipse, all fitted. `at`: how
/// far (mm) from whole µm the curves were drawn; `lifted`: the box is of curves too; `press`: a press fit in the thickness of the design,
/// which leaves every shape as it was drawn.
struct Set {
    doc: Document,
    all: Selection,
    plate: ObjectId,
    mortise: ObjectId,
    tab: ObjectId,
}

fn set(at: f64, lifted: bool, press: bool) -> Set {
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    (f.data.stock.t, f.data.stock.w, f.data.stock.h) = (6.0, 1200.0, 1200.0);
    let mut doc = Document::new(f, String::new());
    let mut v = Values::defaults(boxes::BOX.descriptor().fields);
    for (k, x) in [
        (boxes::WIDTH, 160.0),
        (boxes::DEPTH, 120.0),
        (boxes::HEIGHT, 100.0),
        (boxes::FINGER, 12.0),
    ] {
        let ctx = FieldContext::default();
        v.set(k, FieldValue::Length(x), &ctx).unwrap();
    }
    let plan = boxes::BOX.plan(&ToolContext::of(&doc), &v).unwrap();
    commands::tools::commit(&mut doc, &plan).unwrap();
    if lifted {
        commands::run(&mut doc, None, |d| {
            d.groups.clear();
            for l in &mut d.loops {
                l.grp = None;
                l.lift_native().unwrap();
            }
        })
        .unwrap();
    }
    // not all by the same part of a µm: no size is a whole number of them either
    let p = |x: f64, y: f64| [x, y].map(|v| v + at * (1.0 + v * 1e-5));
    let tab = [
        (800.0, 0.0),
        (900.0, 0.0),
        (900.0, 60.0),
        (860.0, 60.0),
        (860.0, 66.0),
        (840.0, 66.0),
        (840.0, 60.0),
        (800.0, 60.0),
    ];
    let drawn = [
        Drawing::Rect {
            a: p(600.0, 0.0),
            b: p(700.0, 60.0),
            radius: 7.0,
        },
        Drawing::Rect {
            a: p(630.0, 30.0),
            b: p(650.0, 36.0),
            radius: 0.0,
        },
        Drawing::Line {
            points: tab.map(|(x, y)| p(x, y)).to_vec(),
            closed: true,
        },
        Drawing::Ellipse {
            a: p(950.0, 0.0),
            b: p(1000.0, 30.0),
        },
    ];
    let [plate, mortise, tab, _] = drawn.map(|x| {
        let l = x.shape().expect("draws");
        modify::add_shape(&mut doc, l).unwrap().value
    });
    let all: Selection = doc.data().loops.iter().map(|l| l.id).collect();
    let mut params = FitParams::default();
    if press {
        params.groups = vec![SetGroup {
            fit: Fit::Press,
            ..SetGroup::default()
        }];
    }
    fit_selection(&mut doc, &all, &params)
        .unwrap()
        .value
        .expect("fits");
    Set {
        doc,
        all,
        plate,
        mortise,
        tab,
    }
}

impl Set {
    fn shape(&self, id: ObjectId) -> &LoopData {
        self.doc.data().loops.iter().find(|l| l.id == id).unwrap()
    }

    /// Fitted again for another stock; the set is still one.
    fn thick(&mut self, t: f64) {
        let mut s = self.doc.data().stock.clone();
        s.t = t;
        assert_eq!(set_stock(&mut self.doc, s, false).unwrap().value, None);
        assert!(self.doc.data().groups.iter().any(|g| g.generated.is_some()));
    }

    fn shift(&mut self, by: [f64; 2]) {
        commands::translate_selection(&mut self.doc, &self.all, by[0], by[1]).unwrap();
    }

    fn each(&mut self, f: impl Fn(&mut LoopData)) {
        commands::edit_shapes(&mut self.doc, None, &self.all, false, f).unwrap();
    }

    /// The rectangles are upright, and stay rectangles when they get a radius and are stretched one way; the plate with the tab has
    /// square sides.
    fn is_upright(&self, what: &str) {
        for id in [self.plate, self.mortise] {
            let l = self.shape(id);
            let is = drawn_as(l);
            assert!(
                matches!(is, Some(DrawnAs::Rect { upright: true, .. })),
                "{what}: {is:?}, {:?}",
                l.primitive()
            );
            assert!(fingers::has_rect(self.doc.data(), &Selection::from([id])));
            let mut l = l.clone();
            shapes::set_corner_radius(&mut l, 2.0);
            shapes::scale_about(&mut l, 0.0, 0.0, 1.5, 1.0);
            assert_eq!(shapes::corner_radius(&l), Some(2.0), "{what}");
        }
        let c = self.shape(self.tab).native().expect("a curve").contour();
        for k in 0..c.segs.len() {
            let (a, b) = (c.seg_from(k), c.segs[k].to());
            let off = (a[0] - b[0]).abs().min((a[1] - b[1]).abs());
            assert!(off < 1e-9, "{what}: a side is {off:e} mm out of square");
        }
    }

    fn mortise_nodes(&self) -> Vec<[f64; 2]> {
        nodes_of(self.shape(self.mortise))
    }
}

fn nodes_of(l: &LoopData) -> Vec<[f64; 2]> {
    let c = l.native().expect("a curve").contour();
    (0..c.segs.len()).map(|k| c.seg_from(k)).collect()
}

fn farthest(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    let near = |p: &[f64; 2]| {
        let d = b.iter().map(|q| (p[0] - q[0]).hypot(p[1] - q[1]));
        d.fold(f64::INFINITY, f64::min)
    };
    a.iter().map(near).fold(0.0, f64::max)
}

const INCH: f64 = 25.4;

#[test]
fn a_set_moved_by_part_of_a_micrometre_stays_upright() {
    for lifted in [false, true] {
        for at in [0.0, 0.79375, 1.0 / 3.0] {
            for by in [[INCH / 32.0, 0.0], [31.0 / 3.0, INCH * 7.0 / 32.0]] {
                for press in [false, true] {
                    let mut s = set(at, lifted, press);
                    s.shift(by);
                    s.thick(9.0);
                    s.is_upright(&format!(
                        "lifted {lifted}, press {press}, drawn at {at}, moved {by:?}"
                    ));
                }
            }
        }
    }
}

/// Moves, mirrors and quarter turns between the fits: the set stays upright, and it is where the same moves put a copy of the shape
/// that no fit touched.
#[test]
fn a_set_fitted_many_times_stays_upright_and_in_place() {
    for (at, near) in [(0.0, 1e-7), (0.79375, 2e-3)] {
        let mut s = set(at, false, false);
        let mut copy = s.shape(s.mortise).clone();
        for round in 0..24 {
            let by = [INCH / 64.0, -31.0 / 3.0];
            let step = |l: &mut LoopData| match round % 4 {
                0 => shapes::translate(l, by[0], by[1]),
                1 => shapes::rotate_about(l, 500.0 + by[0], 400.0, 90.0),
                2 => shapes::mirror_x(l, 500.0 + by[1]),
                _ => shapes::mirror_y(l, 400.0 + by[0]),
            };
            s.each(step);
            step(&mut copy);
            s.thick(if round % 2 == 0 { 9.0 } else { 6.0 });
            s.is_upright(&format!("drawn at {at}, round {round}"));
        }
        let off = farthest(&s.mortise_nodes(), &nodes_of(&copy));
        assert!(off < near, "drawn at {at}: {off:e} mm away");
    }
}

/// Moves that are less than half a µm leave the polylines where they are and move the curves: that is no turn.
#[test]
fn many_small_moves_do_not_turn_a_set() {
    for at in [0.0, 1.0 / 3.0] {
        let mut s = set(at, false, false);
        for _ in 0..14 {
            s.shift([0.0, 0.0004]);
        }
        s.thick(9.0);
        s.is_upright(&format!("moved at once, drawn at {at}"));
        let y = |s: &Set| shapes::bbox(s.shape(s.tab)).unwrap()[1];
        let was = y(&s);
        for k in 0..10 {
            s.shift([0.0, 0.0004]);
            s.thick(if k % 2 == 0 { 6.0 } else { 9.0 });
            s.is_upright(&format!("moved and fitted {k}, drawn at {at}"));
        }
        assert!((y(&s) - was - 0.004).abs() < 0.0011, "{} {was}", y(&s));
    }
}

#[test]
fn a_set_that_was_turned_a_little_keeps_its_turn() {
    for at in [0.0, 1.0 / 3.0] {
        for (turn, press) in [0.0006, 0.004, 0.1, 30.0, 90.004]
            .into_iter()
            .flat_map(|t| [(t, false), (t, true)])
        {
            let mut s = set(at, false, press);
            s.each(|l| shapes::rotate_about(l, 500.0, 300.0, turn));
            for t in [9.0, 6.0, 9.0] {
                s.thick(t);
            }
            for id in [s.plate, s.mortise] {
                let p = *s.shape(id).primitive().expect("still a rectangle");
                let off = (p.turn_deg() - turn).rem_euclid(90.0);
                let off = off.min(90.0 - off);
                assert!(
                    off < 1e-9,
                    "drawn at {at}, press {press}, turned {turn}: {p:?}"
                );
            }
            // turned back it is upright again
            s.each(|l| shapes::rotate_about(l, 500.0, 300.0, -turn));
            s.thick(6.0);
            s.is_upright(&format!("drawn at {at}, turned {turn} and back"));
        }
    }
}

/// The polylines of a set go in whole µm and its curves do not. That is no turn either, so a rectangle among the polylines stays one.
#[test]
fn a_polyline_rectangle_in_a_moved_set_stays_one() {
    let mut s = set(0.0, false, false);
    let mut f = shapes::blank_project();
    f.data.stock = s.doc.data().stock.clone();
    f.data.loops = s.doc.data().loops.clone();
    f.data
        .loops
        .retain(|l| !l.is_native() || drawn_as(l) == Some(DrawnAs::Ellipse) || l.id == s.plate);
    for l in &mut f.data.loops {
        l.grp = None;
        if l.id == s.plate {
            *l = LoopData {
                id: l.id,
                ..shapes::new_rect([600.0, 0.0], [700.0, 60.0], 0.0, None)
            };
        }
    }
    let mut mortise = shapes::new_rect([630.0, 30.0], [650.0, 36.0], 0.0, None);
    mortise.id = s.mortise;
    f.data.loops.push(mortise);
    s.all = f.data.loops.iter().map(|l| l.id).collect();
    s.doc = Document::new(f, String::new());
    let r = fit_selection(&mut s.doc, &s.all, &FitParams::default()).unwrap();
    r.value.expect("fits");
    assert_eq!(
        s.doc.data().loops.iter().filter(|l| l.is_native()).count(),
        1
    );
    for _ in 0..3 {
        s.shift([INCH / 32.0, INCH / 64.0]);
    }
    s.thick(9.0);
    for id in [s.plate, s.mortise] {
        assert!(shapes::is_rect(s.shape(id)) && !s.shape(id).is_native());
    }
}

/// A fit leaves an ellipse as it was drawn, so in a set that was moved and turned it stays the same curve to the last digit.
#[test]
fn an_untouched_curve_in_a_moved_set_stays_a_curve() {
    let mut s = set(1.0 / 3.0, false, false);
    let round = |l: &&LoopData| matches!(drawn_as(l), Some(DrawnAs::Ellipse));
    let id = s.doc.data().loops.iter().find(round).expect("drawn").id;
    for by in [0.0, 90.0, 30.0] {
        s.shift([INCH / 32.0, 31.0 / 3.0]);
        s.each(|l| shapes::rotate_about(l, 500.0, 300.0, by));
        let was = s.shape(id).clone();
        assert!(was.primitive().is_some());
        for t in [9.0, 6.0] {
            s.thick(t);
            assert_eq!(s.shape(id), &was, "turned by {by}, {t} mm");
        }
    }
}
