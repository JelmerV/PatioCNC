//! The curve being edited, beside its drawing (native curves CV2d, curves everywhere AC4a): the type of the selected nodes in the
//! context row, and the Edit curve window with what can be typed of the selected node (its position, the radius of its arc, its
//! handles) and the curve actions. What the values and types mean is `patiocnc_core::curve`; each change is a frame of one step, as
//! a drag.
use crate::app::actions::{action, ActionId};
use crate::app::{App, Mode};
use crate::csd;
use crate::widgets::Tip as _;
use eframe::egui;
use patiocnc_core::curve::{Contour, Handle, NodeType};
use patiocnc_core::i18n::{tr, tr_f, tr_nf};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes;
use std::collections::BTreeSet;

/// The window's title for egui, and its width.
const TITLE: &str = "Edit points";

pub(crate) fn id() -> egui::Id {
    csd::window_layer(TITLE).id
}

const WIDTH: f32 = 268.0;
/// The room (points) the name of the shape keeps in the context row before the type buttons become a menu.
const TITLE_ROOM: f32 = 150.0;

const TYPES: [(ActionId, NodeType); 3] = [
    (ActionId::CurveCorner, NodeType::Corner),
    (ActionId::CurveSmooth, NodeType::Smooth),
    (ActionId::CurveSymmetric, NodeType::Symmetric),
];

fn type_label(id: ActionId) -> &'static str {
    let a = action(id);
    tr(a.short.unwrap_or(a.label))
}

/// How many nodes the edited curve has, and how many of them are selected.
pub fn nodes_summary(n: usize, k: usize) -> String {
    tr_nf(
        n as u64,
        "{n} node, {k} selected.",
        "{n} nodes, {k} selected.",
        &[("k", &k)],
    )
}

/// The room for the arrow that says a button opens a menu.
const ARROW: f32 = 14.0;

/// How the node types show in the room there is: a button each, or one menu, and how wide that is.
#[derive(Clone, Copy)]
pub struct TypesFit {
    buttons: bool,
    pub width: f32,
}

impl TypesFit {
    pub fn of(ui: &egui::Ui, room: f32) -> Self {
        let pad = 2. * ui.spacing().button_padding.x;
        let labels = TYPES.map(|(id, _)| csd::text_w(ui, type_label(id)).ceil() + pad);
        let mixed = csd::text_w(ui, tr("Mixed")).ceil();
        let gap = ui.spacing().item_spacing.x;
        // the room for "Mixed" is always kept, so that the buttons stay where they are
        let wide = labels.iter().sum::<f32>() + mixed + 3. * gap;
        if room - wide - gap >= TITLE_ROOM {
            return TypesFit {
                buttons: true,
                width: wide,
            };
        }
        let texts = [csd::text_w(ui, tr("Node type")).ceil() + pad, mixed + pad];
        TypesFit {
            buttons: false,
            width: labels.into_iter().chain(texts).fold(0., f32::max) + ARROW,
        }
    }
}

/// The type of the selected nodes: Corner, Smooth and Symmetric, the one they all have pressed, "Mixed" when they differ. A click
/// gives it to all that can take it.
pub fn node_types(ui: &mut egui::Ui, app: &mut App, c: &Contour, fit: TypesFit) {
    let sel = &app.canvas.node_sel;
    let common = c.common_type(sel);
    let mixed = common.is_none() && !sel.is_empty();
    if fit.buttons {
        let w = csd::text_w(ui, tr("Mixed")).ceil();
        let h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(
            egui::vec2(w, h),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.set_min_width(w);
                if mixed {
                    ui.weak(tr("Mixed"))
                        .on_hover_text(tr("The selected nodes have different types"));
                }
            },
        );
        type_buttons(ui, app, common);
        return;
    }
    let shown = match common.and_then(|t| TYPES.iter().find(|(_, of)| *of == t)) {
        Some((id, _)) => type_label(*id),
        None if mixed => tr("Mixed"),
        None => tr("Node type"),
    };
    // the text at the left, so that the arrow has its place at the right
    let button =
        egui::Button::new((shown, egui::Atom::grow())).min_size(egui::vec2(fit.width, 0.0));
    let (r, _) = egui::containers::menu::MenuButton::from_button(button)
        .config(crate::widgets::menu_config())
        .ui(ui, |ui| {
            if type_buttons(ui, app, common) {
                ui.close();
            }
        });
    let at = egui::pos2(r.rect.right() - 12.0, r.rect.center().y);
    let arrow = [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)].map(|(x, y)| at + egui::vec2(x, y));
    let color = ui.style().interact(&r).fg_stroke.color;
    let arrow = egui::Shape::convex_polygon(arrow.to_vec(), color, egui::Stroke::NONE);
    ui.painter().add(arrow);
    r.on_hover_text(tr("The type of the selected nodes"));
}

/// True when one was chosen.
fn type_buttons(ui: &mut egui::Ui, app: &mut App, common: Option<NodeType>) -> bool {
    let mut chosen = false;
    for (id, t) in TYPES {
        if common == Some(t) {
            // pressed, not greyed out: it says what the nodes are
            let on = crate::theme::components::toggle(ui, type_label(id), true);
            ui.add(on).on_hover_text(tr(action(id).tip.unwrap_or("")));
        } else {
            let off = crate::theme::components::toggle(ui, type_label(id), false);
            chosen |= app.action_button(ui, id, off);
        }
    }
    chosen
}

/// Whether the window goes at the right of the drawing: where it covers less of the shape, as the drawing is shown when the
/// editing begins. It stays there until another shape is edited, and once the user moved it, on the side they moved it from.
/// With it, what to keep of that choice.
fn at_right(ctx: &egui::Context, app: &App) -> (bool, Option<(ObjectId, bool)>) {
    let id = app.canvas.node_edit;
    let was = app.canvas.curve_window;
    if let Some((_, right)) = was.filter(|(of, _)| Some(*of) == id || csd::moved(ctx, TITLE)) {
        return (right, was);
    }
    let v = &app.canvas;
    let l = id.and_then(|id| app.doc.data().loops.iter().find(|l| l.id == id));
    let Some(b) = l.and_then(shapes::bbox).filter(|_| v.canvas_right > 0.0) else {
        return (false, None);
    };
    let view = crate::app::View {
        scale: v.scale,
        offset: v.offset,
        origin: v.view_origin,
    };
    let shape = egui::Rect::from_two_pos(view.w2s([b[0], b[1]]), view.w2s([b[2], b[3]]));
    let covers = |x: f32| {
        // about as tall as it is with one node selected
        let size = egui::vec2(WIDTH + FRAME, 330.0);
        let r = egui::Rect::from_min_size(egui::pos2(x, csd::anchor(app).y), size);
        let r = r.intersect(shape);
        r.width().max(0.0) * r.height().max(0.0)
    };
    let right = covers(right_x(app)) < covers(csd::anchor(app).x);
    // the drawing is about to be fitted: that place is not the last word
    (right, id.filter(|_| !v.fit_pending).map(|id| (id, right)))
}

/// The frame at the two sides of the window.
const FRAME: f32 = 26.0;

fn right_x(app: &App) -> f32 {
    (app.canvas.canvas_right - WIDTH - FRAME - 10.0).max(csd::anchor(app).x)
}

/// The Edit curve window, open while the nodes of a curve are edited. The context row says what is being edited
/// (`editpoints::context`). It gives way to a tool on screen, which asks for its own values and may lie over it, and leaves the
/// first Tab from the drawing to an open Checks list.
pub fn window(ctx: &egui::Context, app: &mut App) {
    if crate::toolhost::task(app).is_some() && !crate::toolhost::panel::put_away(app) {
        // A field in it that is being typed in is drawn once more, without the keyboard: it then sets its value, and the next Tab
        // does not start at the header.
        let id = egui::Id::unique(Some(TITLE));
        let on = ctx.memory(|m| m.focused());
        if let Some(on) =
            on.filter(|on| ctx.read_response(*on).is_some_and(|r| r.layer_id.id == id))
        {
            ctx.memory_mut(|m| m.surrender_focus(on));
        } else {
            return;
        }
    }
    let Some((_, c)) = app.edited_curve() else {
        return;
    };
    let mut close = false;
    let mut base = csd::anchor(app);
    let (right, kept) = at_right(ctx, app);
    app.canvas.curve_window = kept;
    if right {
        base.x = right_x(app);
    }
    egui::Window::new(TITLE).frame(csd::dialog_frame(ctx)).constrain_to(csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(csd::spot(ctx, TITLE, base)).show(ctx, csd::trapped_if(!app.ui.win.checks, |ui| {
        ui.set_width(csd::dialog_w(WIDTH));
        if csd::dialog_header_help(ui, tr("Edit curve"), true, |ui| {
            ui.label(tr("Drag a node to move it, with its handles. Click a node to select it (Shift-click, or drag a box, for several) and use the arrow keys to nudge them, Delete to remove them."));
            ui.add_space(4.0);
            ui.label(tr("Drag a segment to bend it: a line becomes a curve, an arc gets another radius. Click on a segment to add a node there."));
            ui.add_space(4.0);
            ui.label(tr("The handles of the selected nodes show: drag one to shape the curve. A smooth node keeps its two handles in line, a symmetric one also equally long, and at a corner each moves on its own. Hold Alt to drag one handle alone, which makes the node a corner."));
            ui.add_space(4.0);
            ui.label(tr("A node between lines has no handles. Drag from it with Shift held to pull out a pair, or choose Curves and then Smooth or Symmetric."));
        }) { close = true; }
        csd::scroll(ui, 24.0, |ui| {
            if let Some(to) = which_node(ui, &c, &app.canvas.node_sel) {
                app.canvas.node_sel = [to].into();
            }
            ui.add_space(4.0);
            match one(&app.canvas.node_sel).and_then(|n| c.node(n).map(|p| (n, p))) {
                Some((n, p)) => fields(ui, app, &c, n, p),
                None => {
                    ui.weak(tr("Select one node to type its position and its handles."));
                }
            }
            ui.add_space(6.0);
            let open_close = if c.closed { tr("Open curve") } else { tr("Close curve") };
            for row in [
                [(ActionId::CurveLines, tr("Lines")), (ActionId::CurveArcs, tr("Arcs")), (ActionId::CurveCubics, tr("Curves"))],
                [(ActionId::CurveReverse, tr("Reverse")), (ActionId::CurveOpenClose, open_close), (ActionId::CurveToPolyline, tr("To polyline"))],
            ] {
                ui.horizontal_wrapped(|ui| {
                    for (a, label) in row {
                        app.action_button(ui, a, egui::Button::new(label));
                    }
                });
            }
        });
    }));
    if close {
        app.canvas.leave_node_edit();
        app.canvas.mode = Mode::Select;
    }
}

/// The selected node, when it is one.
fn one(sel: &BTreeSet<usize>) -> Option<usize> {
    sel.first().copied().filter(|_| sel.len() == 1)
}

/// Which node is selected, and the buttons that select the one before or after it, so that every node can be reached without the
/// mouse: the one to select, when one was clicked.
fn which_node(ui: &mut egui::Ui, c: &Contour, sel: &BTreeSet<usize>) -> Option<usize> {
    use crate::icons::{small_icon_button, Icon};
    let n = c.node_count();
    ui.horizontal(|ui| {
        let back = small_icon_button(ui, Icon::ChevL, true, tr("Select the node before")).clicked();
        let next = small_icon_button(ui, Icon::ChevR, true, tr("Select the next node")).clicked();
        ui.label(match one(sel) {
            Some(k) => tr_f("Node {k} of {n}", &[("k", &(k + 1)), ("n", &n)]),
            None => nodes_summary(n, sel.len()),
        });
        let to = match (back, next) {
            (true, _) => sel.first().map_or(n - 1, |k| (k + n - 1) % n),
            (_, true) => sel.last().map_or(0, |k| (k + 1) % n),
            _ => return None,
        };
        Some(to)
    })
    .inner
}

/// What can be typed of node `n` at `p`. Only a value that was typed is set: the shown ones are never written back.
fn fields(ui: &mut egui::Ui, app: &mut App, c: &Contour, n: usize, p: [f64; 2]) {
    let zero = app.doc.data().stock.work_zero_xy();
    let zero = [zero.0, zero.1];
    let len = |ui: &mut egui::Ui, v: &mut f64, lo: f64| {
        let was = *v;
        crate::widgets::len(ui, [62.0, 24.0], v, lo, 1e5, 0.1, 3, "");
        *v != was
    };
    ui.horizontal(|ui| {
        for (axis, label) in [(0, tr("X")), (1, tr("Y"))] {
            ui.label(label);
            let mut v = p[axis] - zero[axis];
            if len(ui, &mut v, -1e5) {
                let mut to = p;
                to[axis] = v + zero[axis];
                app.type_node(n, to);
            }
        }
        ui.weak(crate::widgets::len_unit(ui));
    });
    // the arc at the node: the one starting there, else the one ending there
    let (ending, starting) = c.segs_of_node(n);
    let mut arcs = starting.into_iter().chain(ending);
    if let Some((s, mut r)) = arcs.find_map(|i| Some((i, c.arc_radius(i)?))) {
        ui.horizontal(|ui| {
            ui.label(tr("Arc radius"));
            if len(ui, &mut r, 0.001) {
                app.type_arc_radius(s, r);
            }
            ui.weak(crate::widgets::len_unit(ui));
        });
    }
    let (before, after) = c.handles_at(n);
    if before.is_none() && after.is_none() {
        return;
    }
    // beside a line or an arc a smooth node's handle follows that: its angle is not free
    let follows = c.handle_follows(n);
    egui::Grid::new("editcurve_handles").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Handle"));
        for (label, unit) in [(tr("Length"), crate::widgets::len_unit(ui)), (tr("Angle"), "\u{b0}")] {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.weak(unit);
            });
        }
        ui.end_row();
        for (at, h, label, tip) in [
            (before, Handle::End, tr("Before"), tr("The handle on the side of the node before this one")),
            (after, Handle::Start, tr("After"), tr("The handle on the side of the next node")),
        ] {
            let Some((seg, _)) = at else { continue };
            let Some((mut l, mut angle)) = c.handle_polar(seg, h) else { continue };
            ui.label(label).on_hover_text(tip);
            if len(ui, &mut l, 0.001) {
                app.type_handle(seg, h, Some(l), None);
            }
            let why = tr("The line or arc beside this smooth node gives the direction. Make the node a corner to turn its handle.");
            crate::widgets::why_ui(ui.add_enabled_ui(!follows, |ui| {
                let was = angle;
                crate::widgets::num_kind(ui, [54.0, 24.0], &mut angle, -360.0, 360.0, 1.0, 2, "", crate::widgets::NumberKind::Angle)
                    .tip(tr("Counter-clockwise from the right: 90 is up"));
                if angle != was {
                    app.type_handle(seg, h, None, Some(angle));
                }
            }), follows.then_some(why));
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window on a curve shows the selected node's position and arc radius without writing them back: drawing it
    /// leaves the curve as it is and no undo step.
    #[test]
    fn the_curve_window_changes_nothing_by_being_shown() {
        let mut a = App::new(None);
        // the XY zero in the middle of an odd-sized stock: shown values do not round-trip exactly
        a.edit(None, |d| {
            d.loops.clear();
            d.stock.zr = "c".into();
            d.stock.w = 123.456789;
            d.stock.h = 78.9012345;
        });
        let c = patiocnc_core::curve::Contour::new([10.123456789, 10.0])
            .line([40.0, 10.987654321])
            .arc([40.0, 30.0], 0.7)
            .line([10.123456789, 10.0])
            .close()
            .expect("closes");
        a.add_contour(c.clone());
        let id = a.doc.data().loops[0].id;
        a.canvas.node_edit = Some(id);
        // node 0: its X does not survive taking the zero off and putting it back
        a.canvas.node_sel = [0].into_iter().collect();
        let steps = a.doc.history().undo_len();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = crate::headless::run_pass(&ctx, Default::default(), |ctx| window(ctx, &mut a));
            a.doc.end_continuous();
        }
        assert_eq!(a.doc.history().undo_len(), steps);
        assert_eq!(
            patiocnc_core::commands::curves::contour_of(&a.doc, id),
            Some(&c)
        );
    }

    use crate::widgets::number::drawn;
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
    use patiocnc_core::shapes::Drawing;

    /// The window over a drawing of 900 x 560 with the curve `c` in it, node `n` selected.
    struct Rig {
        app: App,
        ctx: egui::Context,
        n: u32,
        fields: Vec<Rect>,
        texts: Vec<(String, Rect)>,
    }

    impl Rig {
        fn new(c: Contour, n: usize) -> Self {
            let mut app = App::new(None);
            app.edit(None, |d| d.loops.clear());
            app.add_contour(c);
            app.canvas.node_edit = app.doc.data().loops.first().map(|l| l.id);
            app.canvas.node_sel = [n].into();
            let v = &mut app.canvas;
            (v.canvas_left, v.canvas_right, v.bars_bottom) = (60.0, 900.0, 85.0);
            (v.view_origin, v.offset) = (Pos2::new(60.0, 85.0), Vec2::new(0.0, 400.0));
            (v.scale, v.fit_pending) = (2.0, false);
            let mut r = Rig {
                app,
                ctx: egui::Context::default(),
                n: 0,
                fields: vec![],
                texts: vec![],
            };
            r.rest();
            r
        }
        fn frame(&mut self, events: Vec<Event>) {
            self.n += 1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 560.0))),
                time: Some(f64::from(self.n) * 0.1),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let out = crate::headless::run_pass(&self.ctx, input, |ctx| window(ctx, app));
            // as the main frame does
            let down = self.ctx.input(|i| i.pointer.any_down());
            if !down && !self.ctx.egui_wants_keyboard_input() {
                self.app.end_gesture();
            }
            self.fields = drawn::take(&self.ctx).iter().map(|t| t.text_area).collect();
            let text = |s: &egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Text(t) => {
                    let text = t.galley.text().to_string();
                    Some((text, Rect::from_min_size(t.pos, t.galley.size())))
                }
                _ => None,
            };
            self.texts = out.shapes.iter().filter_map(text).collect();
        }
        fn rest(&mut self) {
            for _ in 0..3 {
                self.frame(vec![]);
            }
        }
        fn click(&mut self, pos: Pos2) {
            for pressed in [true, false] {
                let button = PointerButton::Primary;
                let modifiers = Modifiers::NONE;
                let e = Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                };
                self.frame(vec![Event::PointerMoved(pos), e]);
            }
            self.rest();
        }
        fn press(&mut self, key: Key) {
            self.press_with(key, Modifiers::NONE);
        }
        fn press_with(&mut self, key: Key, modifiers: Modifiers) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.rest();
        }
        /// Clicks the k-th field and types these, one after the other with Tab; Enter at the end.
        fn type_from(&mut self, k: usize, values: &[&str]) {
            self.click(self.fields[k].center());
            for (i, v) in values.iter().enumerate() {
                if i > 0 {
                    self.press(Key::Tab);
                }
                for c in v.chars() {
                    self.frame(vec![Event::Text(c.into())]);
                }
            }
            self.press(Key::Enter);
        }
        fn curve(&self) -> Contour {
            (*self.app.edited_curve().expect("a curve").1).clone()
        }
        fn steps(&self) -> usize {
            self.app.doc.history().undo_len()
        }
        fn says(&self, text: &str) -> bool {
            self.texts.iter().any(|(t, _)| t == text)
        }
        fn place(&self) -> Rect {
            let id = egui::Id::unique(Some(TITLE));
            self.ctx.memory(|m| m.area_rect(id)).expect("it is open")
        }
    }

    /// Two curves that meet smoothly at (50, 50) with handles of 20 mm, and a line on.
    fn wave() -> Contour {
        Contour::new([20.0, 20.0])
            .cubic([20.0, 40.0], [30.0, 50.0], [50.0, 50.0])
            .cubic([70.0, 50.0], [80.0, 40.0], [80.0, 20.0])
            .line([80.0, 5.0])
    }

    /// The four values of the two handles, typed one after the other with Tab: one step, each does what a drag of the handle there
    /// does.
    #[test]
    fn the_length_and_angle_of_both_handles_are_typed_in_one_step() {
        let mut r = Rig::new(wave(), 1);
        assert_eq!(r.fields.len(), 6, "X, Y and two of each handle");
        assert!(r.says("Node 2 of 4"));
        let steps = r.steps();
        r.type_from(2, &["12", "200", "15"]);
        let c = r.curve();
        assert_eq!(r.steps(), steps + 1, "one step");
        let (l, a) = c.handle_polar(0, Handle::End).expect("a handle");
        assert!(
            (l - 12.0).abs() < 1e-9 && (a + 160.0).abs() < 1e-9,
            "{l} {a}"
        );
        // the other one turned along, and has the length typed for it
        let (l, a) = c.handle_polar(1, Handle::Start).expect("a handle");
        assert!(
            (l - 15.0).abs() < 1e-9 && (a - 20.0).abs() < 1e-9,
            "{l} {a}"
        );
        assert_eq!(c.node_type(1), Some(NodeType::Smooth));
        r.app.do_undo();
        assert_eq!(r.curve(), wave());
        r.app.do_redo();
        assert_eq!(r.curve(), c);
        // a corner: the angle turns this handle alone
        r.app.do_undo();
        r.app.set_curve_type(NodeType::Corner);
        r.rest();
        r.type_from(5, &["90"]);
        let c = r.curve();
        assert_eq!(c.handles_at(1).0, wave().handles_at(1).0);
        let at = c.handles_at(1).1.expect("a handle").1;
        assert!((at[0] - 50.0).hypot(at[1] - 70.0) < 1e-9, "{at:?}");
    }

    /// Clicking through the fields, and a value typed again as it is, change nothing.
    #[test]
    fn going_through_the_fields_changes_nothing() {
        // handles whose length and angle have more decimals than the fields show
        let c = Contour::new([0.0, 0.0])
            .cubic([7.0, 3.0], [21.123456, 11.7654], [30.0, 10.0])
            .cubic([33.3333, 1.23456], [50.0, 0.0], [60.0, 10.0]);
        let mut r = Rig::new(c.clone(), 1);
        let steps = r.steps();
        r.click(r.fields[0].center());
        for _ in 0..12 {
            r.press(Key::Tab);
        }
        r.press(Key::Enter);
        assert_eq!((r.curve(), r.steps()), (c, steps));
    }

    /// Beside a line the handle of a smooth node has its length only.
    #[test]
    fn a_handle_that_follows_a_line_has_no_angle_to_type() {
        let mut r = Rig::new(wave(), 2);
        r.app.set_curve_type(NodeType::Smooth);
        r.rest();
        let c = r.curve();
        assert_eq!(r.fields.len(), 4);
        r.type_from(3, &["45"]);
        assert_eq!(r.curve(), c, "greyed out");
        r.type_from(2, &["8"]);
        assert_eq!(r.curve().handles_at(2).0, Some((1, [80.0, 28.0])));
    }

    /// A locked shape takes nothing typed, and the message bar says why.
    #[test]
    fn a_locked_shape_takes_no_typed_handle() {
        let mut r = Rig::new(wave(), 1);
        r.app.edit(None, |d| d.loops[0].lock = true);
        r.rest();
        let steps = r.steps();
        r.type_from(2, &["12", "200"]);
        assert_eq!((r.curve(), r.steps()), (wave(), steps));
        assert!(r.app.ui.error.is_some());
    }

    /// Every node is reached with the buttons, round and round, and from none or several selected.
    #[test]
    fn the_buttons_go_from_node_to_node() {
        let mut r = Rig::new(wave(), 3);
        let row = r.texts.iter().find(|t| t.0 == "Node 4 of 4").expect("it").1;
        let next = Pos2::new(row.left() - 6.0 - 13.0, row.center().y);
        let before = next - Vec2::new(32.0, 0.0);
        r.click(next);
        assert_eq!(r.app.canvas.node_sel, [0].into());
        r.click(before);
        assert_eq!(r.app.canvas.node_sel, [3].into());
        // and by the keys: from X back over the button for the next one
        r.app.canvas.node_sel = [3].into();
        r.rest();
        r.click(r.fields[0].center());
        r.press_with(Key::Tab, Modifiers::SHIFT);
        r.press_with(Key::Tab, Modifiers::SHIFT);
        r.press(Key::Space);
        assert!(r.says("Node 3 of 4"), "{:?}", r.texts);
        r.app.canvas.node_sel = [0, 1].into();
        r.rest();
        assert!(r.says("4 nodes, 2 selected.") && r.fields.is_empty());
        r.click(next);
        assert_eq!(r.app.canvas.node_sel, [2].into());
    }

    /// In a small window the shape stays in view: the window goes to the side where it covers less of it, and stays there.
    #[test]
    fn the_window_leaves_the_shape_in_view_and_does_not_jump() {
        let rect = |x: f64| {
            let (a, b) = ([x, 60.0], [x + 150.0, 160.0]);
            let l = Drawing::Rect { a, b, radius: 0.0 }.shape().expect("draws");
            l.native().expect("a curve").contour().clone()
        };
        let on_screen = |r: &Rig| {
            let l = &r.app.doc.data().loops[0];
            let b = shapes::bbox(l).expect("a box");
            let at = |p: [f64; 2]| Pos2::new(60.0 + 2.0 * p[0] as f32, 485.0 - 2.0 * p[1] as f32);
            Rect::from_two_pos(at([b[0], b[1]]), at([b[2], b[3]]))
        };
        let left = Rig::new(rect(5.0), 0);
        assert!(
            !left.place().intersects(on_screen(&left)),
            "{:?}",
            left.place()
        );
        assert!(left.place().right() <= 900.0);
        let mut right = Rig::new(rect(200.0), 0);
        assert!(
            !right.place().intersects(on_screen(&right)),
            "{:?}",
            right.place()
        );
        assert!(right.place().width() < 300.0);
        // the drawing moved under it: it stays
        let place = right.place();
        right.app.canvas.offset.x = -390.0;
        right.rest();
        assert_eq!(right.place(), place);
    }
}
