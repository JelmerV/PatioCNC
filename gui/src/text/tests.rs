use super::*;
use patiocnc_core::selection::Selection;

fn placed(content: &str) -> App {
    let mut a = App::new(None);
    a.tools.text.content = content.into();
    a.tools.text.sel = a
        .tools
        .text
        .fonts
        .iter()
        .position(|f| f.label == "Hack")
        .unwrap();
    a.tools.text.pos = Some([10.0, 20.0]);
    a.tools.text.size = 12.0;
    place(&mut a);
    a
}

fn bbox(a: &App, gid: i64) -> [f64; 4] {
    shapes::bbox_many(a.doc.data().loops.iter().filter(|l| l.grp == Some(gid))).unwrap()
}

#[test]
fn the_text_being_edited_is_faded_while_its_preview_shows() {
    let mut a = placed("Hi");
    a.edit(None, |d| {
        d.loops.push(shapes::new_circle([100.0, 100.0], 5.0, None));
    });
    let gid = a.doc.data().groups[0].id;
    let n = a.doc.data().loops.len();
    let letters: Vec<usize> = (0..n)
        .filter(|&i| a.doc.data().loops[i].grp == Some(gid))
        .collect();
    let other = n - 1;
    assert!(!letters.is_empty() && !letters.contains(&other));
    // nothing is faded while the text is just selected
    assert!((0..n).all(|i| !a.dimmed_by_preview(i)));
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    a.tools.text.refresh();
    assert!(!a.tools.text.preview.is_empty());
    // editing: the letters of the text are faded, the other shapes are not
    assert!(letters.iter().all(|&i| a.dimmed_by_preview(i)));
    assert!(!a.dimmed_by_preview(other));
    // no preview yet (nothing to compare with): nothing is faded
    let keep = std::mem::take(&mut a.tools.text.preview);
    assert!(letters.iter().all(|&i| !a.dimmed_by_preview(i)));
    a.tools.text.preview = keep;
    // another text placed fresh is not the one being edited
    a.tools.text.edit = None;
    assert!(
        letters.iter().all(|&i| !a.dimmed_by_preview(i)),
        "a new text has no original to fade"
    );
    // closed again (Update or Cancel): back to normal
    a.tools.text.edit = Some(gid);
    a.tools.text.open = false;
    assert!(letters.iter().all(|&i| !a.dimmed_by_preview(i)));
    // a tool's own ghost still fades what it replaces
    a.canvas.ghost.hide.insert(other);
    assert!(a.dimmed_by_preview(other));
}

#[test]
fn placed_text_is_a_group_that_remembers_its_settings() {
    let a = placed("Hi");
    let g = &a.doc.data().groups[0];
    assert_eq!(g.text.as_ref().unwrap().content, "Hi");
    assert_eq!(g.name, "Text: Hi");
    assert!(
        !a.doc.data().loops.is_empty() && a.doc.data().loops.iter().all(|l| l.grp == Some(g.id))
    );
    assert_eq!(a.selected_text(), Some(g.id));
}

#[test]
fn text_stays_editable_after_it_is_moved_scaled_and_turned() {
    let mut a = placed("Hi");
    let gid = a.doc.data().groups[0].id;
    let b = bbox(&a, gid);
    // scale to twice the size, keeping the shape, then turn by 30 degrees about the centre, then move
    a.edit(None, |d| {
        let mut refs: Vec<&mut LoopData> = d.loops.iter_mut().collect();
        shapes::fit_to_bbox(
            &mut refs,
            b,
            [
                b[0] + 5.0,
                b[1] + 5.0,
                b[0] + 5.0 + (b[2] - b[0]) * 2.0,
                b[1] + 5.0 + (b[3] - b[1]) * 2.0,
            ],
        );
    });
    let b2 = bbox(&a, gid);
    let (cx, cy) = ((b2[0] + b2[2]) / 2.0, (b2[1] + b2[3]) / 2.0);
    a.edit(None, |d| {
        for l in d.loops.iter_mut() {
            shapes::rotate_about(l, cx, cy, 30.0);
            shapes::translate(l, 7.0, -3.0);
        }
    });
    let before = bbox(&a, gid);
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert_eq!(a.tools.text.edit, Some(gid));
    assert!(
        (a.tools.text.size - 24.0).abs() < 0.05,
        "size {}",
        a.tools.text.size
    );
    assert!(
        (a.tools.text.angle - 30.0).abs() < 0.05,
        "angle {}",
        a.tools.text.angle
    );
    // setting the same text again lands on the same place
    a.tools.text.refresh();
    let again = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
    for i in 0..4 {
        assert!(
            (again[i] - before[i]).abs() < 0.3,
            "{again:?} vs {before:?}"
        );
    }
    // change the words and update: the group keeps its id and the new letters keep the size and the turn
    a.tools.text.content = "Hello".into();
    place(&mut a);
    assert_eq!(a.doc.data().groups.len(), 1);
    assert_eq!(
        a.doc.data().groups[0].text.as_ref().unwrap().content,
        "Hello"
    );
    assert!((a.doc.data().groups[0].text.as_ref().unwrap().size - 24.0).abs() < 0.05);
    let after = bbox(&a, gid);
    assert!(
        after[2] - after[0] > before[2] - before[0],
        "Hello is wider than Hi"
    );
    // and it can be edited again
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert!((a.tools.text.angle - 30.0).abs() < 0.05);
}

#[test]
fn text_edited_as_shapes_becomes_plain_outlines() {
    let mut a = placed("Hi");
    let gid = a.doc.data().groups[0].id;
    a.edit(None, |d| d.loops[0].pts.moving()[0] += 3000); // one point pulled away
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert!(a.doc.data().groups.is_empty());
    assert!(a.doc.data().loops.iter().all(|l| l.grp.is_none()));
    assert!(a.ui.error.is_some());
}

/// A letter changed in Edit points, however little, is not set again from the settings: the text becomes outlines, with a note.
#[test]
fn a_text_with_a_letter_changed_in_edit_points_becomes_plain_outlines() {
    use patiocnc_core::commands::curves;
    let mut a = placed("Hi");
    let gid = a.doc.data().groups[0].id;
    let id = a.doc.data().loops[0].id;
    let l = curves::shape_to_edit(&a.doc, id).unwrap();
    let c = l.native().unwrap().contour();
    let [x, y] = c.node(0).unwrap();
    let c = c.with_node(0, [x + 0.002, y]).unwrap();
    curves::set_contour(&mut a.doc, id, c, false).unwrap();
    let edited = a.doc.data().loops.clone();
    assert_eq!(a.doc.data().groups.len(), 1, "still a text until then");
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert!(a.doc.data().groups.is_empty());
    assert!(a.ui.error.is_some());
    for (l, was) in a.doc.data().loops.iter().zip(&edited) {
        assert_eq!((&l.pts, &l.cv, l.grp), (&was.pts, &was.cv, None));
    }
}

#[test]
fn to_outlines_keeps_the_letters() {
    let mut a = placed("Hi");
    let gid = a.doc.data().groups[0].id;
    let n = a.doc.data().loops.len();
    a.text_to_outlines(gid);
    assert_eq!(a.doc.data().loops.len(), n);
    assert!(a.doc.data().groups.is_empty());
}

#[test]
fn clicking_a_letter_selects_the_whole_text() {
    let a = placed("Hi");
    let gid = a.doc.data().groups[0].id;
    let letters: Selection = a
        .doc
        .data()
        .loops
        .iter()
        .filter(|l| l.grp == Some(gid))
        .map(|l| l.id)
        .collect();
    assert_eq!(letters.len(), a.doc.data().loops.len());
    for l in &a.doc.data().loops {
        assert_eq!(
            a.text_siblings(l.id).into_iter().collect::<Selection>(),
            letters,
            "every letter brings the whole text"
        );
    }
}

#[test]
fn undo_and_redo_of_a_text_edit_keep_the_whole_text_selected() {
    let mut a = placed("Hi");
    let gid = a.doc.data().groups[0].id;
    let letters = |a: &App| {
        a.doc
            .data()
            .loops
            .iter()
            .filter(|l| l.grp == Some(gid))
            .map(|l| l.id)
            .collect::<Selection>()
    };
    let short = letters(&a);
    // edit it to a longer text
    assert!(begin_edit(&mut a, gid));
    a.tools.text.content = "Hello there".into();
    place(&mut a);
    let long = letters(&a);
    assert!(long.len() > short.len());
    assert_eq!(*a.doc.selection(), long);
    a.do_undo();
    assert_eq!(letters(&a), short);
    assert_eq!(
        *a.doc.selection(),
        short,
        "the short text is selected as a whole"
    );
    a.do_redo();
    assert_eq!(letters(&a), long);
    assert_eq!(*a.doc.selection(), long, "and so is the long one again");
}

#[test]
fn fit_to_width_sets_the_height_and_is_remembered() {
    let mut a = App::new(None);
    a.tools.text.content = "Hello".into();
    a.tools.text.pos = Some([10.0, 20.0]);
    a.tools.text.fit_on = true;
    a.tools.text.fit_w = 80.0;
    a.tools.text.refresh();
    let b = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
    assert!((b[2] - b[0] - 80.0).abs() < 0.3, "{}", b[2] - b[0]);
    // longer text, same width: smaller letters
    let h = a.tools.text.size;
    a.tools.text.content = "Hello there".into();
    a.tools.text.refresh();
    let b = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
    assert!((b[2] - b[0] - 80.0).abs() < 0.3 && a.tools.text.size < h);
    place(&mut a);
    let gid = a.doc.data().groups[0].id;
    assert!((a.doc.data().groups[0].text.as_ref().unwrap().fit_width - 80.0).abs() < 1e-9);
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert!(a.tools.text.fit_on && (a.tools.text.fit_w - 80.0).abs() < 1e-6);
}

#[test]
fn arc_text_warns_when_longer_than_the_circle_and_follows_the_angle() {
    let mut a = App::new(None);
    a.tools.text.content = "HELLO WORLD".into();
    a.tools.text.pos = Some([50.0, 50.0]);
    a.tools.text.size = 10.0;
    a.tools.text.flow = Flow::Arc;
    a.tools.text.radius = 10.0;
    a.tools.text.refresh();
    assert!(
        a.tools
            .text
            .err
            .as_deref()
            .is_some_and(|e| e.contains("overlap")),
        "{:?}",
        a.tools.text.err
    );
    a.tools.text.radius = 80.0;
    a.tools.text.refresh();
    assert!(a.tools.text.err.is_none());
    let top = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
    a.tools.text.arc_deg = 270.0;
    a.tools.text.arc_in = true;
    a.tools.text.refresh();
    let bottom = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
    assert!(
        top != bottom,
        "moving the text round the circle changes the preview"
    );
}

#[test]
fn single_line_fonts_are_listed_first_and_make_open_strokes_that_stay_editable() {
    let mut a = App::new(None);
    assert!(
        !a.tools.text.is_line_font(),
        "a fresh tool starts on an outline font"
    );
    assert!(a.tools.text.fonts[0].label.starts_with("Single line"));
    a.tools.text.sel = a
        .tools
        .text
        .fonts
        .iter()
        .position(|f| f.label == "Single line · Roman")
        .unwrap();
    assert!(a.tools.text.is_line_font());
    a.tools.text.content = "Ciao è".into();
    a.tools.text.pos = Some([10.0, 20.0]);
    a.tools.text.size = 10.0;
    place(&mut a);
    let ls: Vec<&LoopData> = a.doc.data().loops.iter().collect();
    assert!(
        !ls.is_empty() && ls.iter().any(|l| l.c == 0),
        "open strokes"
    );
    assert_eq!(
        a.doc.data().groups[0].text.as_ref().unwrap().font,
        "Single line · Roman"
    );
    let gid = a.doc.data().groups[0].id;
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert_eq!(a.tools.text.edit, Some(gid), "still text, not outlines");
    assert!(a.tools.text.is_line_font());
    assert!(a
        .tools
        .text
        .name_preview(&egui::Context::default(), a.tools.text.sel)
        .is_none());
}

#[test]
fn kerning_and_spacing_are_remembered_and_the_text_stays_editable() {
    let mut a = App::new(None);
    a.tools.text.content = "AV To".into();
    a.tools.text.sel = a
        .tools
        .text
        .fonts
        .iter()
        .position(|f| f.label == "Ubuntu Light")
        .unwrap();
    a.tools.text.pos = Some([10.0, 20.0]);
    a.tools.text.size = 12.0;
    a.tools.text.kerning = true;
    a.tools.text.letter_pct = 5.0;
    a.tools.text.word_pct = 40.0;
    place(&mut a);
    let spec = a.doc.data().groups[0].text.clone().unwrap();
    assert!(
        spec.kerning && (spec.spacing - 0.6).abs() < 1e-9 && (spec.word_spacing - 4.8).abs() < 1e-9
    );
    let gid = a.doc.data().groups[0].id;
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert_eq!(a.tools.text.edit, Some(gid), "still text, not outlines");
    assert!(
        a.tools.text.kerning
            && (a.tools.text.letter_pct - 5.0).abs() < 1e-6
            && (a.tools.text.word_pct - 40.0).abs() < 1e-6
    );
    // the same text without kerning is wider (AV and To are pulled together with it)
    let w_on = {
        a.tools.text.refresh();
        let b = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
        b[2] - b[0]
    };
    a.tools.text.kerning = false;
    a.tools.text.refresh();
    let w_off = {
        let b = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
        b[2] - b[0]
    };
    assert!(w_on < w_off, "kerning tightens the text: {w_on} vs {w_off}");
}

/// An app with an oval (200 x 120 mm) on a 220 x 140 stock, selected, and the text tool along a shape.
fn oval_app() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.stock.w = 220.0;
    });
    a.edit(None, |d| {
        d.stock.h = 140.0;
    });
    a.edit(None, |d| {
        d.loops = vec![shapes::new_ellipse([10.0, 10.0], [210.0, 130.0], None)];
    });
    let first = a.doc.data().loops[0].id;
    a.doc.set_selection([first].into_iter().collect());
    a.tools.text.sel = a
        .tools
        .text
        .fonts
        .iter()
        .position(|f| f.label == "Hack")
        .unwrap();
    a.tools.text.content = "OVAL SIGN".into();
    a.tools.text.size = 12.0;
    a.tools.text.flow = Flow::Shape;
    a.tools.text.gap = 8.0;
    a.tools.text.path = a.doc.data().loops[0]
        .pts
        .chunks_exact(2)
        .map(|p| [p[0] as f64 / shapes::S, p[1] as f64 / shapes::S])
        .collect();
    a
}

#[test]
fn text_along_a_shape_follows_it_and_stays_editable() {
    let mut a = oval_app();
    // the stock zero is not the lower left corner here: the letters must still not be moved by it
    a.tools.text.pos = Some([123.0, 45.0]);
    place(&mut a);
    let g = a.doc.data().groups[0].clone();
    let spec = g.text.as_ref().unwrap();
    assert_eq!(spec.flow, Flow::Shape);
    assert!(
        (spec.radius - 8.0).abs() < 1e-9,
        "the distance from the edge is saved"
    );
    assert!(spec.path.len() > 50, "and the outline of the shape");
    // at the top of the oval, centred, and clear of the edge
    let b = bbox(&a, g.id);
    assert!(b[1] > 80.0 && b[3] < 123.0, "{b:?}");
    assert!(((b[0] + b[2]) / 2.0 - 110.0).abs() < 2.0, "{b:?}");
    // editing it brings back the shape and the distance, and putting it again changes nothing
    let before = bbox(&a, g.id);
    a.edit_text(g.id);
    a.tools.text.fonts = a.tools.text.fonts.clone();
    assert!(begin_edit(&mut a, g.id));
    assert_eq!(a.tools.text.flow, Flow::Shape);
    assert!((a.tools.text.gap - 8.0).abs() < 1e-9);
    assert!(a.tools.text.path.len() > 50);
    place(&mut a);
    let after = bbox(&a, g.id);
    for k in 0..4 {
        assert!((before[k] - after[k]).abs() < 0.05, "{before:?} {after:?}");
    }
}

#[test]
fn text_round_the_outside_of_a_shape_is_saved_and_stays_editable() {
    // the oval is 200 x 120 mm with its top at y = 130: round the outside, the letters are above it
    let mut a = oval_app();
    a.tools.text.outside = true;
    place(&mut a);
    let g = a.doc.data().groups[0].clone();
    assert!(g.text.as_ref().unwrap().outside, "the side is saved");
    let before = bbox(&a, g.id);
    assert!(before[1] > 130.0, "{before:?}");
    a.tools.text.outside = false;
    a.edit_text(g.id);
    assert!(begin_edit(&mut a, g.id));
    assert!(
        a.tools.text.outside,
        "and comes back when the text is edited"
    );
    place(&mut a);
    let after = bbox(&a, g.id);
    for k in 0..4 {
        assert!((before[k] - after[k]).abs() < 0.05, "{before:?} {after:?}");
    }
}

#[test]
fn text_along_a_shape_reports_a_missing_shape_and_text_that_is_too_long() {
    let mut a = oval_app();
    a.tools.text.path.clear();
    a.tools.text.refresh();
    assert!(a.tools.text.err.is_some() && a.tools.text.preview.is_empty());
    let mut a = oval_app();
    a.tools.text.content = "A VERY LONG LINE OF TEXT THAT CANNOT POSSIBLY GO ROUND THIS OVAL AT THIS SIZE, NOT EVEN ONCE OVER".into();
    a.tools.text.refresh();
    assert!(
        a.tools
            .text
            .err
            .as_deref()
            .is_some_and(|e| e.contains("long")),
        "{:?}",
        a.tools.text.err
    );
}

#[test]
fn the_bottom_of_the_shape_reads_left_to_right_facing_the_middle() {
    let mut a = oval_app();
    a.tools.text.arc_deg = 270.0;
    a.tools.text.arc_in = true;
    a.tools.text.refresh();
    let b = shapes::bbox_many(a.tools.text.preview.iter()).unwrap();
    assert!(
        b[3] < 60.0 && ((b[0] + b[2]) / 2.0 - 110.0).abs() < 2.0,
        "{b:?}"
    );
}

#[test]
fn a_closed_shape_can_be_taken_as_the_path_but_a_line_or_a_letter_cannot() {
    let mut a = oval_app();
    let oval = a.doc.data().loops[0].id;
    assert!(shape_path(&a, oval).is_some_and(|p| p.len() > 50));
    assert!(shape_path(&a, ObjectId::from_wire(oval.get() + 5)).is_none());
    let mut ln = a.doc.data().loops[0].clone();
    ln.id = patiocnc_core::ids::ObjectId::NONE;
    ln.c = 0;
    ln.pts = patiocnc_core::model::Points::new(vec![0, 0, 10000, 10000]);
    a.edit(None, |d| d.loops.push(ln));
    let line = a.doc.data().loops[1].id;
    assert!(shape_path(&a, line).is_none(), "an open line has no inside");
}

/// The selected shape is found by its id, not by its place in the drawing list: with an open line
/// listed first, selecting the oval (third in the list) still offers the oval as the path.
#[test]
fn the_selected_shape_is_found_by_id_not_by_list_position() {
    let mut a = oval_app();
    let mut ln = a.doc.data().loops[0].clone();
    ln.id = patiocnc_core::ids::ObjectId::NONE;
    ln.c = 0;
    ln.pts = patiocnc_core::model::Points::new(vec![0, 0, 10000, 10000]);
    a.edit(None, |d| d.loops.insert(0, ln.clone()));
    a.edit(None, |d| d.loops.insert(0, ln));
    // the oval is third in the list; the id 2 belongs to a line, which an index lookup would take
    let oval = a.doc.data().loops[2].id;
    assert_ne!(oval.get(), 2);
    a.doc.set_selection([oval].into_iter().collect());
    let p = selected_shape(&a)
        .map(|(_, p)| p)
        .expect("the selected oval is a path");
    assert!(p.len() > 50);
    let line = a.doc.data().loops[0].id;
    a.doc.set_selection([line].into_iter().collect());
    assert!(selected_shape(&a).is_none(), "an open line has no inside");
}

/// Tab and Shift+Tab, pressed over and over in the open Text window, never leave it.
#[test]
fn tab_stays_inside_the_text_window() {
    for flow in [Flow::Straight, Flow::Shape] {
        let mut a = oval_app();
        a.tools.text.flow = flow;
        a.canvas.mode = Mode::Text;
        a.tools.text.open = true;
        a.tools.text.focus = true;
        let ctx = egui::Context::default();
        let mut t = 0.0;
        let mut run = |a: &mut App, shift: bool, tab: bool| {
            t += 0.1;
            let mods = if shift {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            let events = if tab {
                vec![egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                }]
            } else {
                vec![]
            };
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 900.0),
                )),
                time: Some(t),
                events: std::iter::once(egui::Event::ModifiersChanged(mods))
                    .chain(events)
                    .collect(),
                ..Default::default()
            };
            crate::csd::tab_hook(&ctx, &mut input);
            let _ = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
        };
        for _ in 0..3 {
            run(&mut a, false, false);
        }
        // a click on the drawing leaves nothing focused: Tab must then go into the window, not to the panels behind it
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        run(&mut a, false, false);
        assert!(ctx.memory(|m| m.focused()).is_none());
        let layer = |ctx: &egui::Context| {
            ctx.memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .map(|r| r.layer_id)
        };
        let text_layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("Text"));
        for shift in [false, true] {
            for n in 0..80 {
                run(&mut a, shift, true);
                run(&mut a, shift, false);
                if let Some(l) = layer(&ctx) {
                    assert_eq!(
                        l.order, text_layer.order,
                        "{flow:?} shift={shift} step {n}: focus left the window for {l:?}"
                    );
                }
            }
        }
    }
}

/// Tab in the main window: enter through Job setup, then stay in the side panels
/// (never the menu, the toolbars, the status bar or the drawing).
#[test]
fn tab_in_the_main_window_stays_in_the_side_panels() {
    let mut a = App::new(None);
    a.ui.disp_in = false;
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let mut run = |a: &mut App, tab: bool, shift: bool, extra: Vec<egui::Event>| {
        t += 0.1;
        let mods = if shift {
            egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::NONE
        };
        let mut events = extra;
        if tab {
            events.push(egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            });
        }
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 900.0),
            )),
            time: Some(t),
            events: std::iter::once(egui::Event::ModifiersChanged(mods))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        crate::csd::tab_hook(&ctx, &mut input);
        crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)).shapes
    };
    for _ in 0..4 {
        run(&mut a, false, false, vec![]);
    }
    assert_eq!(ctx.memory(|m| m.focused()), None);
    run(&mut a, true, false, vec![]);
    let shapes = run(&mut a, false, false, vec![]);
    let job = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
        .expect("Tab enters the navigator");
    assert!(job.interact_rect.center().x < crate::LEFT_W);
    assert!(shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text().starts_with("Job setup") && job.interact_rect.contains(t.pos))));
    // Start in the Stock width field, then check every Tab stop is in a side panel.
    let at = run(&mut a, false, false, vec![])
        .iter()
        .find_map(|clipped| {
            let egui::Shape::Text(text) = &clipped.shape else {
                return None;
            };
            (text.pos.x > 1500.0 - crate::RIGHT_W && text.galley.text() == "200")
                .then(|| text.pos + text.galley.size() / 2.0)
        })
        .expect("the stock width field is visible");
    let click = |down: bool| {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    for down in [true, false] {
        run(&mut a, false, false, click(down));
    }
    run(&mut a, false, false, vec![]);
    let start = ctx.memory(|m| m.focused());
    assert!(
        start.is_some(),
        "the click should have put focus in the stock width field"
    );
    let mut seen = std::collections::HashSet::new();
    for shift in [false, true] {
        for n in 0..60 {
            run(&mut a, true, shift, vec![]);
            // a skip over a stop the keys may not visit takes a frame each: go on until the focus has stayed put for a few frames
            let (mut last, mut still) = (None, 0);
            for _ in 0..200 {
                run(&mut a, false, false, vec![]);
                let now = ctx.memory(|m| m.focused());
                if now == last {
                    still += 1;
                    if still >= 4 {
                        break;
                    }
                } else {
                    still = 0;
                    last = now;
                }
            }
            if let Some(r) = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
            {
                let x = r.interact_rect.center().x;
                assert!(!(crate::LEFT_W + 4.0..=1500.0 - crate::RIGHT_W - 4.0).contains(&x), "shift={shift} step {n}: Tab reached something outside the side panels at {:?} {:?}", r.interact_rect, r.layer_id);
                seen.insert(r.id);
            }
        }
    }
    assert!(
        seen.len() > 10,
        "Tab should visit the fields of the panels: {}",
        seen.len()
    );
}

/// Writes the V-carve flat floor sample project (run it by hand: `cargo test --release make_vcarve_flat_sample -- --ignored`).
#[test]
fn a_line_of_text_is_one_thing_in_the_counts_not_one_per_outline() {
    use patiocnc_core::model::ProjectData;
    let mut a = App::new(None);
    a.tools.text.content = "WOOD".into();
    a.tools.text.flow = Flow::Straight;
    a.tools.text.pos = Some([18.0, 22.0]);
    place(&mut a);
    let outlines = a.doc.data().loops.len();
    assert!(outlines >= 7, "W, two O and a D make {outlines} outlines");
    let lay = a.doc.data().layer_of(&a.doc.data().loops[0]);
    assert_eq!(
        crate::layers::count(a.doc.data(), lay),
        1,
        "the layer holds one line of text"
    );
    assert_eq!(ProjectData::object_count(&a.doc.data().loops), 1);
    // a plain shape next to it counts as one more, and so does a group the person makes
    let mut r = patiocnc_core::shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
    r.lay = None;
    a.edit(None, |d| {
        d.loops.push(r);
    });
    assert_eq!(ProjectData::object_count(&a.doc.data().loops), 2);
    let sel: std::collections::BTreeSet<usize> = (0..outlines).collect();
    assert_eq!(
        ProjectData::object_count(sel.iter().filter_map(|&i| a.doc.data().loops.get(i))),
        1,
        "selecting the text is one thing selected"
    );
}

#[test]
#[ignore]
fn make_vcarve_flat_sample() {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.stock.w = 200.0;
    });
    a.edit(None, |d| {
        d.stock.h = 90.0;
    });
    a.edit(None, |d| {
        d.stock.t = 18.0;
    });
    a.tools.text.sel = a
        .tools
        .text
        .fonts
        .iter()
        .position(|f| f.label == "Hack")
        .unwrap();
    a.tools.text.content = "WOOD".into();
    a.tools.text.size = 45.0;
    a.tools.text.flow = Flow::Straight;
    a.tools.text.pos = Some([18.0, 22.0]);
    a.tools.text.refresh();
    place(&mut a);
    let d = a.edit(None, |d| {
        let v = d
            .tools
            .iter()
            .find(|t| t.shape == "vbit" && t.angle == 90.0)
            .unwrap()
            .id
            .clone();
        let flat = d
            .tools
            .iter()
            .find(|t| t.shape == "flat" && (t.dia - 1.0).abs() < 0.01)
            .unwrap()
            .id
            .clone();
        let mut p = patiocnc_core::shapes::default_op_params(&v);
        p.kind = patiocnc_core::opkind::OpKind::VCarve;
        p.depth = 3.0;
        p.flat = Some(1.0);
        p.tool2 = Some(flat);
        d.ops.clear();
        d.ops.push(patiocnc_core::model::Operation {
            name: String::new(),
            id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        d.oid = 2;
        d.act = patiocnc_core::ids::OperationId::from_wire(1);
        for l in d.loops.iter_mut() {
            l.set_operation(patiocnc_core::ids::OperationId::from_wire(1));
        }
        d.clone()
    });
    let f = patiocnc_core::ProjectFile {
        app: "patio-cnc".into(),
        v: 2,
        name: "V-carve flat floor".into(),
        data: d,
    };
    std::fs::write(
        "/mnt/user-data/outputs/vcarve-flat-floor.project.json",
        serde_json::to_string(&f).unwrap(),
    )
    .unwrap();
}

#[test]
fn text_set_along_a_picked_shape_follows_it_when_it_moves() {
    let mut a = oval_app();
    let oval = a.doc.data().loops[0].id;
    a.tools.text.path_src = Some(oval);
    place(&mut a);
    let gid = a.doc.data().groups[0].id;
    let spec = a.doc.data().groups[0].text.clone().unwrap();
    assert_eq!(spec.path_src, Some(oval), "the text remembers its shape");
    let before = bbox(&a, gid);
    let sel = [oval].into_iter().collect();
    let r = patiocnc_core::commands::translate_selection(&mut a.doc, &sel, 20.0, -5.0);
    a.command(r);
    let after = bbox(&a, gid);
    for (k, d) in [(0, 20.0), (1, -5.0), (2, 20.0), (3, -5.0)] {
        assert!(
            (after[k] - before[k] - d).abs() < 0.01,
            "{before:?} {after:?}"
        );
    }
    // editing it keeps the link
    a.edit_text(gid);
    assert!(begin_edit(&mut a, gid));
    assert_eq!(a.tools.text.path_src, Some(oval));
}

#[test]
fn a_text_placed_after_its_picked_shape_moved_is_set_along_the_shape_as_it_is_now() {
    // the shape is picked (the tool remembers its outline), then moved before the text is placed
    let mut a = oval_app();
    let oval = a.doc.data().loops[0].id;
    a.tools.text.path_src = Some(oval);
    let picked = a.tools.text.path.clone();
    let sel = [oval].into_iter().collect();
    let r = patiocnc_core::commands::translate_selection(&mut a.doc, &sel, 30.0, 0.0);
    a.command(r);
    place(&mut a);
    let gid = a.doc.data().groups[0].id;
    let spec = a.doc.data().groups[0].text.clone().unwrap();
    assert_eq!(spec.path_src, Some(oval));
    assert_eq!(
        Some(&spec.path),
        shape_path(&a, oval).as_ref(),
        "the outline it follows is the shape's now"
    );
    assert_ne!(spec.path, picked);
    let at_place = bbox(&a, gid);
    // the same text placed along the shape where it stands
    let mut b = oval_app();
    b.tools.text.path_src = Some(b.doc.data().loops[0].id);
    place(&mut b);
    let there = bbox(&b, b.doc.data().groups[0].id);
    for k in 0..4 {
        let d = if k % 2 == 0 { 30.0 } else { 0.0 };
        assert!(
            (at_place[k] - there[k] - d).abs() < 0.01,
            "{at_place:?} {there:?}"
        );
    }
    // and it goes on following: the next move takes the letters along, with nothing to say
    let r = patiocnc_core::commands::translate_selection(&mut a.doc, &sel, 0.0, 4.0);
    a.command(r);
    assert_eq!(a.doc.take_follow_note(), None);
    let after = bbox(&a, gid);
    assert!((after[1] - at_place[1] - 4.0).abs() < 0.01, "{after:?}");

    // a shape that is gone: the text keeps the outline it was picked with, on its own
    let mut a = oval_app();
    let oval = a.doc.data().loops[0].id;
    a.tools.text.path_src = Some(oval);
    let sel = [oval].into_iter().collect();
    let r = patiocnc_core::commands::delete_selection(&mut a.doc, &sel);
    a.command(r);
    place(&mut a);
    let spec = a.doc.data().groups[0].text.clone().unwrap();
    assert_eq!((spec.path_src, spec.path.len()), (None, picked.len()));
}

/// The next text starts where the last one was placed, but not on another sheet: there it starts at that sheet's zero.
#[test]
fn the_place_of_a_text_is_not_kept_for_another_sheet() {
    let mut a = placed("Hi");
    let id = patiocnc_core::ids::ObjectId::NONE;
    let on = patiocnc_core::commands::sheets::add(&mut a.doc, id).unwrap();
    let on = on.value.id;
    let ctx = egui::Context::default();
    let opened = |a: &mut App| {
        a.canvas.mode = Mode::Text;
        a.tools.text.open = true;
        let _ = crate::headless::run_ui(&ctx, Default::default(), |ui| dialog(ui.ctx(), a));
        a.tools.text.pos
    };
    assert_eq!(opened(&mut a), Some([10.0, 20.0]));
    a.tools.text.content = "Ho".into();
    place(&mut a);
    a.set_active_sheet(on);
    let zero = a.sheet().work_zero();
    assert!(zero.0 > 10.0);
    assert_eq!(opened(&mut a), Some([zero.0, zero.1]));
}
