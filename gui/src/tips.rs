//! Hover help: a label shows the same help as the field beside it.
//!
//! The windows and the operation cards are drawn for real, every label and every control with help is found through the log that
//! `widgets::Tip` keeps in test builds, and then the pointer is put over each of them in turn: the help text has to come up for the
//! label and for the field, and for nothing else.
use crate::app::{App, ToolWin};
use crate::widgets::tiplog;
use eframe::egui::{self, Pos2, Rect};
use patiocnc_core::ids::OperationId;
use patiocnc_core::shapes;

const SCREEN: egui::Vec2 = egui::vec2(1500.0, 1700.0);

struct Rig {
    ctx: egui::Context,
    t: f64,
    pointer: Option<Pos2>,
    /// Where the last pointer event put the pointer.
    sent: Option<Pos2>,
}

impl Rig {
    fn new() -> Self {
        Rig {
            ctx: egui::Context::default(),
            t: 0.0,
            pointer: None,
            sent: None,
        }
    }

    /// One frame; the pointer is where `pointer` says. Returns the texts drawn.
    fn frame(&mut self, a: &mut App, dt: f64) -> Vec<String> {
        self.t += dt;
        // only a real move is an event, as a window gives it: since egui 0.28 every `PointerMoved` restarts the tooltip delay
        let events = if self.pointer == self.sent {
            vec![]
        } else {
            self.sent = self.pointer;
            vec![match self.pointer {
                Some(p) => egui::Event::PointerMoved(p),
                None => egui::Event::PointerGone,
            }]
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&self.ctx, input, |ui| a.ui_frame(ui));
        let mut texts = vec![];
        for c in &out.shapes {
            text_of(&c.shape, &mut texts);
        }
        texts
    }

    fn settle(&mut self, a: &mut App) {
        for _ in 0..8 {
            self.frame(a, 0.1);
        }
    }

    /// The log of one frame.
    fn log(&mut self, a: &mut App) -> tiplog::Log {
        tiplog::take(&self.ctx);
        self.frame(a, 0.1);
        tiplog::take(&self.ctx)
    }

    /// Everything drawn after the pointer has rested on `p` for a while.
    fn hover(&mut self, a: &mut App, p: Pos2) -> Vec<String> {
        self.pointer = Some(p);
        let mut last = vec![];
        for _ in 0..5 {
            last = self.frame(a, 0.2);
        }
        last
    }

    fn away(&mut self, a: &mut App) {
        self.pointer = None;
        for _ in 0..3 {
            self.frame(a, 0.2);
        }
    }
}

/// Where each text was drawn (the middle of it), for finding words that no widget logs.
fn spots(s: &egui::Shape, out: &mut Vec<(Pos2, String)>) {
    match s {
        egui::Shape::Text(t) => out.push((
            t.pos + t.galley.rect.center().to_vec2(),
            t.galley.text().to_string(),
        )),
        egui::Shape::Vec(v) => {
            for x in v {
                spots(x, out);
            }
        }
        _ => {}
    }
}

fn text_of(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => {
            for x in v {
                text_of(x, out);
            }
        }
        _ => {}
    }
}

fn project() -> App {
    let mut a = App::new(None);
    a.ui.step = crate::app::Step::Operations;
    a.edit(None, |d| {
        d.loops.clear();
    });
    a.edit(None, |d| {
        d.loops.push(shapes::new_circle(
            [40.0, 40.0],
            10.0,
            OperationId::from_wire(1),
        ));
    });
    a.edit(None, |d| {
        d.loops.push(shapes::new_circle(
            [80.0, 40.0],
            10.0,
            OperationId::from_wire(1),
        ));
    });
    a.edit(None, |d| {
        patiocnc_core::ids::normalize(d);
    });
    a
}

/// Makes the last operation the active one, with its shapes selected and the others folded: its card is open.
fn open_last_op(a: &mut App) {
    a.after_doc_edit();
    if let Some(id) = a.doc.data().ops.last().map(|o| o.id) {
        a.edit(None, |d| {
            d.act = Some(id);
        });
        a.doc.set_selection(
            a.doc
                .data()
                .loops
                .iter()
                .filter(|l| l.uses_operation(id))
                .map(|l| l.id)
                .collect(),
        );
        a.ui.collapsed = a
            .doc
            .data()
            .ops
            .iter()
            .map(|o| o.id)
            .filter(|&o| o != id)
            .collect();
    }
}

fn show(texts: &[String], tip: &str) -> bool {
    // the whole text of the tooltip; a part of it would also match a sentence on the page
    texts.iter().any(|t| t == tip)
}

/// A tip may be wrapped over lines; this is its first words.
fn short(tip: &str) -> String {
    tip.chars().take(60).collect()
}

/// Checks one scene. Returns (pairs checked, labels without help, controls with help that no label was paired with).
fn check_scene(name: &str, a: &mut App, strict: bool) -> (usize, Vec<String>, Vec<String>) {
    let mut rig = Rig::new();
    rig.settle(a);
    let log = rig.log(a);
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    if std::env::var_os("TIPS_DUMP").is_some() {
        for (f, l, t) in &log.fields {
            eprintln!(
                "  field {:?} label {:?} \"{}\"",
                f.center(),
                l.map(|l| l.center()),
                short(t)
            );
        }
        for (l, t) in &log.labels {
            eprintln!("  label {:?} {t}", l.center());
        }
    }
    let mut problems: Vec<String> = vec![];
    let mut checked = 0;
    let mut hidden = 0;
    let mut paired_labels: Vec<Rect> = vec![];

    for (field, label, tip) in &log.fields {
        if !screen.contains_rect(*field) {
            continue;
        }
        // a field the pointer cannot reach (clipped by a scroll area, hidden under another window) has nothing to check
        rig.away(a);
        let on_field = rig.hover(a, field.center());
        if !show(&on_field, tip) {
            // a control scrolled out of a window's view cannot be reached by the pointer: then its label cannot either, and that is all right
            let label_shows = label.is_some_and(|l| {
                rig.away(a);
                let t = rig.hover(a, l.center());
                show(&t, tip)
            });
            if label_shows {
                problems.push(format!(
                    "[{name}] the label shows \"{}\" and the control at {:?} does not",
                    short(tip),
                    field.center()
                ));
            } else if label.is_none() {
                problems.push(format!(
                    "[{name}] hovering the control at {:?} did not show \"{}\"",
                    field.center(),
                    short(tip)
                ));
            } else {
                hidden += 1;
            }
            continue;
        }
        if let Some(l) = label {
            paired_labels.push(*l);
            rig.away(a);
            let on_label = rig.hover(a, l.center());
            if !show(&on_label, tip) {
                problems.push(format!(
                    "[{name}] hovering the label at {:?} did not show \"{}\"",
                    l.center(),
                    short(tip)
                ));
            }
            // the label must show its own help and not that of its neighbours
            for (_, _, other) in log.fields.iter().filter(|(_, ol, _)| *ol != Some(*l)) {
                if other != tip && show(&on_label, other) {
                    problems.push(format!(
                        "[{name}] the label at {:?} shows another control's help: \"{}\"",
                        l.center(),
                        short(other)
                    ));
                }
            }
            checked += 1;
        }
    }
    for (r, text) in &log.painted {
        rig.away(a);
        let t = rig.hover(a, r.center());
        if !log.fields.iter().any(|(_, _, tip)| show(&t, tip)) {
            problems.push(format!(
                "[{name}] the painted text \"{text}\" shows no help"
            ));
        }
        checked += 1;
    }
    rig.away(a);
    let nothing = rig.hover(a, Pos2::new(3.0, 3.0));
    for (_, _, tip) in &log.fields {
        if show(&nothing, tip) {
            problems.push(format!(
                "[{name}] help shows with the pointer in a corner: \"{}\"",
                short(tip)
            ));
        }
    }

    // controls with help that sit right after a label which did not get it: the pairing missed a row
    let mut unpaired_fields = vec![];
    for (field, label, tip) in &log.fields {
        if label.is_some() {
            continue;
        }
        let near = log.labels.iter().find(|(l, _)| {
            !paired_labels.contains(l)
                && l.right() <= field.left() + 1.0
                && field.left() - l.right() <= 60.0
                && l.center().y >= field.top() - 3.0
                && l.center().y <= field.bottom() + 3.0
        });
        if let Some((l, text)) = near {
            let m = format!("[{name}] the control with \"{}\" has the label \"{text}\" at {:?} beside it, and the label did not get the help", short(tip), l.center());
            if strict {
                problems.push(m);
            } else {
                unpaired_fields.push(m);
            }
        }
    }
    let without: Vec<String> = log
        .labels
        .iter()
        .filter(|(l, _)| !paired_labels.contains(l) && screen.contains_rect(*l))
        .map(|(_, t)| format!("[{name}] {t}"))
        .collect();
    if std::env::var_os("TIPS_REPORT").is_some() {
        eprintln!("{name}: {} labels, {} controls with help, {} pairs checked, {} out of reach (scrolled away)", log.labels.len(), log.fields.len(), checked, hidden);
        for w in &without {
            eprintln!("   no help: {w}");
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    (checked, without, unpaired_fields)
}

// ---- the helper on its own -------------------------------------------------------------------------------------------------

#[test]
fn a_label_takes_the_help_of_the_field_right_after_it() {
    use crate::widgets::{label_cell, Tip};
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let mut v = 1.0_f64;
    let mut pos: Option<Pos2>;
    let mut seen: Vec<String> = vec![];
    let mut rects: Vec<Rect> = vec![];
    let mut last_sent: Option<Option<Pos2>> = None;
    let mut run = |pos: Option<Pos2>, t: &mut f64, rects: &mut Vec<Rect>| -> Vec<String> {
        *t += 0.2;
        // a move only when the pointer moves (every `PointerMoved` restarts egui's tooltip delay)
        let ev = if Some(pos) == last_sent {
            vec![]
        } else {
            last_sent = Some(pos);
            vec![match pos {
                Some(p) => egui::Event::PointerMoved(p),
                None => egui::Event::PointerGone,
            }]
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            time: Some(*t),
            events: ev,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::Grid::new("g").num_columns(2).show(ui, |ui| {
                    let l = label_cell(ui, 100.0, "One");
                    rects.clear();
                    rects.push(l.rect);
                    crate::widgets::num(ui, [60.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "")
                        .tip("help one");
                    ui.end_row();
                    let l = label_cell(ui, 100.0, "Two");
                    rects.push(l.rect);
                    crate::widgets::num(ui, [60.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "");
                    ui.end_row();
                    let l = label_cell(ui, 100.0, "Three");
                    rects.push(l.rect);
                    crate::widgets::num(ui, [60.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "")
                        .tip("help three");
                    ui.end_row();
                });
            });
        });
        let mut texts = vec![];
        for c in &out.shapes {
            text_of(&c.shape, &mut texts);
        }
        texts
    };
    for _ in 0..3 {
        run(None, &mut t, &mut rects);
    }
    let (one, two, three) = (rects[0], rects[1], rects[2]);
    pos = Some(one.center());
    for _ in 0..6 {
        seen = run(pos, &mut t, &mut rects);
    }
    assert!(seen.iter().any(|s| s == "help one"), "label One: {seen:?}");
    pos = Some(two.center());
    for _ in 0..6 {
        seen = run(pos, &mut t, &mut rects);
    }
    assert!(
        !seen.iter().any(|s| s.starts_with("help")),
        "label Two has a field without help, so none: {seen:?}"
    );
    pos = Some(three.center());
    for _ in 0..6 {
        seen = run(pos, &mut t, &mut rects);
    }
    assert!(
        seen.iter().any(|s| s == "help three") && !seen.iter().any(|s| s == "help one"),
        "label Three: {seen:?}"
    );
    let _ = pos;
}

#[test]
fn two_pairs_on_one_row_keep_their_own_help() {
    use crate::widgets::{label_cell, Tip};
    let ctx = egui::Context::default();
    let mut v = 1.0_f64;
    let mut t = 0.0;
    let mut labels: Vec<Rect> = vec![];
    let mut fields: Vec<Rect> = vec![];
    let mut last_sent: Option<Option<Pos2>> = None;
    let mut go = |p: Option<Pos2>,
                  t: &mut f64,
                  labels: &mut Vec<Rect>,
                  fields: &mut Vec<Rect>|
     -> Vec<String> {
        *t += 0.2;
        // a move only when the pointer moves (every `PointerMoved` restarts egui's tooltip delay)
        let ev = if Some(p) == last_sent {
            vec![]
        } else {
            last_sent = Some(p);
            vec![match p {
                Some(p) => egui::Event::PointerMoved(p),
                None => egui::Event::PointerGone,
            }]
        };
        let out = crate::headless::run_ui(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(700.0, 300.0))),
                time: Some(*t),
                events: ev,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        labels.clear();
                        fields.clear();
                        labels.push(label_cell(ui, 80.0, "Columns").rect);
                        fields.push(
                            crate::widgets::num(ui, [50.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "")
                                .tip("columns help")
                                .rect,
                        );
                        labels.push(label_cell(ui, 80.0, "Rows").rect);
                        fields.push(
                            crate::widgets::num(ui, [50.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "")
                                .tip("rows help")
                                .rect,
                        );
                    });
                });
            },
        );
        let mut texts = vec![];
        for c in &out.shapes {
            text_of(&c.shape, &mut texts);
        }
        texts
    };
    for _ in 0..3 {
        go(None, &mut t, &mut labels, &mut fields);
    }
    let (l0, l1) = (labels[0], labels[1]);
    let mut seen = vec![];
    for _ in 0..6 {
        seen = go(Some(l1.center()), &mut t, &mut labels, &mut fields);
    }
    assert!(
        seen.iter().any(|s| s == "rows help") && !seen.iter().any(|s| s == "columns help"),
        "{seen:?}"
    );
    for _ in 0..6 {
        seen = go(Some(l0.center()), &mut t, &mut labels, &mut fields);
    }
    assert!(
        seen.iter().any(|s| s == "columns help") && !seen.iter().any(|s| s == "rows help"),
        "{seen:?}"
    );
}

#[test]
fn a_label_in_an_earlier_frame_or_on_another_row_is_never_paired() {
    use crate::widgets::{label_cell, Tip};
    let ctx = egui::Context::default();
    let mut v = 1.0_f64;
    // the label is drawn in one frame, the control in the next: no pair
    let mut lrect = Rect::NOTHING;
    let _ = crate::headless::run_ui(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
            time: Some(0.1),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                lrect = label_cell(ui, 80.0, "Alone").rect;
            });
        },
    );
    tiplog::take(&ctx);
    let _ = crate::headless::run_ui(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
            time: Some(0.2),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(lrect.width() + 4.0);
                    crate::widgets::num(ui, [50.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "")
                        .tip("stray help");
                });
            });
        },
    );
    let log = tiplog::take(&ctx);
    assert!(log.fields.iter().all(|(_, l, _)| l.is_none()), "{log:?}");
    // a label on one row and a control on the next row
    let _ = crate::headless::run_ui(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
            time: Some(0.3),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                label_cell(ui, 80.0, "Row one");
                ui.end_row();
                ui.add_space(60.0);
                crate::widgets::num(ui, [50.0, 22.0], &mut v, 0.0, 10.0, 0.1, 1, "")
                    .tip("row two help");
            });
        },
    );
    let log = tiplog::take(&ctx);
    assert!(log.fields.iter().all(|(_, l, _)| l.is_none()), "{log:?}");
}

// ---- the program's own windows ---------------------------------------------------------------------------------------------

#[test]
fn the_machines_window_shows_help_on_labels_and_fields() {
    let mut a = project();
    a.ui.win.machines = true;
    let r = check_scene("machines", &mut a, true);
    assert!(r.0 >= 5, "only {} pairs found", r.0);
}

/// The texts of the machines window that are not drawn by the shared label: they show the help of their control. (Line numbers is a
/// setting of the post: the Post tab's tests check it.)
#[test]
fn the_texts_next_to_the_machines_checkboxes_show_their_help() {
    let mut a = project();
    a.ui.win.machines = true;
    let id = a
        .doc
        .data()
        .machine
        .as_ref()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| a.libs.machines.def.clone());
    if let Some(m) = a.libs.machines.list.iter_mut().find(|m| m.id == id) {
        m.holder_on = true;
        m.holder = Some(30.0);
    }
    a.edit(None, |d| {
        if let Some(m) = d.machine.as_mut() {
            m.holder_on = true;
            m.holder = Some(30.0);
        }
    });
    let mut rig = Rig::new();
    rig.settle(&mut a);
    rig.pointer = None;
    rig.t += 0.1;
    let out = crate::headless::run_ui(
        &rig.ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            time: Some(rig.t),
            ..Default::default()
        },
        |ui| a.ui_frame(ui),
    );
    let mut at = vec![];
    for c in &out.shapes {
        spots(&c.shape, &mut at);
    }
    for (word, tip) in [
        ("Time correction ×", "Multiplies the estimated time to account for acceleration and corners"),
        ("Acceleration (mm/s²)", "How fast the machine speeds up and slows down (Grbl's $120 to $122). With a value here the time estimate and the playback account for the ramps and the corners; leave 0 to use the plain length / feed times the correction."),
        ("Corner deviation (mm)", "How closely the path may cut a corner off (Grbl's $11, 0.01 mm by default): the larger it is, the faster corners are taken. Used with the acceleration."),
        ("Acceleration Y (mm/s²)", "Grbl's $121 (Y) and $122 (Z) where they differ from the first value: Z is often much slower than X and Y, and it decides how fast the machine plunges and ramps. 0 = the same as the first."),
        ("Acceleration Z (mm/s²)", "Grbl's $121 (Y) and $122 (Z) where they differ from the first value: Z is often much slower than X and Y, and it decides how fast the machine plunges and ramps. 0 = the same as the first."),
        ("Check it against the clamps", "Off by default. When on, give the holder's diameter here and each tool's stick-out in the tool manager: the warnings and the 3D preview then check the holder against the clamps and draw it."),
    ] {
        let p = at.iter().find(|(_, t)| t == word).unwrap_or_else(|| panic!("\"{word}\" is not drawn")).0;
        rig.away(&mut a);
        let shown = rig.hover(&mut a, p);
        assert!(show(&shown, tip), "hovering \"{word}\" at {p:?} shows no help");
    }
}

#[test]
fn the_machines_window_with_the_holder_on_shows_its_rows_too() {
    let mut a = project();
    a.ui.win.machines = true;
    let id = a
        .doc
        .data()
        .machine
        .as_ref()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| a.libs.machines.def.clone());
    if let Some(m) = a.libs.machines.list.iter_mut().find(|m| m.id == id) {
        m.holder_on = true;
        m.holder = Some(30.0);
    }
    a.edit(None, |d| {
        if let Some(m) = d.machine.as_mut() {
            m.holder_on = true;
            m.holder = Some(30.0);
        }
    });
    let r = check_scene("machines-holder", &mut a, true);
    assert!(r.0 >= 6, "only {} pairs found", r.0);
}

/// The Post tab: the post's drop-down beside its label, and every setting of the form, a built-in's (line numbers, arcs, the
/// start and end code) and the TX-35's (the switches and the park height with its unit): the help on the control and on its title.
#[test]
fn the_post_tab_shows_help_on_the_post_and_its_settings() {
    let mut a = project();
    a.libs.mach_store = patiocnc_core::machines::Store::none();
    a.ui.win.machines = true;
    a.libs.mach_tab = crate::machmgr::MachTab::Post;
    let id = a.libs.machines.def.clone();
    a.libs.mach_sel = id.clone();
    patiocnc_core::machines::set_post(a.libs.machines.get_mut(&id).unwrap(), "builtin:grbl");
    let r = check_scene("post-grbl", &mut a, true);
    assert!(r.0 >= 3, "only {} pairs found", r.0);
    let mut a = project();
    crate::audit::with_tx35(&mut a);
    a.ui.win.machines = true;
    a.libs.mach_tab = crate::machmgr::MachTab::Post;
    let r = check_scene("post-tx35", &mut a, true);
    assert!(r.0 >= 2, "only {} pairs found", r.0);
}

/// The Tool rack tab and the tool manager's slot row: each control shows its help, and the slot's label shares it.
#[test]
fn the_tool_rack_tab_and_the_slot_row_show_their_help() {
    let mut a = project();
    crate::audit::tx35_project(&mut a);
    // (the project's operation cards would sit under the windows, where the pointer cannot reach them)
    a.ui.show_left = false;
    a.ui.show_right = false;
    a.libs.mach_sel = "tx35".into();
    a.ui.win.machines = true;
    a.libs.mach_tab = crate::machmgr::MachTab::Rack;
    check_scene("tool-rack", &mut a, true);
    let mut a = project();
    crate::audit::tx35_project(&mut a);
    a.ui.show_left = false;
    a.ui.show_right = false;
    a.ui.win.tools = true;
    a.libs.tool_sel = a.libs.machines.get("tx35").unwrap().tool_table[0]
        .tool_id
        .clone();
    let r = check_scene("tools-slot", &mut a, true);
    assert!(r.0 >= 3, "only {} pairs found", r.0);
    // the slot row's label shows the help of the slot beside it
    let mut rig = Rig::new();
    rig.settle(&mut a);
    rig.t += 0.1;
    let out = crate::headless::run_ui(
        &rig.ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            time: Some(rig.t),
            ..Default::default()
        },
        |ui| a.ui_frame(ui),
    );
    let mut at = vec![];
    for c in &out.shapes {
        spots(&c.shape, &mut at);
    }
    let p = at
        .iter()
        .find(|(_, t)| t == "Rack slot")
        .expect("the slot row")
        .0;
    let shown = rig.hover(&mut a, p);
    assert!(show(&shown, "The slot this tool sits in on the project's machine (T#) and its length offset (H#). Set it on the machine's Tool rack tab."));
    assert!(
        at.iter().any(|(_, t)| t.starts_with("T11, H11 on")),
        "the slot is shown"
    );
}

#[test]
fn the_job_summary_shows_help_on_the_work_coordinates_label_and_drop_down() {
    let mut a = project();
    a.ui.show_export_tab(crate::app::ExportTab::Export);
    // the rows above are read beside the window, and would move it
    let _ = crate::fuzz::settle(&mut a);
    a.finish_summary();
    let r = check_scene("job-summary", &mut a, true);
    assert!(r.0 >= 1, "only {} pairs found", r.0);
}

#[test]
fn the_tool_window_shows_help_on_labels_and_fields() {
    let mut a = project();
    a.ui.win.tools = true;
    let r = check_scene("tools", &mut a, true);
    assert!(r.0 >= 3, "only {} pairs found", r.0);
}

#[test]
fn every_tool_shape_in_the_tool_window() {
    let ids: Vec<String> = project()
        .doc
        .data()
        .tools
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert!(!ids.is_empty());
    for (i, id) in ids.iter().enumerate() {
        let mut a = project();
        a.ui.win.tools = true;
        a.libs.tool_sel = id.clone();
        check_scene(&format!("tool-{i}"), &mut a, true);
    }
}

#[test]
fn the_small_dialogs_show_help_on_labels_and_fields() {
    for (name, setup) in [
        (
            "array",
            (|a: &mut App| {
                a.open_tool_window(ToolWin::Array);
                a.doc
                    .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
            }) as fn(&mut App),
        ),
        ("corners", |a: &mut App| {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }),
        ("clean", |a: &mut App| {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::clean::ID));
        }),
        ("offset", |a: &mut App| {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        }),
    ] {
        let mut a = project();
        setup(&mut a);
        check_scene(name, &mut a, true);
    }
}

fn project_for_card(kind: patiocnc_core::opkind::OpKind) -> App {
    let mut a = project();
    if kind == patiocnc_core::opkind::OpKind::Drill {
        a.add_loop(shapes::new_point([10., 10.], None));
    } else {
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    }
    let sel = a.doc.selection().clone();
    let _ = a.edit(None, |d| shapes::add_operation(d, &sel, kind));
    a
}

#[test]
fn every_operation_card_shows_help_on_labels_and_fields() {
    for kind in [
        patiocnc_core::opkind::OpKind::Outside,
        patiocnc_core::opkind::OpKind::Inside,
        patiocnc_core::opkind::OpKind::Online,
        patiocnc_core::opkind::OpKind::Pocket,
        patiocnc_core::opkind::OpKind::VCarve,
        patiocnc_core::opkind::OpKind::Drill,
        patiocnc_core::opkind::OpKind::Bore,
        patiocnc_core::opkind::OpKind::Chamfer,
        patiocnc_core::opkind::OpKind::Inlay,
        patiocnc_core::opkind::OpKind::Plug,
        patiocnc_core::opkind::OpKind::Draw,
    ] {
        let mut a = project_for_card(kind);
        open_last_op(&mut a);
        check_scene(&format!("op-{kind}"), &mut a, true);
    }
}

#[test]
fn the_operation_card_with_its_options_open() {
    for kind in [
        patiocnc_core::opkind::OpKind::Pocket,
        patiocnc_core::opkind::OpKind::Outside,
        patiocnc_core::opkind::OpKind::Plug,
    ] {
        let mut a = project();
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        let sel = a.doc.selection().clone();
        let _ = a.edit(None, |d| shapes::add_operation(d, &sel, kind));
        a.edit(None, |d| {
            if let Some(o) = d.ops.last_mut() {
                o.p.pause = Some("1".into());
                o.p.air = true;
                o.p.lead = Some(2.0);
                o.p.tabs = true;
            }
        });
        open_last_op(&mut a);
        check_scene(&format!("op-open-{kind}"), &mut a, true);
    }
}

#[test]
fn the_text_and_trace_windows_show_help_on_labels_and_fields() {
    let mut a = project();
    a.canvas.mode = crate::app::Mode::Text;
    a.tools.text.open = true;
    a.tools.text.pos = Some([10.0, 20.0]);
    a.tools.text.content = "Hello".into();
    check_scene("text", &mut a, true);
    let mut a = project();
    a.tools.trace.open = true;
    check_scene("trace", &mut a, true);
}

/// The pass depth of an operation explains itself on its label and on its field (a peck for a drill).
#[test]
fn the_pass_depth_has_help_on_its_label_and_its_field() {
    for (kind, word, tip) in [
        (patiocnc_core::opkind::OpKind::Pocket, "Pass", "Maximum depth of a single pass: the cut goes down in passes of this depth until the full depth is reached"),
        (patiocnc_core::opkind::OpKind::Outside, "Pass", "Maximum depth of a single pass: the cut goes down in passes of this depth until the full depth is reached"),
        (patiocnc_core::opkind::OpKind::Drill, "Peck", "Depth of one peck: the drill goes this deep, lifts to clear the chips and goes in again until the full depth is reached"),
    ] {
        let mut a = project_for_card(kind);
        open_last_op(&mut a);
        let mut rig = Rig::new();
        rig.settle(&mut a);
        tiplog::take(&rig.ctx);
        rig.pointer = None;
        rig.t += 0.1;
        let out = crate::headless::run_ui(&rig.ctx, egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)), time: Some(rig.t), ..Default::default() }, |ui| a.ui_frame(ui));
        let log = tiplog::take(&rig.ctx);
        let mut at = vec![];
        for c in &out.shapes { spots(&c.shape, &mut at); }
        let label = at.iter().find(|(_, t)| t == word).unwrap_or_else(|| panic!("[{kind}] \"{word}\" is not drawn")).0;
        let field = log.fields.iter().find(|(_, _, t)| t == tip).unwrap_or_else(|| panic!("[{kind}] no control has the pass depth help")).0;
        for (what, p) in [("label", label), ("field", field.center())] {
            rig.away(&mut a);
            let shown = rig.hover(&mut a, p);
            assert!(show(&shown, tip), "[{kind}] hovering the {what} at {p:?} shows no help");
        }
    }
}

/// A font name too long for its row in the font list is cut with an ellipsis and fits; a short one is left alone.
#[test]
fn a_long_name_is_cut_to_fit_its_row() {
    let ctx = egui::Context::default();
    let _ = crate::headless::run_ui(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 300.0))),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let width = |s: &str| {
                    ui.fonts_mut(|f| {
                        f.layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE)
                            .size()
                            .x
                    })
                };
                for name in [
                    "Noto Sans Tamil Condensed Medium Condensed",
                    "Noto Sans Tamil ExtraCondensed SemiBold Condensed",
                    "A",
                    "",
                    "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
                ] {
                    for max in [60.0_f32, 150.0, 260.0] {
                        let cut = crate::widgets::elide_text(ui, name, max);
                        assert!(
                            width(&cut) <= max + 0.01,
                            "\"{cut}\" is {} wide, room for {max}",
                            width(&cut)
                        );
                        if width(name) <= max {
                            assert_eq!(cut, name);
                        } else {
                            assert!(cut.ends_with('…') && cut.len() > 1 || cut == "…", "{cut:?}");
                        }
                    }
                }
            });
        },
    );
}

/// The options most jobs do not need are behind the Advanced toggle of the operation card: hidden at first, shown for every card with it,
/// and an option that is on is shown even while they are hidden.
#[test]
fn advanced_options_hide_until_asked_but_one_that_is_on_stays() {
    let mut a = project();
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    let sel = a.doc.selection().clone();
    let _ = a.edit(None, |d| {
        shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Pocket)
    });
    open_last_op(&mut a);
    let mut rig = Rig::new();
    let has = |t: &[String], s: &str| t.iter().any(|x| x == s);
    rig.settle(&mut a);
    let t = rig.frame(&mut a, 0.1);
    assert!(has(&t, "Advanced options"), "the toggle is there");
    for s in [
        "Air cut (run without cutting)",
        "Pause afterwards",
        "Custom feeds and speeds",
        "Helical entry",
        "Slow down in tight corners",
    ] {
        assert!(!has(&t, s), "{s} is hidden at first");
    }
    assert!(
        has(&t, "Holding tabs") || has(&t, "Finishing pass"),
        "the everyday options stay"
    );
    // an option that is on shows while the others stay hidden, and the toggle counts it
    a.edit(None, |d| {
        d.ops.last_mut().unwrap().p.air = true;
    });
    rig.settle(&mut a);
    let t = rig.frame(&mut a, 0.1);
    assert!(has(&t, "Air cut (run without cutting)") && !has(&t, "Pause afterwards"));
    assert!(
        has(&t, "Advanced options (1 on)"),
        "{:?}",
        t.iter()
            .filter(|x| x.starts_with("Advanced"))
            .collect::<Vec<_>>()
    );
    // the toggle shows them all, and the app keeps the choice
    a.ui.show_op_advanced = true;
    rig.settle(&mut a);
    let t = rig.frame(&mut a, 0.1);
    for s in [
        "Pause afterwards",
        "Custom feeds and speeds",
        "Helical entry",
        "Slow down in tight corners",
    ] {
        assert!(has(&t, s), "{s} shows with the toggle");
    }
    assert!(a.ui.show_op_advanced);
}
