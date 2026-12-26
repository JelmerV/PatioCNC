//! The start marker: with one closed shape selected that a profile cuts, a round "S" marker sits on its outline where the cut begins.
//! Dragging it slides it along the outline (it cannot leave it) and sets the shape's start point; the toolpath is worked out again while
//! dragging, and the travel into the start and the first stretch of the cut are drawn emphasised so the new entry can be judged at once.
//! A double click puts the start back to automatic. Where the start is and how the toolpath uses it are decided in the core
//! (`LoopData::start`, `shapes::point_at_fraction`, `toolpath::apply_starts`).
use crate::app::{App, Mode, View};
use eframe::egui::{self, Color32, Pos2, Stroke};
use patiocnc_core::i18n::{n_, tr};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use patiocnc_core::{parts, shapes};

const PROFILES: [&str; 3] = ["outside", "inside", "online"];

/// The instance a selected Part feature shows its start marker on: the one it was picked on, else the first shown instance of its
/// Part. `None` for a top-level shape.
pub fn instance_of(app: &App, id: ObjectId) -> Option<ObjectId> {
    parts::feature_instance(app.doc.data(), id, app.canvas.feature_inst)
}

/// The shape `id` as it lies on the stock: a top-level shape, or a Part's shape as the instance [`instance_of`] gives places it.
fn placed(app: &App, id: ObjectId) -> Option<LoopData> {
    let d = app.doc.data();
    match d.loops.iter().find(|l| l.id == id) {
        Some(l) => Some(l.clone()),
        None => parts::feature_world(d, id, instance_of(app, id)?),
    }
}

/// The shape whose start marker is shown: the one selected shape, closed, unlocked, cut by a profile. A selected feature of a placed
/// Part has one too (on one instance; the start is the Part's, so every instance starts there).
pub fn target(app: &App) -> Option<ObjectId> {
    target_with_reason(app).ok()
}

/// Share the marker's eligibility with the context button, including placed Part features.
/// Errors are translation keys so hit testing does not have to translate them.
pub(crate) fn target_with_reason(app: &App) -> Result<ObjectId, &'static str> {
    let pick = n_("Select one closed outline.");
    if app.canvas.mode != Mode::Select
        || app.doc.selection().len() != 1
        || app.canvas.node_edit.is_some()
        || app.canvas.tab_edit.is_some()
    {
        return Err(pick);
    }
    let id = *app.doc.selection().iter().next().ok_or(pick)?;
    let d = app.doc.data();
    let visible = n_("Choose visible, unlocked drawing objects and a visible, unlocked layer.");
    if app.loop_locked(id) {
        return Err(patiocnc_core::why::LOCKED);
    }
    let l = match d.loops.iter().find(|l| l.id == id) {
        Some(l) => {
            if d.shape_hidden(l) {
                return Err(visible);
            }
            l.clone()
        }
        None => placed(app, id).ok_or(visible)?,
    };
    if !l.closed() || l.pt.is_some() {
        return Err(pick);
    }
    d.ops
        .iter()
        .any(|o| l.uses_operation(o.id) && PROFILES.contains(&o.p.kind.as_str()))
        .then_some(id)
        .ok_or(n_("Add profile operation"))
}

/// Where the cut of shape `i` begins now: its start point, else the plunge of the toolpath nearest to its outline, put on the outline.
pub fn position(app: &App, id: ObjectId) -> Option<[f64; 2]> {
    let l = placed(app, id)?;
    if let Some(p) = l.start.and_then(|f| shapes::point_at_fraction(&l, f)) {
        return Some(p);
    }
    // the toolpath on hand can be of the project before the last change
    let made = app.tp.made_ops(app.doc.data());
    let ops: Vec<usize> = (made.iter().enumerate())
        .filter(|(_, o)| l.uses_operation(o.id) && PROFILES.contains(&o.p.kind.as_str()))
        .map(|(k, _)| k)
        .collect();
    let plunge = app.tp.state.output.as_ref().and_then(|out| {
        out.moves
            .iter()
            .filter(|m| {
                ops.contains(&m.op)
                    && m.cut
                    && m.from[2] > m.to[2] + 1e-6
                    && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) < 1e-6
            })
            .map(|m| {
                (
                    [m.to[0], m.to[1]],
                    shapes::dist_to_loop(&l, [m.to[0], m.to[1]]),
                )
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| p)
    });
    match plunge {
        Some(p) => shapes::fraction_at(&l, p).map(|(_, q)| q),
        None => shapes::point_at_fraction(&l, 0.0),
    }
}

/// The start marker under screen point `p`, if there is one there.
pub fn hit(app: &App, view: &View, p: Pos2) -> Option<ObjectId> {
    let id = target(app)?;
    (view.w2s(position(app, id)?).distance(p) <= 10.0).then_some(id)
}

/// Slides the start of shape `id` to the point of its outline nearest to `w` (one undo step per drag). A Part's shape is slid on
/// instance `inst` and the start is kept in the Part. Returns `true` when changed.
pub fn drag_to(
    doc: &mut crate::app::Document,
    id: ObjectId,
    inst: Option<ObjectId>,
    w: [f64; 2],
) -> bool {
    let Some(i) = doc.data().loops.iter().position(|l| l.id == id) else {
        let Some(inst) = inst else { return false };
        return patiocnc_core::commands::generate::drag_feature_start(doc, id, inst, w)
            .is_ok_and(|o| o.changed.any());
    };
    let Some((f, _)) = shapes::fraction_at(&doc.data().loops[i], w) else {
        return false;
    };
    if doc.data().loops[i]
        .start
        .is_some_and(|s| (s - f).abs() < 1e-6)
    {
        return false;
    }
    patiocnc_core::commands::generate::drag_start(doc, id, Some(f), true)
        .is_ok_and(|o| o.changed.any())
}

/// Puts the start of shape `id` (top-level or a Part's) back to automatic. Returns `true` when changed.
pub fn reset(doc: &mut crate::app::Document, id: ObjectId) -> bool {
    match doc.data().loops.iter().position(|l| l.id == id) {
        Some(i) => {
            if doc.data().loops[i].start.is_none() {
                return false;
            }
            patiocnc_core::commands::generate::drag_start(doc, id, None, false)
                .is_ok_and(|o| o.changed.any())
        }
        None => {
            let set = doc
                .data()
                .parts
                .iter()
                .flat_map(|p| p.loops.iter())
                .any(|l| l.id == id && l.start.is_some());
            set && patiocnc_core::commands::generate::reset_feature_start(doc, id)
                .is_ok_and(|o| o.changed.any())
        }
    }
}

/// The marker, and while it is dragged or hovered the travel into the start and the first stretch of the cut from it.
pub fn draw(painter: &egui::Painter, view: &View, app: &App, accent: Color32, hover: Option<Pos2>) {
    let Some(id) = target(app) else { return };
    let Some(p) = position(app, id) else { return };
    let s = view.w2s(p);
    let dragging = matches!(app.canvas.drag, crate::app::Drag::Start { .. });
    let hot = dragging || hover.is_some_and(|h| h.distance(s) <= 10.0);
    if hot {
        entry_preview(painter, view, app, id, p, accent);
    }
    let started = placed(app, id).is_some_and(|l| l.start.is_some());
    // a start point is drawn on the drawing (a light sheet in both modes): the accent and white, or white on the accent
    let fill = if started { accent } else { Color32::WHITE };
    let ink = if started {
        crate::theme::ink_on(accent)
    } else {
        accent
    };
    painter.circle_filled(s, if hot { 9.0 } else { 7.5 }, fill);
    painter.circle_stroke(s, if hot { 9.0 } else { 7.5 }, Stroke::new(1.5_f32, accent));
    painter.text(
        s,
        egui::Align2::CENTER_CENTER,
        "S",
        egui::FontId::proportional(10.0),
        ink,
    );
    if hot && !dragging {
        let tip = if started {
            tr("Start point: drag along the outline to move it, double-click for automatic")
        } else {
            tr("Automatic start: drag along the outline to choose where the cut begins")
        };
        let g = painter.layout_no_wrap(tip.to_string(), egui::FontId::proportional(11.0), accent);
        let r = egui::Rect::from_min_size(s + egui::vec2(12.0, 10.0), g.size()).expand(3.0);
        painter.rect_filled(r, 3.0, painter.ctx().global_style().visuals.window_fill);
        painter.galley(s + egui::vec2(12.0, 10.0), g, accent);
    }
}

/// The rapid into the plunge nearest to the start, and the first cutting moves after it, from the toolpath worked out last.
fn entry_preview(
    painter: &egui::Painter,
    view: &View,
    app: &App,
    id: ObjectId,
    p: [f64; 2],
    accent: Color32,
) {
    let Some(out) = app.tp.state.output.as_ref().filter(|_| !app.gen_stale()) else {
        return;
    };
    let d = app.doc.data();
    let Some(l) = placed(app, id) else { return };
    let ops: Vec<usize> = d
        .ops
        .iter()
        .enumerate()
        .filter(|(_, o)| l.uses_operation(o.id) && PROFILES.contains(&o.p.kind.as_str()))
        .map(|(k, _)| k)
        .collect();
    let Some(k) = out
        .moves
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            ops.contains(&m.op)
                && m.cut
                && m.from[2] > m.to[2] + 1e-6
                && (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) < 1e-6
        })
        .min_by(|a, b| {
            (a.1.to[0] - p[0])
                .hypot(a.1.to[1] - p[1])
                .total_cmp(&(b.1.to[0] - p[0]).hypot(b.1.to[1] - p[1]))
        })
        .map(|(k, _)| k)
    else {
        return;
    };
    let w2s = |q: [f64; 3]| view.w2s([q[0], q[1]]);
    // the travel: the rapids just before the plunge
    let mut j = k;
    let mut travel = Vec::new();
    while j > 0 && !out.moves[j - 1].cut {
        j -= 1;
        travel.push(&out.moves[j]);
    }
    for m in travel {
        painter.extend(egui::Shape::dashed_line(
            &[w2s(m.from), w2s(m.to)],
            Stroke::new(2.0_f32, accent.gamma_multiply(0.8)),
            6.0,
            4.0,
        ));
    }
    // the first 25 mm of cutting at that depth, thick, ending in an arrow
    let mut left = 25.0;
    let mut last = None;
    for m in out.moves[k + 1..].iter().take_while(|m| m.cut) {
        let len = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
        if len < 1e-9 {
            continue;
        }
        painter.line_segment([w2s(m.from), w2s(m.to)], Stroke::new(4.0_f32, accent));
        last = Some((w2s(m.from), w2s(m.to)));
        left -= len;
        if left <= 0.0 {
            break;
        }
    }
    if let Some((a, b)) = last {
        let dir = (b - a).normalized();
        let n = egui::vec2(-dir.y, dir.x);
        painter.add(egui::Shape::convex_polygon(
            vec![b + dir * 8.0, b + n * 5.0, b - n * 5.0],
            accent,
            Stroke::NONE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut a = App::new(None);
        a.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/outside_holes.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).take(1).collect());
        a
    }

    /// The order of the operations changes: until the new toolpath is there the start is still where the shape's own cut begins.
    #[test]
    fn the_start_is_read_from_the_shapes_own_operation() {
        let mut a = app();
        let id = a.doc.data().loops[0].id;
        a.edit(None, |d| {
            let mut other = d.ops[0].clone();
            other.id = d.new_operation_id();
            d.ops.push(other.clone());
            let far = d.loops.len() - 1;
            d.loops[far].ops = vec![other.id];
            d.loops[0].start = None;
        });
        a.regenerate();
        let begins = position(&a, id).expect("a start");
        a.edit(None, |d| d.ops.reverse());
        assert!(a.gen_stale());
        assert_eq!(position(&a, id), Some(begins));
    }

    #[test]
    fn the_marker_belongs_to_one_selected_profile_shape_and_slides_along_it() {
        let mut a = app();
        let id = a.doc.data().loops[0].id;
        assert_eq!(target(&a), Some(id));
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).take(2).collect());
        assert_eq!(target(&a), None, "two shapes: no marker");
        a.doc.set_selection([id].into_iter().collect());
        let b = shapes::bbox(&a.doc.data().loops[0]).unwrap();
        // drag to a point beside the middle of the bottom edge: the start lands on the edge
        let n = a.doc.history().undo_len();
        drag_to(&mut a.doc, id, None, [(b[0] + b[2]) / 2.0, b[1] - 5.0]);
        drag_to(
            &mut a.doc,
            id,
            None,
            [(b[0] + b[2]) / 2.0 + 1.0, b[1] - 5.0],
        );
        let p = position(&a, id).unwrap();
        assert!(
            (p[1] - b[1]).abs() < 1e-6 && (p[0] - ((b[0] + b[2]) / 2.0 + 1.0)).abs() < 1e-6,
            "{p:?}"
        );
        a.doc.end_continuous();
        assert_eq!(
            a.doc.history().undo_len(),
            n + 1,
            "one drag is one undo step"
        );
        assert!(a
            .doc
            .history()
            .undo_label(n)
            .starts_with("Move start point of"));
        reset(&mut a.doc, id);
        assert!(a.doc.data().loops[0].start.is_none());
        a.do_undo();
        assert!(
            a.doc.data().loops[0].start.is_some(),
            "undo brings the start back"
        );
    }

    #[test]
    fn a_locked_shape_or_a_pocket_has_no_marker() {
        let mut a = app();
        a.edit(None, |d| {
            d.loops[0].lock = true;
        });
        assert_eq!(target(&a), None);
        assert!(target_with_reason(&a).unwrap_err().contains("locked"));
        a.edit(None, |d| {
            d.loops[0].lock = false;
            d.loops[0].hide = true;
        });
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection([id].into_iter().collect());
        assert!(target_with_reason(&a).unwrap_err().contains("visible"));
        a.edit(None, |d| d.loops[0].hide = false);
        a.edit(None, |d| {
            d.ops[0].p.kind = patiocnc_core::opkind::OpKind::Pocket;
        });
        assert_eq!(target(&a), None);
        assert_eq!(target_with_reason(&a), Err("Add profile operation"));
    }
}
