/// The two lists in the left panel of the app.
mod in_app;
use super::layers::ask_layer;
use super::*;
use patiocnc_core::shapes;

fn run(
    ctx: &egui::Context,
    d: &mut ProjectData,
    sel: &mut Selection,
    events: Vec<egui::Event>,
    time: f64,
) -> (bool, Vec<(String, Pos2)>) {
    let mut asked = Vec::new();
    let out = crate::headless::run_ui(
        ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 700.0))),
            time: Some(time),
            events,
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let action = section(ui, d, sel, 0, &mut asked);
                ctx.data_mut(|x| x.insert_temp(egui::Id::unique("test_panel_action"), action));
            });
        },
    );
    let mut text = Vec::new();
    for s in out.shapes {
        if let egui::Shape::Text(t) = s.shape {
            text.push((
                t.galley.text().to_string(),
                t.pos + Vec2::new(10.0, t.galley.size().y / 2.0),
            ));
        }
    }
    // what the list asked for, applied as the panel applies it
    let before = d.clone();
    for intent in &asked {
        intent.apply_to(d);
    }
    (*d != before, text)
}

fn click(
    ctx: &egui::Context,
    d: &mut ProjectData,
    sel: &mut Selection,
    starts: &str,
    t: &mut f64,
    mods: egui::Modifiers,
    double: bool,
) -> bool {
    let (_, text) = run(ctx, d, sel, vec![], *t);
    let pos = text
        .iter()
        .find(|(s, _)| s.starts_with(starts))
        .unwrap_or_else(|| panic!("{starts} in {text:?}"))
        .1;
    let mut changed = false;
    *t += 0.05;
    changed |= run(ctx, d, sel, vec![egui::Event::PointerMoved(pos)], *t).0;
    for _ in 0..if double { 2 } else { 1 } {
        for pressed in [true, false] {
            *t += 0.02;
            changed |= run(
                ctx,
                d,
                sel,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: mods,
                }],
                *t,
            )
            .0;
        }
    }
    changed
}

#[test]
fn two_controls_of_one_layer_row_in_a_frame_both_count() {
    let mut d = shapes::blank_project().data;
    let id = d.add_layer("Layer 2");
    let mut out = vec![Intent::AddLayer];
    ask_layer(&d, &mut out, id, |l| l.locked = true);
    ask_layer(&d, &mut out, LayerId::FIRST, |l| l.hidden = true);
    ask_layer(&d, &mut out, id, |l| l.name = "Holes".into());
    ask_layer(&d, &mut out, LayerId::from_wire(9), |l| l.hidden = true);
    assert_eq!(
        out.len(),
        3,
        "one intent a layer, none for a layer that is gone"
    );
    for intent in &out[1..] {
        intent.apply_to(&mut d);
    }
    let l = d.layers.iter().find(|l| l.id == id).unwrap();
    assert_eq!(
        (l.name.as_str(), l.locked, l.hidden),
        ("Holes", true, false)
    );
    assert!(d.layers[0].hidden);
}

#[test]
fn hiding_a_layer_deselects_a_whole_text_with_a_letter_on_it() {
    let mut d = shapes::blank_project().data;
    d.loops = vec![
        shapes::new_circle([10.0, 10.0], 2.0, None),
        shapes::new_circle([30.0, 10.0], 2.0, None),
    ];
    patiocnc_core::ids::normalize(&mut d);
    let id = d.add_layer("Guides");
    d.loops[0].lay = Some(id);
    let spec = r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#;
    d.groups.push(patiocnc_core::model::ShapeGroup {
        id: 7,
        name: "Text: ab".into(),
        locked: false,
        linked: None,
        generated: None,
        text: Some(serde_json::from_str(spec).unwrap()),
    });
    d.loops.iter_mut().for_each(|l| l.grp = Some(7));
    let ctx = egui::Context::default();
    let mut sel = d.loops.iter().map(|l| l.id).collect();
    run(&ctx, &mut d, &mut sel, vec![], 0.1);
    let (_, text) = run(&ctx, &mut d, &mut sel, vec![], 0.2);
    let row = text
        .iter()
        .find(|(t, _)| t.starts_with("Guides"))
        .unwrap()
        .1;
    // The eye sits just left of the rightmost lock button.
    let pos = Pos2::new(305.0, row.y);
    run(
        &ctx,
        &mut d,
        &mut sel,
        vec![egui::Event::PointerMoved(pos)],
        0.3,
    );
    for (t, pressed) in [(0.4, true), (0.5, false)] {
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            }],
            t,
        );
    }
    assert!(d.layer_hidden(id));
    assert!(sel.is_empty());
}

#[test]
fn dragging_onto_a_layer_asks_for_the_move_and_a_locked_one_says_why() {
    for locked in [true, false] {
        let mut d = shapes::blank_project().data;
        d.loops = vec![shapes::new_circle([10.0, 10.0], 2.0, None)];
        patiocnc_core::ids::normalize(&mut d);
        let target = d.add_layer("Guides");
        d.layer_mut(target).unwrap().locked = locked;
        let ctx = egui::Context::default();
        let mut sel = std::collections::BTreeSet::new();
        run(&ctx, &mut d, &mut sel, vec![], 0.1);
        let (_, text) = run(&ctx, &mut d, &mut sel, vec![], 0.2);
        let center = |label: &str| text.iter().find(|(t, _)| t.starts_with(label)).unwrap().1;
        let source = center("Circle 1");
        let destination = center("Guides");
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::PointerMoved(source)],
            0.3,
        );
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::PointerButton {
                pos: source,
                pressed: true,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            }],
            0.4,
        );
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::PointerMoved(destination)],
            0.5,
        );
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::PointerButton {
                pos: destination,
                pressed: false,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            }],
            0.6,
        );
        let action = ctx
            .data(|x| x.get_temp::<Option<PanelAction>>(egui::Id::unique("test_panel_action")))
            .unwrap();
        assert_eq!(action, Some(PanelAction::Move(vec![d.loops[0].id], target)));
        let why = objects::layer_move_why(&d, &[d.loops[0].id], target);
        assert_eq!(why.is_some(), locked, "the app says it");
    }
}

#[test]
fn shift_range_tracks_the_clicked_object_after_filtering() {
    let mut d = shapes::blank_project().data;
    d.loops = vec![
        shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
        shapes::new_circle([10.0, 10.0], 2.0, None),
        shapes::new_circle([90.0, 10.0], 2.0, None),
    ];
    patiocnc_core::ids::normalize(&mut d);
    let ctx = egui::Context::default();
    let mut sel = std::collections::BTreeSet::new();
    let mut t = 0.2;
    run(&ctx, &mut d, &mut sel, vec![], 0.1);
    click(
        &ctx,
        &mut d,
        &mut sel,
        "Circle 1",
        &mut t,
        egui::Modifiers::NONE,
        false,
    );
    set_query(&ctx, "circle".into());
    t += 1.0;
    click(
        &ctx,
        &mut d,
        &mut sel,
        "Circle 2",
        &mut t,
        egui::Modifiers::SHIFT,
        false,
    );
    assert_eq!(sel, [d.loops[1].id, d.loops[2].id].into());
}

#[test]
fn external_rename_reveals_a_filtered_offscreen_row() {
    let mut d = shapes::blank_project().data;
    d.loops = (0..60)
        .map(|i| shapes::new_circle([i as f64, 10.0], 2.0, None))
        .collect();
    patiocnc_core::ids::normalize(&mut d);
    let ctx = egui::Context::default();
    let mut sel = std::collections::BTreeSet::new();
    set_query(&ctx, "unrelated search".into());
    run(&ctx, &mut d, &mut sel, vec![], 0.1);
    start_rename(&ctx, d.loops[49].id);
    run(&ctx, &mut d, &mut sel, vec![], 0.2);
    run(&ctx, &mut d, &mut sel, vec![], 0.3);
    run(
        &ctx,
        &mut d,
        &mut sel,
        vec![egui::Event::Text("Revealed".into())],
        0.4,
    );
    let (changed, _) = run(
        &ctx,
        &mut d,
        &mut sel,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        0.5,
    );
    assert!(changed);
    assert_eq!(d.loops[49].name, "Revealed");
}

#[test]
fn rows_select_and_rename_their_shapes() {
    let mut d = shapes::blank_project().data;
    d.loops = vec![
        shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
        shapes::new_circle([10.0, 10.0], 2.0, None),
        shapes::new_circle([90.0, 10.0], 2.0, None),
    ];
    patiocnc_core::ids::normalize(&mut d);
    let ctx = egui::Context::default();
    let mut sel = std::collections::BTreeSet::new();
    let mut t = 0.0;
    for _ in 0..2 {
        t += 0.1;
        run(&ctx, &mut d, &mut sel, vec![], t);
    }
    click(
        &ctx,
        &mut d,
        &mut sel,
        "Circle 2",
        &mut t,
        egui::Modifiers::NONE,
        false,
    );
    assert_eq!(sel, [d.loops[2].id].into());
    click(
        &ctx,
        &mut d,
        &mut sel,
        "Rectangle 1",
        &mut t,
        egui::Modifiers::CTRL,
        false,
    );
    assert_eq!(
        sel,
        [d.loops[0].id, d.loops[2].id].into(),
        "Ctrl+click adds"
    );
    // double click, type a name, Enter
    t += 1.0;
    click(
        &ctx,
        &mut d,
        &mut sel,
        "Rectangle 1",
        &mut t,
        egui::Modifiers::NONE,
        true,
    );
    t += 0.05;
    run(&ctx, &mut d, &mut sel, vec![], t);
    t += 0.05;
    run(
        &ctx,
        &mut d,
        &mut sel,
        vec![egui::Event::Text("Outer edge".into())],
        t,
    );
    t += 0.05;
    let (changed, _) = run(
        &ctx,
        &mut d,
        &mut sel,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        t,
    );
    assert!(changed);
    assert_eq!(d.loops[0].name, "Outer edge");
}

/// Two copies of a group with a circle and a group of two in it, and a loose circle on a second layer.
fn grouped() -> (ProjectData, [ObjectId; 2], LayerId) {
    let mut d = shapes::blank_project().data;
    d.loops = (0..4)
        .map(|k| shapes::new_circle([10.0 + 20.0 * k as f64, 10.0], 2.0, None))
        .collect();
    patiocnc_core::ids::normalize(&mut d);
    let layer = d.add_layer("Guides");
    d.loops[0].lay = Some(layer);
    d.loops[3].lay = Some(layer);
    d.active_layer = LayerId::FIRST;
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    use patiocnc_core::parts;
    let inner = parts::make_part(&mut d, &[ids[0], ids[1]].into(), "Inner").unwrap();
    let mut doc = patiocnc_core::document::Document::new(
        patiocnc_core::model::ProjectFile {
            data: d,
            ..shapes::blank_project()
        },
        String::new(),
    );
    let sel = [inner, ids[2]].into();
    let r = patiocnc_core::commands::groups::group(&mut doc, &sel).unwrap();
    let outer = *r.value.selection.first().unwrap();
    let mut d = doc.data().clone();
    let part = d.instances.iter().find(|i| i.id == outer).unwrap().part;
    objects::rename_part(&mut d, part, "Outer");
    let copy = parts::duplicate_instance(&mut d, outer, 0.0, 60.0).unwrap();
    (d, [outer, copy], layer)
}

struct Window {
    ctx: egui::Context,
    d: ProjectData,
    sel: Selection,
    t: f64,
}

impl Window {
    fn new(d: ProjectData) -> Self {
        let mut w = Self {
            ctx: egui::Context::default(),
            d,
            sel: Selection::new(),
            t: 0.0,
        };
        w.text();
        w
    }

    fn text(&mut self) -> Vec<(String, Pos2)> {
        self.frame(vec![]);
        self.frame(vec![])
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
        self.t += 0.05;
        run(&self.ctx, &mut self.d, &mut self.sel, events, self.t).1
    }

    /// The names of the rows that start with one of `of`, top to bottom.
    fn rows(&mut self, of: &[&str]) -> Vec<String> {
        let mut text = self.text();
        text.retain(|(s, _)| of.iter().any(|o| s.starts_with(o)));
        text.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        text.into_iter().map(|t| t.0).collect()
    }

    fn at(&mut self, starts: &str) -> Pos2 {
        let text = self.text();
        let found = text.iter().find(|(s, _)| s.starts_with(starts));
        found.unwrap_or_else(|| panic!("{starts} in {text:?}")).1
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    fn click(&mut self, pos: Pos2) {
        self.t += 1.0;
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.button(pos, true);
        self.button(pos, false);
    }

    fn pick(&mut self, starts: &str) -> Vec<ObjectId> {
        let at = self.at(starts);
        self.click(at);
        self.sel.iter().copied().collect()
    }

    /// Opens or closes the group with this name.
    fn toggle(&mut self, starts: &str) {
        let at = self.at(starts);
        let depth = if starts == "Inner" { 14.0 } else { 0.0 };
        self.click(Pos2::new(8.0 + 11.0 + depth, at.y));
    }

    fn drag(&mut self, from: Pos2, to: Pos2) -> Option<PanelAction> {
        self.t += 1.0;
        self.frame(vec![egui::Event::PointerMoved(from)]);
        self.button(from, true);
        self.frame(vec![egui::Event::PointerMoved(from + Vec2::splat(9.0))]);
        self.frame(vec![egui::Event::PointerMoved(to)]);
        self.button(to, false);
        self.ctx
            .data(|x| x.get_temp::<Option<PanelAction>>(egui::Id::unique("test_panel_action")))
            .unwrap()
    }
}

const NAMES: [&str; 3] = ["Outer", "Inner", "Circle"];

#[test]
fn a_click_on_a_layer_selects_its_shapes_in_groups_too() {
    let (d, _, layer) = grouped();
    let mut w = Window::new(d);
    let nested = w.d.parts.iter().flat_map(|p| &p.loops);
    let mut all: Vec<ObjectId> = nested
        .chain(&w.d.loops)
        .filter(|l| l.lay == Some(layer))
        .map(|l| l.id)
        .collect();
    all.sort();
    assert_eq!(all.len(), 2, "one in a group, one loose");
    assert_eq!(w.pick("Guides"), all);
    assert_eq!(w.d.active_layer, LayerId::FIRST, "the pen does that");
    // the pen is left of the eye and the lock
    let at = w.at("Guides");
    w.click(Pos2::new(282.0, at.y));
    assert_eq!(w.d.active_layer, layer);
    assert_eq!(w.sel.len(), 2, "and leaves the selection");
}

#[test]
fn groups_open_to_what_is_in_them_and_a_search_finds_it() {
    let (d, [a, b], _) = grouped();
    let mut w = Window::new(d);
    assert_eq!(w.rows(&NAMES), ["Outer #1", "Outer #2", "Circle 1"]);
    let badges = w.rows(&["×"]);
    assert_eq!(badges, ["×2", "×2"]);
    w.toggle("Outer #2");
    let open = ["Outer #1", "Outer #2", "Inner", "Circle 1", "Circle 1"];
    assert_eq!(w.rows(&NAMES), open);
    w.toggle("Inner");
    assert_eq!(w.rows(&NAMES).len(), 7);
    assert_eq!(w.pick("Outer #1"), [a]);
    assert_eq!(w.pick("Outer #2"), [b]);
    let inner = w.d.parts.iter().find(|p| p.name == "Inner").unwrap();
    let ids: Vec<ObjectId> = inner.loops.iter().map(|l| l.id).collect();
    assert_eq!(w.pick("Inner"), ids, "a group in a group: its shapes");
    // the groups are closed again behind it, and open where something is found
    w.toggle("Outer #2");
    set_query(&w.ctx, "inner".into());
    assert_eq!(w.rows(&NAMES), ["Outer #1", "Inner", "Outer #2", "Inner"]);
    set_query(&w.ctx, "nothing like it".into());
    assert!(w.rows(&NAMES).is_empty());
    set_query(&w.ctx, String::new());
    assert_eq!(w.rows(&NAMES), ["Outer #1", "Outer #2", "Circle 1"]);
}

#[test]
fn a_drag_puts_objects_into_a_group_takes_them_out_and_moves_them_to_a_layer() {
    let (d, [a, _], layer) = grouped();
    let loose = d.loops[0].id;
    let outer = d.parts.iter().find(|p| p.name == "Outer").unwrap().clone();
    let inner = d.parts.iter().find(|p| p.name == "Inner").unwrap().clone();
    let mut w = Window::new(d);
    let (circle, group) = (w.at("Circle 1"), w.at("Outer #1"));
    let into = PanelAction::IntoGroup(vec![loose], a);
    assert_eq!(w.drag(circle, group), Some(into));
    let first = w.at("Layer 1");
    let to = PanelAction::Move(vec![loose], LayerId::FIRST);
    assert_eq!(w.drag(circle, first), Some(to));
    let guides = w.at("Guides");
    assert_eq!(w.drag(circle, guides), None, "it is on that layer");
    // a group takes the shapes in it along to a layer
    let Some(PanelAction::Move(mut ids, to)) = w.drag(group, guides) else {
        panic!("a move")
    };
    ids.sort();
    let mut all: Vec<ObjectId> = (inner.loops.iter().chain(&outer.loops))
        .map(|l| l.id)
        .collect();
    all.sort();
    assert_eq!((ids, to), (all, layer));
    // out of its group: onto the drawing's own rows, or below them all
    w.toggle("Outer #1");
    let (held, circle) = (w.at("Inner"), w.d.loops[0].id);
    let last = {
        let text = w.text();
        let rows = text.iter().filter(|(s, _)| s.starts_with("Circle 1"));
        rows.map(|t| t.1)
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap()
    };
    let out = PanelAction::OutOfGroup(vec![outer.children[0].id]);
    assert_eq!(w.drag(held, last), Some(out.clone()));
    assert_eq!(w.drag(held, last + Vec2::new(0.0, ROW_H)), Some(out));
    let into = PanelAction::IntoGroup(vec![circle], outer.children[0].id);
    assert_eq!(w.drag(last, held), Some(into));
    let own = w.at("Outer #1");
    assert_eq!(w.drag(held, own), None, "it is in that group");
}

#[test]
fn what_is_hidden_in_a_group_is_shown_again_from_the_list() {
    let (mut d, _, _) = grouped();
    let inner = d.parts.iter().find(|p| p.name == "Inner").unwrap().clone();
    let nested = d.parts.iter().find(|p| p.name == "Outer").unwrap().children[0].id;
    objects::set_hidden(&mut d, &[nested, inner.loops[0].id], true);
    objects::set_locked(&mut d, &[inner.loops[1].id], true);
    let mut w = Window::new(d);
    assert_eq!(w.rows(&["2 hidden"]).len(), 1);
    let all = w.at("Show all");
    w.click(all);
    let shapes = w.d.parts.iter().flat_map(|p| &p.loops);
    assert!(shapes.into_iter().all(|l| !l.hide));
    assert!(w.d.parts.iter().flat_map(|p| &p.children).all(|i| !i.hide));
    // its lock is on its own row
    w.toggle("Outer #1");
    w.toggle("Inner");
    let at = w.at("Circle 2");
    w.click(Pos2::new(326.0, at.y));
    let shapes = w.d.parts.iter().flat_map(|p| &p.loops);
    assert!(shapes.into_iter().all(|l| !l.lock));
}

#[test]
fn the_backdrop_has_a_row_with_its_eye() {
    let (mut d, _, _) = grouped();
    let saved = r#"{"name":"plan.png","x":0.0,"y":0.0,"w":50.0,"aspect":1.0,"img":""}"#;
    d.backdrop = Some(serde_json::from_str(saved).unwrap());
    let mut w = Window::new(d);
    let at = w.at("Backdrop  plan.png");
    w.click(Pos2::new(305.0, at.y));
    assert!(!w.d.backdrop.as_ref().unwrap().visible);
}

/// The number that stays when a name is cut, as each language writes the number of a copy.
#[test]
fn the_number_at_the_end_of_a_name_is_found() {
    for mark in [" #", " n.\u{ba} ", " n\u{b0} ", " n. "] {
        let copy = |n: &str| format!("{mark}{n}");
        assert_eq!(number_in(&format!("Slot{mark}12"), copy), copy("12"));
        assert_eq!(number_in("Plate 3", copy), "3");
        assert_eq!(number_in("Plate", copy), "");
    }
}
