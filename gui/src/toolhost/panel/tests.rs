//! The tools as tasks in the inspector, through the whole window: where they are, what they write and how they end.
use super::*;
use crate::app::actions::ACTIONS;
use eframe::egui::{vec2, Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes;
use patiocnc_core::tools::{self, boxes, corners, nest, offset, ToolId};

mod endings;
mod keys;
mod narrow;
mod own;

/// Where the parts of the tool's panel were drawn, and in which frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Parts {
    pub fields: Rect,
    pub foot: Rect,
    frame: u64,
}

pub(crate) fn note(ctx: &egui::Context, fields: Rect, foot: Rect) {
    let frame = ctx.cumulative_frame_nr();
    let parts = Parts {
        fields,
        foot,
        frame,
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("task_parts"), parts));
}

/// The parts of the tool's panel, when the last frame drew it.
pub(crate) fn parts(ctx: &egui::Context) -> Option<Parts> {
    let parts: Parts = ctx.data(|d| d.get_temp(egui::Id::unique("task_parts")))?;
    (ctx.cumulative_frame_nr() <= parts.frame + 1).then_some(parts)
}

/// The registered tools that are tasks in the inspector.
pub(crate) fn tasks() -> impl Iterator<Item = &'static dyn ShapeTool> {
    tools::REGISTRY
        .iter()
        .copied()
        .filter(|t| super::super::face(t.descriptor().id).is_none())
}

/// Opens tool `id` as its action does, from a menu, a key or a button.
fn open(app: &mut App, id: ToolId) {
    let ctx = app.ctx.clone();
    let action = ACTIONS.iter().find(|a| a.tool.is_some_and(|d| d.id == id));
    app.run_action(&ctx, action.expect("an action").id);
    assert!(app.tools.host.is_open(id), "{id:?}");
}

/// A drawing with something to do for the tool `t`, selected: a rectangle, one over it and one like it on top; or a box to fit.
pub(crate) fn drawing_for(t: &'static dyn ShapeTool) -> App {
    let mut a = App::new(None);
    a.set_up(|d| {
        (d.stock.w, d.stock.h, d.stock.t) = (300., 200., 3.);
        d.loops = vec![
            shapes::new_rect([100., 80.], [160., 120.], 0., None),
            shapes::new_rect([130., 100.], [190., 140.], 0., None),
            shapes::new_rect([100., 80.], [160., 120.], 0., None),
        ];
    });
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    let v = patiocnc_core::settings::Values::defaults(t.descriptor().fields);
    let plan = t.plan(&a.tool_ctx(t.descriptor()), &v);
    if !plan.is_ok_and(|p| p.preview(a.doc.data()).0.loops != a.doc.data().loops) {
        crate::fitjoints::load_box_sample(&mut a);
    }
    assert_eq!(t.available(&a.tool_ctx(t.descriptor())), Ok(()));
    a.ui.step = Step::Design;
    (a.ui.show_left, a.ui.show_right) = (true, true);
    a
}

struct Rig {
    app: App,
    ctx: egui::Context,
    size: Vec2,
    time: f64,
    /// Every text on screen, with the part of it that is not clipped away.
    texts: Vec<(String, Rect)>,
}

const WIDE: Vec2 = vec2(1354., 640.);
const NARROW: Vec2 = vec2(680., 640.);

impl Rig {
    fn new(app: App, size: Vec2, scale: f32) -> Self {
        let mut rig = Self {
            app,
            ctx: crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE),
            size,
            time: 0.,
            texts: vec![],
        };
        rig.settle();
        rig
    }

    /// The tool `t` open on its drawing.
    fn with(t: &'static dyn ShapeTool, size: Vec2, scale: f32) -> Self {
        let mut rig = Self::new(drawing_for(t), size, scale);
        open(&mut rig.app, t.descriptor().id);
        rig.settle();
        rig.found();
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
                egui::Shape::Text(t) => {
                    let seen = t.galley.rect.translate(t.pos.to_vec2()).intersect(clip);
                    if seen.is_positive() {
                        out.push((t.galley.text().to_string(), seen));
                    }
                }
                _ => {}
            }
        }
        self.time += 0.1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        crate::csd::tab_hook(&self.ctx, &mut input);
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        self.texts.clear();
        for s in &out.shapes {
            walk(&s.shape, s.clip_rect, &mut self.texts);
        }
    }

    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }

    /// Waits for the first result of a tool that looks for one.
    fn found(&mut self) {
        let start = std::time::Instant::now();
        while self.app.tools.host.search_why().is_some() {
            assert!(start.elapsed().as_secs() < 60, "no first result");
            std::thread::sleep(std::time::Duration::from_millis(2));
            self.frame(vec![]);
        }
        self.settle();
    }

    fn press(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }

    fn click(&mut self, pos: Pos2) {
        self.press(pos, PointerButton::Primary);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.settle();
    }

    fn escape(&mut self) {
        self.key(Key::Escape, Modifiers::NONE);
    }

    fn parts(&self) -> Option<Parts> {
        parts(&self.ctx)
    }

    /// The button of the footer that says `what`.
    fn button(&self, what: &'static str) -> Rect {
        let foot = self.parts().expect("the panel is on screen").foot;
        let found: Vec<Rect> = (self.texts.iter())
            .filter(|(t, r)| t == tr(what) && foot.expand(1.).contains_rect(*r))
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(found.len(), 1, "{what}: {found:?} in {foot:?}");
        found[0]
    }

    fn has(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t == text)
    }

    fn view(&self) -> Rect {
        crate::canvas::central_rect(&self.ctx)
    }

    /// What of `ids` is on the screen, in its points.
    fn on_screen(&self) -> Rect {
        let b = shapes::bbox_many(self.app.doc.data().loops.iter()).expect("shapes");
        let c = &self.app.canvas;
        let at = |x: f64, y: f64| {
            self.view().min + c.offset + vec2(x as f32 * c.scale, -(y as f32) * c.scale)
        };
        Rect::from_two_pos(at(b[0], b[1]), at(b[2], b[3]))
    }

    /// The layers over the drawing.
    fn over_the_drawing(&self) -> Vec<egui::LayerId> {
        let mut found: Vec<egui::LayerId> = vec![];
        for x in 1..20 {
            for y in 1..20 {
                let p = (self.view()).lerp_inside(vec2(x as f32 / 20., y as f32 / 20.));
                let l = self.ctx.layer_id_at(p);
                found.extend(l.filter(|l| l.order != egui::Order::Background));
            }
        }
        found.dedup();
        found
    }
}

fn points(app: &App) -> Vec<Vec<i64>> {
    let d = app.doc.data();
    let own = d.parts.iter().flat_map(|p| &p.loops);
    d.loops.iter().chain(own).map(|l| l.pts.to_vec()).collect()
}

/// The points of the shapes, and the curves of those that are curves.
fn shapes_of(
    d: &patiocnc_core::model::ProjectData,
) -> Vec<(Vec<i64>, Option<patiocnc_core::curve::Contour>)> {
    let curve = |l: &patiocnc_core::model::LoopData| l.native().map(|n| n.contour().clone());
    (d.loops.iter().map(|l| (l.pts.to_vec(), curve(l)))).collect()
}

/// Every tool has its name, its fields and its two buttons in the inspector's place, the buttons at one place for all of them,
/// and a longer text or a smaller window moves none of them out of it.
#[test]
fn every_tool_opens_in_the_inspector_with_its_buttons_at_one_place() {
    for size in [WIDE, NARROW] {
        for scale in [1., 1.5] {
            let mut place = None;
            for t in tasks() {
                let d = t.descriptor();
                let rig = Rig::with(t, size, scale);
                let what = format!("{:?} at {size:?} x{scale}", d.id);
                let parts = rig.parts().unwrap_or_else(|| panic!("{what}: no panel"));
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                assert!(screen.contains_rect(parts.foot), "{what}: {parts:?}");
                assert!(parts.fields.height() > 200., "{what}: {parts:?}");
                assert!(rig.has(tr(d.title)), "{what}: its name");
                let buttons = (rig.button("Apply"), rig.button("Close"), parts.foot);
                assert!(buttons.0.right() < buttons.1.left(), "{what}: {buttons:?}");
                let first = place.get_or_insert(buttons);
                assert_eq!(*first, buttons, "{what}");
                let sides = rig.app.ui.overlay().is_some();
                let docks = size == WIDE && scale == 1.;
                assert_eq!(sides, !docks, "{what}: over the drawing");
                if size == WIDE && scale == 1. {
                    assert_eq!(rig.over_the_drawing(), vec![], "{what}");
                    let shapes = rig.on_screen();
                    assert!(rig.view().contains_rect(shapes), "{what}: {shapes:?}");
                }
            }
        }
    }
}

/// Apply writes the plan that is shown and nothing else, as one step, and the buttons do not move when it has something to say.
#[test]
fn apply_writes_the_shown_plan_of_every_tool() {
    for t in tasks() {
        let d = t.descriptor();
        let mut rig = Rig::with(t, WIDE, 1.);
        let plan = rig.app.tools.host.plan.clone();
        let plan = plan.unwrap_or_else(|| panic!("{:?}: no plan", d.id));
        let (after, _) = plan.preview(rig.app.doc.data());
        if rig.app.tools.host.searching().is_none() {
            let values = rig.app.tools.host.values(t).clone();
            assert_eq!(t.plan(&rig.app.tool_ctx(d), &values).ok(), Some(plan));
        }
        let steps = rig.app.doc.history().undo_len();
        let before = shapes_of(rig.app.doc.data());
        let place = (rig.button("Apply"), rig.button("Close"));
        rig.click(place.0.center());
        let wrote = shapes_of(rig.app.doc.data());
        assert!(wrote != before, "{:?}", d.id);
        assert!(wrote == shapes_of(&after), "{:?}", d.id);
        assert_eq!(rig.app.doc.history().undo_len(), steps + 1, "{:?}", d.id);
        let stays = d.finish == Finish::Repeat;
        assert_eq!(rig.app.tools.host.is_open(d.id), stays, "{:?}", d.id);
        assert_eq!(rig.parts().is_some(), stays, "{:?}", d.id);
        if stays {
            let now = (rig.button("Apply"), rig.button("Close"));
            assert_eq!(now, place, "{:?}", d.id);
        }
        rig.app.do_undo();
        assert!(shapes_of(rig.app.doc.data()) == before, "{:?}", d.id);
    }
}

/// A box for an empty drawing is not covered by the ways to start one, which are back when the tool ends without it.
#[test]
fn nothing_covers_the_preview_on_an_empty_drawing() {
    let mut app = App::new(None);
    app.ui.step = Step::Design;
    let mut rig = Rig::new(app, WIDE, 1.);
    assert_ne!(rig.over_the_drawing(), vec![]);
    open(&mut rig.app, boxes::ID);
    rig.settle();
    assert_eq!(rig.over_the_drawing(), vec![]);
    rig.escape();
    assert_ne!(rig.over_the_drawing(), vec![]);
}

/// With a shape selected at the smallest desktop window the drawing is at least 650 points wide, with nothing over it.
#[test]
fn a_selected_shape_leaves_650_points_of_drawing() {
    let rig = Rig::new(drawing_for(&offset::OFFSET), WIDE, 1.);
    assert!(!rig.app.doc.selection().is_empty());
    assert!(rig.view().width() >= 650.);
    assert_eq!(rig.over_the_drawing(), vec![]);
}

/// Opening and ending a tool neither moves nor zooms the drawing beside a docked inspector.
#[test]
fn a_tool_leaves_the_drawing_where_it_is() {
    let mut rig = Rig::new(drawing_for(&offset::OFFSET), WIDE, 1.);
    let place = |r: &Rig| (r.view(), r.app.canvas.scale, r.app.canvas.offset);
    let before = place(&rig);
    for t in tasks() {
        rig.app.open_tool_window(ToolWin::Shape(t.descriptor().id));
        rig.settle();
        assert_eq!(place(&rig), before, "{:?}", t.descriptor().id);
        rig.escape();
        assert_eq!(place(&rig), before, "{:?}", t.descriptor().id);
    }
}

/// A warning longer than the panel has room for scrolls in its own place; one that comes or goes moves only the fields.
#[test]
fn a_long_message_never_reaches_the_buttons() {
    for (size, scale) in [(WIDE, 1.), (NARROW, 1.5)] {
        let mut rig = Rig::with(&offset::OFFSET, size, scale);
        let quiet = rig.parts().unwrap();
        for words in [4, 400] {
            rig.app.tools.note = Some((offset::ID.0, "word ".repeat(words)));
            rig.settle();
            let said = rig.parts().unwrap();
            assert_eq!(said.foot, quiet.foot);
            assert!(said.fields.bottom() < quiet.fields.bottom());
            assert!(said.fields.height() > 0.6 * quiet.fields.height());
            rig.button("Apply");
        }
        rig.app.tools.note = None;
        rig.settle();
        assert_eq!(rig.parts().unwrap().fields, quiet.fields);
    }
}

/// The grey Apply says why in the unit that lengths are shown in, as the line above it does.
#[test]
fn the_reason_on_a_grey_apply_is_in_the_unit_shown() {
    let mut rig = Rig::with(&offset::OFFSET, WIDE, 1.);
    rig.app.ui.disp_in = true;
    let fields = patiocnc_core::settings::FieldContext::default();
    for (key, value) in [
        (offset::DIRECTION, FieldValue::Choice(offset::INWARD)),
        (offset::DISTANCE, FieldValue::Length(50.8)),
    ] {
        assert!((rig.app.tools.host).set(offset::ID, key, value, &fields));
    }
    rig.settle();
    let said = |rig: &Rig, what: &str| rig.texts.iter().filter(|(t, _)| t.contains(what)).count();
    let before = said(&rig, "too small to shrink by 2 in");
    let apply = rig.button("Apply").center();
    rig.frame(vec![Event::PointerMoved(apply)]);
    for _ in 0..20 {
        rig.frame(vec![]);
    }
    assert_eq!(said(&rig, "50.8 mm"), 0);
    assert_eq!(said(&rig, "too small to shrink by 2 in"), before + 1);
}

/// An inspector that is hidden comes for a tool and goes with it: a program that is closed meanwhile starts without it again.
#[test]
fn an_inspector_shown_for_a_tool_is_not_kept_as_shown() {
    for shown in [false, true] {
        let mut app = drawing_for(&offset::OFFSET);
        app.ui.show_right = shown;
        let mut rig = Rig::new(app, WIDE, 1.);
        let kept = |rig: &Rig| rig.app.current_settings(&rig.ctx).show_right;
        assert_eq!(kept(&rig), Some(shown));
        open(&mut rig.app, offset::ID);
        rig.settle();
        assert!(rig.app.ui.show_right && rig.parts().is_some());
        assert_eq!(kept(&rig), Some(shown), "with the tool open");
        rig.escape();
        assert_eq!((rig.app.ui.show_right, kept(&rig)), (shown, Some(shown)));
    }
}
