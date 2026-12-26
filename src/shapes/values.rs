//! The values the selected shapes were drawn with, for the inspector: read here, changed by
//! `commands::curves::set_primitive_value` (curves everywhere AC2a, decision AD3).
use super::drawn::{drawn_as, DrawnAs};
use crate::curve::primitive::{Form, Primitive, MIN_SIZE_MM};
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::why;

/// What all the selected shapes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnKind {
    Rect,
    /// A circle or an ellipse.
    Round,
    Polygon,
    Star,
    /// An outline that keeps no values of its own.
    Path,
}

/// A value of the selected shapes: the first one's, and whether another has a different one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OfAll<T> {
    pub first: T,
    pub mixed: bool,
}

/// What the inspector shows of the shapes selected, all of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnValues {
    pub kind: DrawnKind,
    /// The turn (degrees) of a single shape whose sides are not along the axes of the drawing: the smallest one from where they are.
    pub turned: Option<f64>,
    /// The width and height of that shape along its own sides (mm): its box on the drawing has others.
    pub size: Option<[f64; 2]>,
    /// Whether that width is the height of its record, and the other way round: a star with a corner up is a record turned by 90°.
    pub swapped: bool,
    /// The corner radius (mm) of rectangles, 0 for sharp corners.
    pub radius: Option<OfAll<f64>>,
    /// The corners of polygons, the points of stars.
    pub corners: Option<OfAll<u32>>,
    /// The inner radius of stars as a part of the outer one.
    pub ratio: Option<OfAll<f64>>,
    /// Why none of them can be changed now, untranslated.
    pub off: Option<&'static str>,
}

/// The values the loose shapes `sel` were drawn with. `None` for a selection with a group or a drill point in it, or with shapes of
/// different kinds: those have no value in common to change. Several plain paths have nothing to say either.
pub fn drawn_values(d: &ProjectData, sel: &Selection) -> Option<DrawnValues> {
    let shapes: Vec<&LoopData> = d.loops.iter().filter(|l| sel.contains(&l.id)).collect();
    if shapes.is_empty() || shapes.len() != sel.len() || shapes.iter().any(|l| l.pt.is_some()) {
        return None;
    }
    let kind = kind_of(shapes[0]);
    if shapes.iter().any(|l| kind_of(l) != kind) || kind == DrawnKind::Path && shapes.len() > 1 {
        return None;
    }
    let one = (shapes.len() == 1).then(|| shapes[0].primitive()).flatten();
    let turned = one.filter(|p| !p.is_upright() && drawn_as(shapes[0]) != Some(DrawnAs::Circle));
    let own = turned.map(own_sides);
    let polygon = |l: &LoopData| match drawn_as(l) {
        Some(DrawnAs::Polygon { corners, ratio }) => Some((corners, ratio)),
        _ => None,
    };
    Some(DrawnValues {
        kind,
        turned: own.map(|o| o.0),
        size: own.map(|o| o.1),
        swapped: own.is_some_and(|o| o.2),
        radius: of_all(&shapes, super::corner_radius),
        corners: of_all(&shapes, |l| polygon(l).map(|p| p.0)),
        ratio: of_all(&shapes, |l| polygon(l)?.1),
        off: why::editable(d, sel)
            .or_else(|| shapes.iter().find_map(|l| why::made_from_settings(d, l))),
    })
}

/// The turn (degrees) and size of `p` along its own sides, and whether the size is the other way round than in the record. Half a turn
/// or a mirror gives the same sides. A polygon or star is upright with a corner up as well as to the right, so it is turned by 45° at
/// most; which side of a rectangle or an ellipse is the width does not change with its turn.
fn own_sides(p: &Primitive) -> (f64, [f64; 2], bool) {
    let half = p.turn_deg().rem_euclid(180.0);
    let turn = if half > 90.0 { half - 180.0 } else { half };
    let [w, h] = p.extent();
    if matches!(p.form(), Form::Polygon { .. }) && turn.abs() > 45.0 {
        return (turn - 90.0 * turn.signum(), [h, w], true);
    }
    (turn, [w, h], false)
}

/// How many of the rectangles `sel` could not have the corner radius `typed` (mm) and have the largest that fits.
pub fn radius_held(d: &ProjectData, sel: &Selection, typed: f64) -> usize {
    let held = |p: &Primitive| match p.form() {
        Form::Rect { radius } => {
            let [w, h] = p.extent();
            typed - radius >= MIN_SIZE_MM && w.min(h) / 2.0 - radius < MIN_SIZE_MM
        }
        _ => false,
    };
    let shapes = d.loops.iter().filter(|l| sel.contains(&l.id));
    shapes
        .filter_map(|l| l.primitive())
        .filter(|p| held(p))
        .count()
}

fn kind_of(l: &LoopData) -> DrawnKind {
    match drawn_as(l) {
        Some(DrawnAs::Rect { .. }) => DrawnKind::Rect,
        Some(DrawnAs::Circle | DrawnAs::Ellipse) => DrawnKind::Round,
        Some(DrawnAs::Polygon { ratio: None, .. }) => DrawnKind::Polygon,
        Some(DrawnAs::Polygon { .. }) => DrawnKind::Star,
        None => DrawnKind::Path,
    }
}

/// The value `of` has for every one of the shapes.
fn of_all<T: Copy + PartialEq>(
    shapes: &[&LoopData],
    of: impl Fn(&LoopData) -> Option<T>,
) -> Option<OfAll<T>> {
    let all: Vec<T> = shapes.iter().map(|l| of(l)).collect::<Option<_>>()?;
    let first = *all.first()?;
    let mixed = all.iter().any(|v| *v != first);
    Some(OfAll { first, mixed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::primitive::PrimitiveValue as Value;
    use crate::ids::OperationId;
    use crate::shapes::{self, Drawing};

    fn project(shapes: Vec<LoopData>) -> (ProjectData, Selection) {
        let mut d = shapes::blank_project().data;
        d.loops = shapes;
        crate::ids::normalize(&mut d);
        let sel = d.loops.iter().map(|l| l.id).collect();
        (d, sel)
    }

    fn rect(x: f64, radius: f64) -> LoopData {
        let (a, b) = ([x, 0.0], [x + 40.0, 20.0]);
        Drawing::Rect { a, b, radius }.shape().unwrap()
    }

    fn polygon(corners: u32, ratio: Option<f64>, angle: f64) -> LoopData {
        let (centre, radius) = ([50.0, 50.0], 20.0);
        let p = Drawing::Polygon {
            centre,
            radius,
            angle,
            corners,
            ratio,
        };
        p.shape().unwrap()
    }

    #[test]
    fn shapes_of_one_kind_share_their_values() {
        let (d, sel) = project(vec![rect(0.0, 3.0), rect(60.0, 3.0)]);
        let v = drawn_values(&d, &sel).unwrap();
        assert_eq!((v.kind, v.off, v.size), (DrawnKind::Rect, None, None));
        let same = OfAll {
            first: 3.0,
            mixed: false,
        };
        assert_eq!(v.radius, Some(same));
        // a legacy one counts as what it was drawn as
        let old = shapes::new_rect([0.0, 40.0], [30.0, 60.0], 5.0, OperationId::from_wire(1));
        let (d, sel) = project(vec![rect(0.0, 3.0), old]);
        assert!(drawn_values(&d, &sel).unwrap().radius.unwrap().mixed);
        let (d, sel) = project(vec![polygon(5, Some(0.4), 0.0), polygon(7, Some(0.4), 0.0)]);
        let v = drawn_values(&d, &sel).unwrap();
        assert_eq!((v.kind, v.radius), (DrawnKind::Star, None));
        assert!(v.corners.unwrap().mixed && !v.ratio.unwrap().mixed);
    }

    #[test]
    fn different_kinds_and_drill_points_have_no_value_in_common() {
        let (star, hex) = (polygon(5, Some(0.4), 0.0), polygon(6, None, 0.0));
        for other in [star, hex.clone(), shapes::new_point([5.0, 5.0], None)] {
            let (d, sel) = project(vec![rect(0.0, 3.0), other]);
            assert_eq!(drawn_values(&d, &sel), None);
        }
        let mut path = hex;
        assert!(path.drop_primitive());
        let (d, sel) = project(vec![path.clone()]);
        let v = drawn_values(&d, &sel).unwrap();
        assert_eq!((v.kind, v.radius, v.corners), (DrawnKind::Path, None, None));
        let (d, sel) = project(vec![path.clone(), path]);
        assert_eq!(drawn_values(&d, &sel), None);
    }

    #[test]
    fn a_turned_shape_has_a_size_of_its_own() {
        let mut l = rect(0.0, 0.0);
        shapes::rotate_about(&mut l, 20.0, 10.0, 30.0);
        let (d, sel) = project(vec![l]);
        let v = drawn_values(&d, &sel).unwrap();
        let [w, h] = v.size.unwrap();
        assert!((w - 40.0).abs() < 1e-9 && (h - 20.0).abs() < 1e-9);
        assert!((v.turned.unwrap() - 30.0).abs() < 1e-9);
        // its width is that along its side, and changing it keeps the turn
        let p = d.loops[0].primitive().unwrap();
        let wider = p.with(Value::Width(50.0)).unwrap();
        assert_eq!((wider.extent()[0], wider.turn_deg()), (50.0, p.turn_deg()));
        // a circle has no sides to be along
        let c = Drawing::Circle {
            centre: [20.0, 10.0],
            radius: 5.0,
        };
        let mut l = c.shape().unwrap();
        shapes::rotate_about(&mut l, 0.0, 0.0, 30.0);
        let (d, sel) = project(vec![l]);
        assert_eq!(drawn_values(&d, &sel).unwrap().size, None);
    }

    /// The turn is the smallest from where its sides are along the axes, and its width is the one it had there.
    #[test]
    fn the_turn_shown_is_the_smallest() {
        let up = std::f64::consts::FRAC_PI_2;
        let mirrored = {
            let mut l = rect(0.0, 0.0);
            shapes::mirror_x(&mut l, 0.0);
            l
        };
        for (l, by, turn) in [
            (rect(0.0, 0.0), 30.0, 30.0),
            (rect(0.0, 0.0), 120.0, -60.0),
            (rect(0.0, 0.0), 350.0, -10.0),
            (mirrored, 30.0, 30.0),
            (polygon(6, Some(0.5), up), 30.0, 30.0),
            (polygon(6, Some(0.5), up), -10.0, -10.0),
            (polygon(5, None, up), 10.0, 10.0),
            (polygon(5, None, 0.0), 10.0, 10.0),
            (polygon(5, None, 0.0), 80.0, -10.0),
        ] {
            let b = shapes::bbox(&l).unwrap();
            let (w, h) = (b[2] - b[0], b[3] - b[1]);
            let mut turned = l;
            shapes::rotate_about(&mut turned, 20.0, 10.0, by);
            let (d, sel) = project(vec![turned]);
            let v = drawn_values(&d, &sel).unwrap();
            let at = format!("{:?} by {by}", v.kind);
            assert!((v.turned.unwrap() - turn).abs() < 1e-6, "{at}: {v:?}");
            // turned back by the angle shown it is the drawn one, or lies on its side
            let size = v.size.unwrap();
            let want = if (by - turn).rem_euclid(180.0) == 0.0 {
                [w, h]
            } else {
                [h, w]
            };
            let near = (0..2).all(|k| (size[k] - want[k]).abs() < 0.002);
            assert!(near, "{at}: {size:?} {want:?}");
            let own = d.loops[0].primitive().unwrap().extent();
            assert_eq!(v.swapped, own != size, "{at}");
        }
    }

    #[test]
    fn a_radius_that_does_not_fit_is_counted() {
        let (mut d, sel) = project(vec![rect(0.0, 3.0), rect(60.0, 3.0), rect(120.0, 10.0)]);
        assert_eq!(radius_held(&d, &sel, 3.0), 0);
        shapes::set_corner_radius(&mut d.loops[0], 15.0);
        // the first and the third have 10; the second could have more than its 3
        assert_eq!(radius_held(&d, &sel, 15.0), 2);
        assert_eq!(radius_held(&d, &sel, 10.0), 0);
    }

    #[test]
    fn what_cannot_be_changed_says_why() {
        let (mut d, sel) = project(vec![rect(0.0, 0.0)]);
        d.loops[0].lock = true;
        assert_eq!(drawn_values(&d, &sel).unwrap().off, Some(why::LOCKED));
    }
}
