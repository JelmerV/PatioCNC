use super::*;
use crate::app::{Level, Step};
use eframe::egui::{pos2, vec2, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};

struct Rig {
    app: App,
    ctx: egui::Context,
    size: Vec2,
    time: f64,
    shapes: Vec<egui::Shape>,
    cursor: egui::CursorIcon,
}

fn flat(s: egui::Shape, out: &mut Vec<egui::Shape>) {
    match s {
        egui::Shape::Vec(v) => v.into_iter().for_each(|s| flat(s, out)),
        s => out.push(s),
    }
}

impl Rig {
    /// A project with its toolpath made and checked.
    fn new(size: Vec2, scale: f32) -> Self {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!("../../../tests/data/holder_clamp.json"))
                .unwrap(),
            String::new(),
        );
        app.regenerate();
        app.finish_checks();
        app.ui.show_left = true;
        app.ui.show_right = true;
        let mut rig = Self {
            app,
            ctx: crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE),
            size,
            time: 0.,
            shapes: vec![],
            cursor: Default::default(),
        };
        rig.settle();
        rig
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        self.cursor = out.platform_output.cursor_icon;
        self.shapes.clear();
        for s in out.shapes {
            flat(s.shape, &mut self.shapes);
        }
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }
    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.button(pos, true);
        self.button(pos, false);
        self.settle();
    }
    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        for k in 1..=4 {
            self.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 4.))]);
        }
        self.button(to, false);
        self.settle();
    }
    fn scroll(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., 40.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
            Event::Zoom(1.3),
        ]);
        self.settle();
    }
    fn text(&self, what: &str) -> Option<Rect> {
        self.shapes.iter().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text().contains(what) => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
    }
    /// Shows exactly the first `n` of: message, crash report.
    fn notices(&mut self, n: usize) {
        self.app.ui.error = None;
        if n > 0 {
            self.app.say(Level::Error, "Save failed.".into());
        }
        self.app.ui.crash_report = (n > 1).then(|| "/tmp/crash-1.txt".into());
        self.settle();
    }
    fn at(&self) -> Rect {
        self.app.canvas.notices.expect("a notice is shown")
    }
    /// Everything that decides where the drawing and the 3D scene are on screen.
    fn views(&self) -> impl PartialEq + std::fmt::Debug {
        let (c, v) = (&self.app.canvas, &self.app.ui.v3);
        (
            crate::canvas::central_rect(&self.ctx),
            c.split_rect,
            (c.view_origin, c.scale, c.offset),
            (v.yaw, v.pitch, v.dist, v.target),
        )
    }
    /// A point of the drawing on screen.
    fn on_screen(&self, p: [f64; 2]) -> Pos2 {
        let c = &self.app.canvas;
        c.view_origin + c.offset + vec2(p[0] as f32, -(p[1] as f32)) * c.scale
    }
}

const SCREENS: [(Vec2, f32); 3] = [
    (vec2(1354., 800.), 1.),
    (vec2(1354., 640.), 1.5),
    (vec2(680., 360.), 1.),
];

fn view_kinds() -> [(Step, bool, bool); 4] {
    [
        (Step::Design, false, false),
        (Step::Operations, true, false),
        (Step::Operations, true, true),
        (Step::Export, false, false),
    ]
}

/// G8: a notice that comes or goes never moves or resizes the drawing or the 3D view, whatever the panels do.
#[test]
fn notices_never_move_or_resize_the_views() {
    for (size, scale) in SCREENS {
        let mut rig = Rig::new(size, scale);
        for (step, split, vertical) in view_kinds() {
            rig.app.ui.step = step;
            rig.app.ui.ops_split = split;
            rig.app.ui.prefs.split_vertical = vertical;
            for panels in [true, false] {
                rig.app.ui.show_left = panels;
                rig.app.ui.show_right = panels;
                rig.notices(0);
                assert_eq!(rig.app.canvas.notices, None);
                let (before, central) = (rig.views(), crate::canvas::central_rect(&rig.ctx));
                assert_eq!(rig.app.canvas.split_rect.is_some(), split);
                for n in [1, 2, 1, 0] {
                    rig.notices(n);
                    let what = format!("{n} notices, {step:?} {split} {vertical} {size} {scale}");
                    assert!(rig.views() == before, "{what}: {:?}", rig.views());
                    if n == 0 {
                        assert_eq!(rig.app.canvas.notices, None);
                        continue;
                    }
                    let at = rig.at();
                    let all = central.union(rig.app.canvas.split_rect.unwrap_or(central));
                    assert!(all.expand(0.5).contains_rect(at), "{what}: {at}");
                    let part = if vertical { central } else { all };
                    // one line always fits; more than that scrolls
                    let most = (part.height() * 0.6).max(45. * scale);
                    assert!(at.height() < most, "{what}: {at} {part}");
                }
            }
        }
    }
}

/// They follow each other from the top without overlapping.
#[test]
fn stacked_notices_do_not_overlap() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.notices(2);
    let texts = ["Save failed.", "crash-1.txt"]
        .map(|t| rig.text(t).unwrap_or_else(|| panic!("{t} is drawn")));
    for w in texts.windows(2) {
        assert!(w[0].bottom() <= w[1].top(), "{w:?}");
    }
    assert!(rig.at().contains_rect(texts[0]) && rig.at().contains_rect(texts[1]));
}

#[test]
fn a_notice_takes_the_pointer_and_the_drawing_beside_it_stays_usable() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Design;
    let id = rig.app.doc.data().loops[0].id;
    let corner = patiocnc_core::shapes::points(&rig.app.doc.data().loops[0])[0];
    for n in [0, 2] {
        rig.notices(n);
        // put a corner of the first shape 60 points under the top of the view
        let y = rig.on_screen(corner).y;
        rig.app.canvas.offset.y += rig.app.canvas.view_origin.y + 60. - y;
        rig.app.canvas.view_touched = true;
        rig.app.doc.sel_mut().clear();
        rig.settle();
        let p = rig.on_screen(corner);
        rig.click(p);
        let picked = rig.app.doc.selection().contains(&id);
        assert_eq!(picked, n == 0, "{n} notices");
        if n == 0 {
            continue;
        }
        assert!(rig.at().contains(p));
        let before = rig.views();
        let edits = rig.app.doc.edit_ver();
        rig.scroll(p);
        rig.drag(p, p + vec2(120., 30.));
        assert!(rig.views() == before, "no zoom or pan");
        assert!(rig.app.doc.selection().is_empty());
        assert_eq!(rig.app.doc.edit_ver(), edits);
        // a drawing tool does not start a line on a notice
        rig.app.choose_tool(crate::app::Mode::Line);
        rig.click(p);
        assert!(rig.app.canvas.poly.is_empty());
        rig.click(pos2(p.x, rig.at().bottom() + 60.));
        assert_eq!(rig.app.canvas.poly.len(), 1, "beside it the tool works");
        rig.app.choose_tool(crate::app::Mode::Select);
        rig.scroll(pos2(p.x, rig.at().bottom() + 60.));
        assert!(rig.views() != before, "beside it the wheel zooms");
    }
}

#[test]
fn a_notice_takes_the_pointer_over_the_3d_view_and_the_cube_stays_clear_of_it() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Export;
    rig.notices(2);
    let before = rig.views();
    let p = rig.at().center();
    rig.scroll(p);
    rig.drag(p, p + vec2(90., 200.));
    assert!(rig.views() == before, "no orbit or zoom");
    let cube = rig
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("viewcube")))
        .expect("the cube is shown");
    assert!(cube.top() >= rig.at().bottom(), "{cube} {}", rig.at());
    let q = pos2(p.x, rig.at().bottom() + 200.);
    rig.drag(q, q + vec2(60., 20.));
    assert!(rig.views() != before, "beside it the view orbits");
}

/// A drag that began on the drawing goes on under a notice and ends there.
#[test]
fn a_drag_of_a_shape_goes_on_under_a_notice() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Design;
    let edge = |rig: &Rig| {
        let p = patiocnc_core::shapes::points(&rig.app.doc.data().loops[0]);
        [
            (p[0][0] * 0.7 + p[1][0] * 0.3),
            (p[0][1] * 0.7 + p[1][1] * 0.3),
        ]
    };
    let mut moved = vec![];
    for n in [0, 2] {
        rig.notices(n);
        let was = edge(&rig);
        let from = rig.on_screen(was);
        let to = pos2(from.x, rig.app.canvas.view_origin.y + 50.);
        if n > 0 {
            assert!(rig.at().contains(to) && !rig.at().contains(from));
        }
        rig.drag(from, to);
        moved.push(edge(&rig)[1] - was[1]);
        assert!(rig
            .app
            .doc
            .undo(patiocnc_core::history::Scope::All)
            .is_some());
        rig.settle();
    }
    assert!(moved[0] > 10.0, "{moved:?}");
    assert!((moved[0] - moved[1]).abs() < 1e-6, "{moved:?}");
}

#[test]
fn the_buttons_of_a_notice_work_and_escape_still_belongs_to_the_drawing() {
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    rig.app.ui.step = Step::Design;
    rig.notices(2);
    let id = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([id].into_iter().collect());
    rig.settle();
    rig.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    rig.settle();
    assert!(rig.app.doc.selection().is_empty());
    assert!(rig.app.ui.error.is_some() && rig.app.ui.crash_report.is_some());
    // the cross of the message, at the right end of its line
    let line = rig.text("Save failed.").unwrap();
    rig.click(pos2(rig.at().right() - 25., line.center().y + 2.));
    assert!(rig.app.ui.error.is_none());
}

#[test]
fn trackpad_pan_stays_in_the_view_and_does_not_edit_the_project() {
    use egui::{MouseWheelSource, TouchPhase};
    let mut rig = Rig::new(vec2(1354., 800.), 1.);
    let wheel = |source, phase| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(12., -8.),
        phase,
        source,
        modifiers: Modifiers::NONE,
    };
    for step in [Step::Design, Step::Export] {
        rig.app.ui.step = step;
        rig.notices(1);
        let point = crate::canvas::central_rect(&rig.ctx).center();
        let notice = rig.at().center();
        let edits = rig.app.doc.edit_ver();
        let selection = rig.app.doc.selection().clone();
        rig.frame(vec![Event::PointerMoved(notice)]);
        rig.frame(vec![wheel(MouseWheelSource::Trackpad, TouchPhase::Start)]);
        rig.frame(vec![wheel(MouseWheelSource::Trackpad, TouchPhase::Move)]);
        rig.frame(vec![wheel(MouseWheelSource::Trackpad, TouchPhase::End)]);
        let before = rig.views();
        rig.frame(vec![
            Event::PointerMoved(point),
            wheel(MouseWheelSource::Momentum, TouchPhase::Start),
        ]);
        rig.frame(vec![wheel(MouseWheelSource::Momentum, TouchPhase::Move)]);
        rig.frame(vec![wheel(MouseWheelSource::Momentum, TouchPhase::End)]);
        assert_eq!(before, rig.views());
        let offset = rig.app.canvas.offset;
        let scale = rig.app.canvas.scale;
        let dist = rig.app.ui.v3.dist;
        let target = rig.app.ui.v3.target;
        rig.frame(vec![wheel(MouseWheelSource::Trackpad, TouchPhase::Start)]);
        rig.frame(vec![wheel(MouseWheelSource::Trackpad, TouchPhase::Move)]);
        rig.frame(vec![wheel(MouseWheelSource::Trackpad, TouchPhase::End)]);
        if step == Step::Design {
            assert_eq!(rig.app.canvas.offset, offset + vec2(12., -8.));
            assert_eq!(rig.app.canvas.scale, scale);
        } else {
            assert_ne!(rig.app.ui.v3.target, target);
            assert_eq!(rig.app.ui.v3.dist, dist);
        }
        assert_eq!(rig.app.doc.edit_ver(), edits);
        assert_eq!(rig.app.doc.selection(), &selection);
    }
}

#[test]
fn fit_leaves_the_stock_below_a_notice() {
    let mut rig = Rig::new(vec2(1024., 640.), 1.);
    rig.app.ui.step = Step::Design;
    rig.notices(2);
    let long = "Something is wrong with this drawing. ".repeat(12);
    rig.app.say(Level::Warning, long);
    rig.settle();
    rig.app.fit_view();
    rig.settle();
    let s = &rig.app.doc.data().stock;
    let (w, h) = (s.w, s.h);
    let top = rig.on_screen([0., h]).y.min(rig.on_screen([w, h]).y);
    assert!(top >= rig.at().bottom(), "{top} {:?}", rig.at());
    let low = rig.on_screen([0., 0.]).y;
    assert!(low <= crate::canvas::central_rect(&rig.ctx).bottom());
}

#[test]
fn the_ways_to_start_a_drawing_stand_below_a_notice() {
    let mut rig = Rig::new(vec2(1024., 480.), 1.);
    rig.app.new_project();
    rig.app.ui.step = Step::Design;
    rig.notices(2);
    rig.app.say(Level::Warning, "A long message. ".repeat(60));
    rig.settle();
    let card = rig.text("Sample projects").expect("the card is there");
    assert!(card.top() > rig.at().bottom(), "{card:?} {:?}", rig.at());
}

#[test]
fn the_pointer_over_a_notice_is_not_that_of_the_drawing() {
    let mut rig = Rig::new(vec2(1354., 640.), 1.);
    rig.app.ui.step = Step::Design;
    rig.notices(0);
    // a point on the outline of the first shape, and then that shape under the notice
    let b = patiocnc_core::shapes::bbox(&rig.app.doc.data().loops[0]).unwrap();
    let on = [b[0], (b[1] + b[3]) / 2.];
    let id = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([id].into());
    let place = |rig: &mut Rig, at: Pos2| {
        let now = rig.on_screen(on);
        rig.app.canvas.offset += at - now;
        rig.app.canvas.view_touched = true;
        rig.settle();
        rig.frame(vec![Event::PointerMoved(at)]);
        rig.settle();
        rig.cursor
    };
    let centre = crate::canvas::central_rect(&rig.ctx).center();
    assert_ne!(place(&mut rig, centre), egui::CursorIcon::Default);
    rig.notices(1);
    let under = rig.at().center() + vec2(200., 0.);
    assert_eq!(place(&mut rig, under), egui::CursorIcon::Default);
}
