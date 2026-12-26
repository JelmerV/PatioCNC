//! Curves everywhere AC2a: native drawing shapes, their records and lifted polylines, from outside the crate. A record is saved and
//! undone and changes nothing that is cut; a lifted polyline gives the program it gave; a native rectangle takes Finger joint as a legacy
//! one does; random edits keep a record and its outline one.
use patiocnc_core::commands::{self, curves};
use patiocnc_core::curve::primitive::PrimitiveValue as Value;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, Drawing, LinkedOffset, OffsetSide};
use patiocnc_core::tools::{fingers, ShapeTool, ToolContext};
use patiocnc_core::{generate, load_project, machines, post, save_project, stale, toolpath, Units};

type Pt = [f64; 2];

fn blank() -> Document {
    let mut f = shapes::blank_project();
    f.data.loops.clear();
    f.data.stock.w = 600.0;
    f.data.stock.h = 400.0;
    Document::new(f, String::new())
}

fn drawings() -> Vec<Drawing> {
    let star = |x, ratio| Drawing::Polygon {
        centre: [x, 120.0],
        radius: 22.0,
        angle: 0.7,
        corners: 6,
        ratio,
    };
    vec![
        Drawing::Rect {
            a: [10.0, 10.0],
            b: [70.0, 50.0],
            radius: 7.5,
        },
        Drawing::Ellipse {
            a: [90.0, 10.0],
            b: [150.0, 50.0],
        },
        star(40.0, None),
        star(120.0, Some(0.5)),
        Drawing::Circle {
            centre: [200.0, 40.0],
            radius: 15.0,
        },
    ]
}

/// Every drawing cut in another way, with a linked offset of the first.
fn design() -> (Document, Vec<ObjectId>) {
    let mut d = blank();
    let kinds = [OpKind::Outside, OpKind::Pocket, OpKind::VCarve];
    let mut ids = vec![];
    for (k, drawing) in drawings().iter().enumerate() {
        let id = curves::add_drawn(&mut d, drawing).expect("adds").value;
        commands::add_operation(&mut d, &Selection::from([id]), kinds[k % 3]).expect("cuts");
        ids.push(id);
    }
    let offset = Feature::Offset {
        offset: LinkedOffset {
            source: ids[0],
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    let made = commands::linked::put(&mut d, None, offset, None).expect("applies");
    made.value.expect("a linked offset");
    (d, ids)
}

fn keys(d: &ProjectData) -> Vec<toolpath::OpKey> {
    let mut m = d.machine_or_default().into_owned();
    machines::normalize(&mut m);
    toolpath::op_keys(d, &m, Units::Metric)
}

fn program(d: &ProjectData, units: Units) -> String {
    generate(d, units).expect("generates").gcode()
}

#[test]
fn a_record_alone_changes_the_file_and_nothing_that_is_cut() {
    let (mut d, ids) = design();
    let with = d.data().clone();
    let text = save_project(d.file()).expect("saves");
    assert_eq!(text.matches("\"pr\"").count(), ids.len());
    let n = curves::convert_to_paths(&mut d, &ids.iter().copied().collect()).expect("converts");
    assert_eq!(n.value, ids.len());
    let without = d.data().clone();
    assert!(!save_project(d.file()).expect("saves").contains("\"pr\""));
    assert_eq!(keys(&with), keys(&without));
    assert!(stale::stale_ops(&with, &without).is_empty());
    assert_eq!(with.groups, without.groups);
    for (a, b) in with.loops.iter().zip(&without.loops) {
        assert_eq!(a.pts, b.pts);
    }
    for units in [Units::Metric, Units::Imperial] {
        assert!(program(&with, units) == program(&without, units));
    }
    d.undo(Scope::All).expect("undo");
    assert_eq!(d.data().loops, with.loops);
    let back = load_project(&text).expect("opens");
    assert_eq!(back.data.loops, with.loops);
}

/// What is linked to a shape follows when that becomes a curve, a path or another size: the program is never one of the old outline.
#[test]
fn a_linked_offset_follows_every_conversion() {
    let mut d = blank();
    let l = shapes::new_circle([60.0, 60.0], 40.0, None);
    let id = commands::modify::add_shape(&mut d, l).unwrap().value;
    let one = Selection::from([id]);
    let offset = LinkedOffset {
        source: id,
        distance_mm: 2.0,
        side: OffsetSide::Inside,
    };
    let made = commands::linked::put(&mut d, None, Feature::Offset { offset }, None);
    made.expect("applies").value.expect("a linked offset");
    let inner = d.data().loops.iter().find(|l| l.id != id).unwrap().id;
    commands::add_operation(&mut d, &Selection::from([inner]), OpKind::Outside).unwrap();
    type Edit = fn(&mut Document, &Selection);
    let edits: [(f64, Edit); 3] = [
        (80.0, |d, s| {
            let r = curves::convert_to_curves(d, s, None).expect("converts");
            assert_eq!(r.value.shapes, 1);
        }),
        (50.0, |d, s| {
            let n = curves::set_primitive_value(d, s, Value::Width(50.0), false);
            assert_eq!(n.expect("sets").value, 1);
        }),
        (50.0, |d, s| {
            assert_eq!(curves::convert_to_paths(d, s).expect("converts").value, 1);
        }),
    ];
    for (width, edit) in edits {
        edit(&mut d, &one);
        let l = d.data().loops.iter().find(|l| l.id == inner).unwrap();
        let b = shapes::bbox(l).expect("an outline");
        assert!((b[2] - b[0] - (width - 4.0)).abs() < 0.03, "{b:?}");
        assert!(!program(d.data(), Units::Metric).is_empty());
    }
}

/// The places the tool goes to at cutting depth, from the X and Y words of the program.
fn places(gcode: &str) -> Vec<Pt> {
    let (mut at, mut out) = ([0.0f64; 2], vec![]);
    for line in gcode
        .lines()
        .map(|l| l.split(['(', ';']).next().unwrap_or(""))
    {
        let mut moved = false;
        for w in line.split_whitespace() {
            let axis = match w.as_bytes()[0] {
                b'X' => 0,
                b'Y' => 1,
                _ => continue,
            };
            at[axis] = w[1..].parse().expect("a number");
            moved = true;
        }
        if moved {
            out.push(at);
        }
    }
    out
}

fn farthest(from: &[Pt], path: &[Pt]) -> f64 {
    let to_path = |p: &Pt| {
        let on = |w: &[Pt]| {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = ((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1]) / l2.max(1e-12);
            let t = t.clamp(0.0, 1.0);
            (p[0] - w[0][0] - t * d[0]).hypot(p[1] - w[0][1] - t * d[1])
        };
        path.windows(2).map(on).fold(f64::INFINITY, f64::min)
    };
    from.iter().map(to_path).fold(0.0, f64::max)
}

/// The path of a lifted polyline is the one of the polyline within what `docs/plans/all-curves-figures.md` found: an accuracy on
/// each side. Gouge and excess of lifted lines are held in `all_curves_baseline`.
#[test]
fn a_lifted_polyline_is_cut_as_it_was() {
    let zigzag = [[10.0, 10.0], [83.123, 17.4], [70.0, 60.0], [41.5, 33.333]];
    let shapes = [
        shapes::new_poly(&zigzag, true, None).unwrap(),
        shapes::new_rect([10.0, 10.0], [90.0, 60.0], 0.0, None),
        shapes::new_rect([10.0, 10.0], [90.0, 60.0], 9.0, None),
        shapes::new_ellipse([10.0, 10.0], [90.0, 60.0], None),
        shapes::new_circle([50.0, 50.0], 30.0, None),
    ];
    for (k, l) in shapes.into_iter().enumerate() {
        for kind in [OpKind::Outside, OpKind::Pocket] {
            let mut d = blank();
            let id = commands::modify::add_shape(&mut d, l.clone())
                .unwrap()
                .value;
            commands::add_operation(&mut d, &Selection::from([id]), kind).unwrap();
            commands::scripted::run(&mut d, None, |d| {
                let m = d.machine.get_or_insert_with(Default::default);
                machines::set_prop(m, "arcs", post::PropValue::Bool(false));
            })
            .unwrap();
            let was = program(d.data(), Units::Metric);
            let r = curves::convert_to_curves(&mut d, &Selection::from([id]), None).unwrap();
            assert_eq!(r.value.shapes, 1);
            let is = program(d.data(), Units::Metric);
            let (a, b) = (places(&was), places(&is));
            if kind == OpKind::Outside {
                let off = farthest(&a, &b).max(farthest(&b, &a));
                assert!(off < 0.02, "shape {k}: {off}");
            }
            let deepest = |g: &str| {
                let z = g.split_whitespace().filter_map(|w| w.strip_prefix('Z'));
                z.filter_map(|z| z.parse::<f64>().ok())
                    .fold(f64::INFINITY, f64::min)
            };
            let off = (deepest(&was) - deepest(&is)).abs();
            assert!(off < 0.02, "shape {k}, {kind:?}: {off} deeper or less deep");
        }
    }
}

#[test]
fn finger_joint_takes_a_native_rectangle_as_a_legacy_one() {
    let cut = |turn: f64, native: bool| {
        let mut d = blank();
        let (a, b) = ([20.0, 30.0], [140.0, 110.0]);
        let mut l = if native {
            Drawing::Rect { a, b, radius: 0.0 }.shape().expect("draws")
        } else {
            shapes::new_rect(a, b, 0.0, None)
        };
        if turn != 0.0 {
            shapes::rotate_about(&mut l, 80.0, 70.0, turn);
        }
        let id = commands::modify::add_shape(&mut d, l).unwrap().value;
        d.set_selection(Selection::from([id]));
        let mut v = Values::defaults(fingers::FINGERS.descriptor().fields);
        let tools = d.data().tools.clone();
        v.set(
            fingers::WIDTH,
            FieldValue::Length(15.0),
            &FieldContext { tools: &tools },
        )
        .expect("a setting");
        fingers::FINGERS
            .plan(&ToolContext::of(&d), &v)
            .ok()
            .map(|plan| {
                commands::tools::commit(&mut d, &plan).expect("applies");
                d.data().loops.clone()
            })
    };
    let points = |v: Option<Vec<LoopData>>| {
        v.map(|v| v.into_iter().map(|l| (l.pts, l.fj)).collect::<Vec<_>>())
    };
    let legacy = points(cut(0.0, false)).expect("cuts");
    assert!(legacy.iter().all(|l| l.1.is_some()));
    assert_eq!(points(cut(0.0, true)), Some(legacy));
    // its box is not the rectangle any more
    assert_eq!(points(cut(30.0, true)), points(cut(30.0, false)));
}

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n - 1)
    }
}

/// Whatever is done to drawn shapes, a record builds the outline beside it: the file opens again with the same shapes, and Undo goes
/// all the way back.
#[test]
fn random_edits_keep_record_and_outline_one() {
    let mut kept = 0;
    for seed in 1..=60u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut d = blank();
        for drawing in drawings() {
            curves::add_drawn(&mut d, &drawing).expect("adds");
        }
        let began = d.data().loops.clone();
        let steps = d.history().undo_len();
        for _ in 0..12 {
            let all: Vec<ObjectId> = d.data().loops.iter().map(|l| l.id).collect();
            let sel = Selection::from([all[r.below(all.len())], all[r.below(all.len())]]);
            let v = 5.0 + 60.0 * r.unit();
            let turn = [90.0, 180.0, 37.0, -11.3][r.below(4)];
            let (x, y) = (0.5 + r.unit(), 0.5 + r.unit());
            let mut each = |f: &dyn Fn(&mut LoopData)| {
                commands::edit_shapes(&mut d, None, &sel, false, f).expect("edits");
            };
            match r.below(9) {
                0 => each(&|l| shapes::translate(l, v, -v)),
                1 => each(&|l| shapes::rotate_about(l, 100.0, 90.0, turn)),
                2 => each(&|l| shapes::mirror_x(l, v)),
                3 => each(&|l| shapes::mirror_y(l, v)),
                4 => each(&|l| shapes::scale_about(l, 50.0, 50.0, x, y)),
                5 => each(&|l| shapes::scale_about(l, 50.0, 50.0, x, x)),
                6 => drop(curves::reverse_curves(&mut d, &sel).expect("reverses")),
                7 => {
                    let v = [Value::Width(v), Value::Height(v), Value::Radius(v / 8.0)][r.below(3)];
                    curves::set_primitive_value(&mut d, &sel, v, false).expect("sets");
                }
                _ => {
                    let id = *sel.iter().next().expect("one");
                    let c = curves::shape_to_edit(&d, id).expect("a curve");
                    let c = c.native().expect("a curve").contour();
                    let p = c.segs[0].to();
                    let c = c.with_node(1, [p[0] + 1.0, p[1] + 1.0]).expect("moves");
                    curves::set_contour(&mut d, id, c, false).expect("sets");
                }
            }
        }
        for l in &d.data().loops {
            let n = l.native().expect("still a curve");
            if let Some(p) = n.primitive() {
                kept += 1;
                assert!(
                    p.matches(n.contour(), n.error_bound()),
                    "seed {seed}: {p:?}"
                );
            }
        }
        let text = save_project(d.file()).expect("saves");
        let back = load_project(&text).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(back.data.loops, d.data().loops, "seed {seed}");
        while d.history().undo_len() > steps {
            d.undo(Scope::All).expect("undo");
        }
        assert_eq!(d.data().loops, began, "seed {seed}");
    }
    assert!(kept > 60, "{kept} records left");
}
