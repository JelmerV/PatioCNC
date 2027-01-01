//! The Trim and Extend tool: a click removes the part of a shape up to the nearest crossings, or runs an open end on to the next
//! shape (Extend, in the options bar).
use super::{CanvasEvent, Hooks, ToolFrame};
use crate::app::App;
use eframe::egui::{self, Color32, Stroke, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::LoopData;
use patiocnc_core::shapes;
use patiocnc_core::trim::TrimPlan;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key: |_, _| {},
    hover: |_, _, _, _| None,
    cursor: |_, _| None,
    cancel: |_| false,
    preview: |_, _, _, _, _| None,
    paint,
    hint: |app| {
        if app.canvas.shapes.trim_extend {
            tr("Click near an open end to run it on to the next shape")
        } else {
            tr("Click the part to remove, up to the nearest crossings")
        }
    },
};

/// The reach of a click, 8 pixels.
fn reach(app: &App) -> f64 {
    8.0 / app.canvas.scale as f64
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    if let (CanvasEvent::Click { .. }, Some(w)) = (e, f.hover) {
        let tol = reach(app);
        match trim_click(&mut app.doc, app.canvas.shapes.trim_extend, w, tol) {
            Ok(true) => app.after_doc_edit(),
            Ok(false) => {}
            Err(why) => app.say(crate::app::Level::Warning, tr(why).to_string()),
        }
    }
}

/// What a click here would do: the piece that goes in red, the run-on in green, or why nothing would happen.
fn paint(app: &App, painter: &egui::Painter, f: &ToolFrame, _: Option<[f64; 2]>) {
    let Some(w) = f.hover else { return };
    let to_s = |p: [f64; 2]| f.view.w2s(p);
    let hint = |m: &str| {
        painter.text(
            to_s(w) + Vec2::new(12.0, 14.0),
            egui::Align2::LEFT_TOP,
            m,
            egui::FontId::proportional(12.0),
            app.ui.theme.hud(),
        );
    };
    match trim_hover(app, w, reach(app)) {
        Some(TrimHover::Trim(_, plan)) => {
            painter.add(egui::Shape::line(
                plan.remove.iter().map(|q| to_s(*q)).collect(),
                Stroke::new(4.0_f32, Color32::from_rgb(220, 50, 47)),
            ));
        }
        Some(TrimHover::Extend(_, plan)) => {
            painter.line_segment(
                [to_s(plan.from), to_s(plan.to)],
                Stroke::new(3.0_f32, Color32::from_rgb(40, 160, 90)),
            );
            painter.circle_filled(to_s(plan.to), 4.0, Color32::from_rgb(40, 160, 90));
        }
        Some(TrimHover::Nothing) => {
            let m = if app.canvas.shapes.trim_extend {
                "nothing to run on to"
            } else {
                "nothing crosses here"
            };
            hint(m);
        }
        Some(TrimHover::Refused(why)) => hint(tr(why)),
        None => {}
    }
}

enum TrimHover {
    Trim(patiocnc_core::ids::ObjectId, Box<TrimPlan>),
    Extend(Box<LoopData>, patiocnc_core::trim::ExtendPlan),
    Nothing,
    /// The nearest shape is in a group that cannot be changed from outside, or cannot be trimmed here: why.
    Refused(&'static str),
}

/// What a click at `w` would trim or extend: the shape nearest the pointer (open ones only when extending).
fn trim_hover(app: &App, w: [f64; 2], tol: f64) -> Option<TrimHover> {
    trim_hover_doc(&app.doc, app.canvas.shapes.trim_extend, w, tol)
}

fn trim_hover_doc(
    doc: &crate::app::Document,
    trim_extend: bool,
    w: [f64; 2],
    tol: f64,
) -> Option<TrimHover> {
    let d = doc.data();
    let loops = &*patiocnc_core::commands::trim::in_view(doc);
    let own = d.loops.len();
    let (t, id) = loops
        .iter()
        .enumerate()
        .filter(|(_, l)| !shapes::is_point(l) && (!trim_extend || !l.closed()))
        // a hidden shape cannot be seen to be trimmed, and a locked one is not to be changed
        .filter(|(i, l)| {
            !d.shape_hidden(l)
                && !doc.loop_locked_ref(l)
                && (*i >= own || patiocnc_core::why::reshape(d, l).is_none())
        })
        .map(|(i, l)| (i, l.id, shapes::dist_to_loop(l, w)))
        .filter(|(_, _, d)| *d <= tol)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, id, _)| (i, id))?;
    let shape = match patiocnc_core::commands::trim::from_group(doc, id) {
        None => loops.get(t)?.clone(),
        Some(Ok(l)) => l,
        Some(Err(why)) => return Some(TrimHover::Refused(why)),
    };
    let plan = if trim_extend {
        patiocnc_core::trim::plan_extend(loops, t, w).map(|p| TrimHover::Extend(Box::new(shape), p))
    } else {
        use patiocnc_core::trim::{plan_trim, NoTrim};
        match plan_trim(&shape, loops, t, w) {
            Ok(p) => Some(TrimHover::Trim(shape.id, Box::new(p))),
            Err(NoTrim::Nothing) => None,
            Err(NoTrim::Refused(why)) => Some(TrimHover::Refused(why)),
        }
    };
    Some(plan.unwrap_or(TrimHover::Nothing))
}

/// Applies a Trim or Extend click directly to `doc`; returns `true` when the document changed, or why the shape cannot be changed.
fn trim_click(
    doc: &mut crate::app::Document,
    trim_extend: bool,
    w: [f64; 2],
    tol: f64,
) -> Result<bool, &'static str> {
    use patiocnc_core::commands::trim;
    let done = match trim_hover_doc(doc, trim_extend, w, tol) {
        Some(TrimHover::Trim(id, plan)) => trim::trim(doc, id, *plan),
        Some(TrimHover::Extend(l, plan)) => {
            trim::extend(doc, l.id, patiocnc_core::trim::extended_shape(&l, &plan))
        }
        Some(TrimHover::Refused(why)) => return Err(why),
        Some(TrimHover::Nothing) | None => return Ok(false),
    };
    Ok(done.is_ok_and(|o| o.changed.any()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Document;
    use crate::osnap::{find, Kind};
    use patiocnc_core::curve::{Contour, Pt};

    fn curve(c: Contour) -> LoopData {
        let mut l = LoopData::default();
        l.set_native(c, None).unwrap();
        l
    }

    fn line(a: Pt, b: Pt) -> LoopData {
        shapes::new_poly(&[a, b], false, None).unwrap()
    }

    /// A circle, a slot, a closed shape with cubics and a polyline, each crossed by lines, a circle and a cubic.
    fn crossed() -> Vec<Vec<LoopData>> {
        let slot = Contour::new([30.0, 30.0])
            .line([70.0, 30.0])
            .arc([70.0, 60.0], 1.0)
            .line([30.0, 60.0])
            .arc([30.0, 30.0], 1.0);
        let leaf = Contour::new([20.0, 40.0])
            .cubic([35.0, 5.0], [70.0, 10.0], [85.0, 45.0])
            .cubic([70.0, 80.0], [40.0, 85.0], [20.0, 40.0]);
        let ring = [[20.0, 20.0], [80.0, 22.0], [75.0, 70.0], [25.0, 66.0]];
        let shapes = [
            curve(Contour::circle_of([50.0, 45.0], 30.0).unwrap()),
            curve(slot.close().unwrap()),
            curve(leaf.close().unwrap()),
            shapes::new_poly(&ring, true, None).unwrap(),
        ];
        let beside = [
            line([10.0, 13.0], [95.0, 71.0]),
            line([44.123, 0.0], [51.0, 99.0]),
            curve(Contour::circle_of([78.0, 40.0], 17.0).unwrap()),
            curve(Contour::new([0.0, 52.0]).cubic([40.0, 20.0], [50.0, 90.0], [99.0, 50.0])),
        ];
        let with = |l: LoopData| [vec![l], beside.to_vec()].concat();
        shapes.into_iter().map(with).collect()
    }

    fn dist(a: Pt, b: Pt) -> f64 {
        (a[0] - b[0]).hypot(a[1] - b[1])
    }

    fn document(loops: &[LoopData]) -> Document {
        let mut file = shapes::blank_project();
        file.data.loops = loops.to_vec();
        Document::new(file, String::new())
    }

    fn on(l: &LoopData, p: Pt) -> f64 {
        let c = l.outline().unwrap();
        c.nearest(p).unwrap().dist
    }

    #[test]
    fn what_is_red_is_what_a_click_takes() {
        for loops in crossed() {
            let doc = document(&loops);
            let was = doc.data().loops[0].clone();
            let c = was.outline().unwrap().into_owned();
            let places = (0..c.segs.len()).flat_map(|k| (1..12).map(move |t| (k, t)));
            for (k, t) in places {
                let w = c.eval(k, f64::from(t) / 12.0).unwrap();
                let Some(TrimHover::Trim(id, plan)) = trim_hover_doc(&doc, false, w, 1e-6) else {
                    continue;
                };
                if id != was.id {
                    continue;
                }
                let mut after = document(&doc.data().loops);
                assert_eq!(trim_click(&mut after, false, w, 1e-6), Ok(true));
                // the other shapes are as they were, and what is new is what the plan showed
                let old = |l: &&LoopData| doc.data().loops.iter().any(|o| o == *l);
                let (same, made): (Vec<_>, Vec<_>) = after.data().loops.iter().partition(old);
                assert_eq!(same.len(), doc.data().loops.len() - 1);
                let is: Vec<_> = made.iter().map(|l| l.native().unwrap()).collect();
                let shown = plan.pieces.iter().map(|l| l.native().unwrap());
                assert_eq!(is.len(), plan.pieces.len());
                for (is, shown) in is.iter().zip(shown) {
                    assert_eq!(is.contour().start, shown.contour().start);
                    assert_eq!(is.contour().segs, shown.contour().segs);
                }
                // red and what is left are the shape, each point of it in one of the two
                let n = plan.remove.len();
                for q in &plan.remove[1..n - 1] {
                    assert!(on(&was, *q) < 0.01);
                    assert!(made.iter().all(|l| on(l, *q) > 1e-4), "{q:?} is left");
                }
                let long = |c: &Contour| c.length(1e-6).unwrap();
                let red: f64 = plan.remove.windows(2).map(|p| dist(p[0], p[1])).sum();
                let left: f64 = is.iter().map(|n| long(n.contour())).sum();
                assert!((red + left - long(&c)).abs() < 0.05, "{red} {left}");
            }
        }
    }

    #[test]
    fn a_point_on_a_crossing_is_where_trim_cuts() {
        for loops in crossed() {
            let doc = document(&loops);
            let loops = &doc.data().loops;
            let c = loops[0].outline().unwrap();
            let mut cut = 0;
            for k in 0..c.segs.len() {
                for t in [0.2, 0.5, 0.8] {
                    let w = c.eval(k, t).unwrap();
                    let plan = patiocnc_core::trim::plan_trim(&loops[0], loops, 0, w).unwrap();
                    let n = plan.remove.len();
                    for end in [plan.remove[0], plan.remove[n - 1]] {
                        let near = [end[0] + 0.03, end[1] - 0.02];
                        let hit = find(loops, &[], &[], near, 0.1).unwrap();
                        assert_eq!(hit.kind, Kind::Crossing);
                        assert!(dist(hit.p, end) < 1e-9, "{:?} {end:?}", hit.p);
                        let on_others = loops[1..].iter().map(|l| on(l, end));
                        assert!(on_others.fold(f64::INFINITY, f64::min) < 1e-9);
                        cut += 1;
                    }
                }
            }
            assert!(cut > 10);
        }
    }
}
