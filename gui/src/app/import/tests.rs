use super::*;
use eframe::egui;
use patiocnc_core::history::Scope;
mod groups;
fn temp_file(name: &str, bytes: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("patio-gui-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p.display().to_string()
}
const SVG: &[u8] = include_bytes!("../../../../tests/fixtures/fit_joints/box-3mm.svg");
const STL: &[u8] = b"solid x\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 1\nendsolid";
/// A 2 × 3 black RGB PNG.
fn png() -> Vec<u8> {
    vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 2,
        0, 0, 0, 54, 136, 73, 214, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 192, 2, 0, 0, 21,
        0, 1, 170, 101, 151, 196, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
}

/// Every shape, loose or in a group.
fn shapes_in(a: &App) -> Vec<patiocnc_core::model::LoopData> {
    let d = a.doc.data();
    let held = d.parts.iter().flat_map(|p| &p.loops);
    d.loops.iter().chain(held).cloned().collect()
}

/// The startup argument goes through the catalogue: a picture opens the picture chooser, a model the 3D import window,
/// a drawing is placed, and anything else is opened as a project.
#[test]
fn startup_argument_dispatches_by_kind() {
    let a = App::new(Some(temp_file("start.PNG", &png())));
    assert!(a.tools.pic.is_open() && a.ui.error.is_none());
    let a = App::new(Some(temp_file("start.stl", STL)));
    assert!(a.tools.model3d.open && a.tools.model3d.error.is_none());
    let before = shapes_in(&App::new(None)).len();
    let a = App::new(Some(temp_file("start.svg", SVG)));
    assert!(shapes_in(&a).len() > before);
    let a = App::new(Some(temp_file("start.unknown", b"not a project")));
    assert!(a.ui.error.is_some());
    assert_eq!(shapes_in(&a).len(), before);
}

/// "All files" in the dialogs: a file whose suffix no importer claims still imports as the kind the dialog was for.
#[test]
fn files_without_a_known_suffix_import_as_the_dialogs_kind() {
    let mut a = App::new(None);
    let before = shapes_in(&a).len();
    a.import_file(&temp_file("drawing-no-suffix", SVG));
    assert!(shapes_in(&a).len() > before, "{:?}", a.ui.error);
    a.import_model(&temp_file("model-no-suffix", STL));
    assert!(a.tools.model3d.open, "{:?}", a.tools.model3d.error);
    a.import_bitmap(&temp_file("picture.jfif", &png()));
    assert!(a.tools.pic.is_open(), "{:?}", a.ui.error);
    let mut a = App::new(None);
    a.import_model(&temp_file("picture-as-model.png", &png()));
    assert!(!a.tools.model3d.open && a.tools.model3d.error.is_some());
}

#[test]
fn import_open_path_is_one_reversible_group() {
    let mut a = App::new(None);
    let before = shapes_in(&a).len();
    let drawing=patiocnc_core::svg::import(br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path stroke="black" d="M0 0 L50 50"/></svg>"#).unwrap();
    a.place_import(drawing, "line".into());
    let d = a.doc.data();
    assert_eq!(d.loops.len(), before + 1);
    let b = shapes::bbox_many(d.loops[before..].iter()).unwrap();
    assert!((b[0] + b[2] - d.stock.w).abs() < 0.01);
    // a drawing of one shape stays that shape, with the name
    assert_eq!(d.loops[before].name, "line");
    assert!(a.canvas.overlays.open_ends && a.ui.error.is_some());
    let before_preview = a.doc.edit_ver();
    click_offer(&mut a);
    assert!(a.tools.host.is_open(patiocnc_core::tools::clean::ID));
    assert_eq!(a.doc.edit_ver(), before_preview);
    a.tools.host.close();
    assert!(a.doc.undo(Scope::All).is_some());
    assert_eq!(shapes_in(&a).len(), before);
    assert!(a.doc.redo(Scope::All).is_some());
    assert_eq!(shapes_in(&a).len(), before + 1);
}
/// Presses the button *Clean up drawing* (or *Fit joints to the stock*) under the message, when it is there.
fn click_offer(a: &mut App) {
    let clean = tr(patiocnc_core::tools::clean::DESCRIPTOR.name);
    for label in [clean, tr("Fit joints to the stock")] {
        press(a, label);
    }
}

/// The buttons under the message, as they are drawn, and a click on `label` if there is such a button.
fn press(a: &mut App, label: &str) -> Vec<String> {
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    let mut texts = Vec::new();
    for pressed in [None, None, Some(true), Some(false)] {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 400.0),
            )),
            ..Default::default()
        };
        let at = (texts.iter()).find(|(t, _): &&(String, egui::Pos2)| t == label);
        if let (Some(pressed), Some((_, pos))) = (pressed, at) {
            input.events.push(egui::Event::PointerMoved(*pos));
            input.events.push(egui::Event::PointerButton {
                pos: *pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let out = crate::headless::run_ui(&ctx, input, |ui| a.import_buttons(ui));
        if pressed.is_none() {
            texts = (crate::audit::texts(&out.shapes).iter())
                .map(|t| (t.text.clone(), t.rect.center()))
                .collect();
        }
    }
    texts.into_iter().map(|(t, _)| t).collect()
}

/// A clean drawing that fits the stock: the summary is news, with the next steps under it.
fn clean_drawing() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| (d.stock.w, d.stock.h) = (300.0, 200.0));
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="40mm" viewBox="0 0 80 40"><rect x="0" y="0" width="80" height="40"/><circle cx="40" cy="20" r="5"/></svg>"#;
    a.place_import(
        patiocnc_core::svg::import(svg).unwrap(),
        "bracket".to_string(),
    );
    a
}

#[test]
fn an_import_ends_with_a_summary_and_the_next_steps() {
    let mut a = clean_drawing();
    assert_eq!(
        a.ui.error.as_deref(),
        Some("Imported bracket: 2 shapes, 80.0 × 40.0 mm.")
    );
    assert_eq!(a.banner_level_now(), crate::app::Level::Info);
    let buttons = press(&mut a, "");
    let found = |t: &str| buttons.iter().any(|b| b.starts_with(t));
    for step in ["Check the size", "Align", "Cut whole layers"] {
        assert!(found(step), "{step}: {buttons:?}");
    }
    assert!(!found("Clean"), "there is nothing to clean up: {buttons:?}");
    // an edit keeps the steps, another selection ends them and the summary
    a.edit(None, |d| d.stock.t += 1.0);
    assert!(!press(&mut a, "").is_empty());
    a.doc.set_selection(Default::default());
    assert!(press(&mut a, "").is_empty());
    assert_eq!(a.ui.error, None);
}

/// The name of a drawing with a size in it is a name: only the lengths of the message are said in inches.
#[test]
fn the_summary_keeps_the_name_of_the_drawing_in_inches() {
    let mut a = clean_drawing();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="254mm" height="127mm" viewBox="0 0 254 127"><rect x="0" y="0" width="254" height="127"/></svg>"#;
    a.edit(None, |d| (d.stock.w, d.stock.h) = (400.0, 300.0));
    a.place_import(
        patiocnc_core::svg::import(svg).unwrap(),
        "bracket 6 mm".to_string(),
    );
    let text = a.ui.error.clone().unwrap();
    let ctx = egui::Context::default();
    crate::widgets::set_inches(&ctx, true);
    let mut said = String::new();
    let _ = crate::headless::run_ui(&ctx, Default::default(), |ui| {
        let imported = a.ui.import_offers.as_ref().map(|i| &i.name);
        crate::widgets::set_names(ui.ctx(), a.doc.data(), None, imported);
        said = crate::widgets::localize(ui, &text);
    });
    assert_eq!(said, "Imported bracket 6 mm: 1 shape, 10 × 5 in.");
}

#[test]
fn what_is_wrong_with_an_import_stays_when_the_summary_goes() {
    let mut a = App::new(None);
    assert!(a.dispatch_import(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    )));
    assert_eq!(a.banner_level_now(), crate::app::Level::Warning);
    a.doc.set_selection(Default::default());
    press(&mut a, "");
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(!said.contains("Imported"), "{said}");
    assert!(said.contains("open outline"), "{said}");
}

#[test]
fn check_the_size_takes_the_keyboard_to_the_width() {
    let mut a = clean_drawing();
    a.ui.step = crate::app::Step::Operations;
    press(&mut a, "Check the size");
    assert_eq!(a.ui.step, crate::app::Step::Design);
    assert!(a.ui.panel_visible(crate::frame::Side::Right));
    assert!(
        a.canvas.selection_aspect_lock,
        "another width makes the drawing larger or smaller, it does not stretch it"
    );
    // and the inspector gives the width the focus
    let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
    a.check_size(&ctx);
    for i in 0..8 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1354.0, 640.0),
            )),
            time: Some(f64::from(i) * 0.1),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
    }
    let width = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("shape_w").with("focus")));
    let focus = (ctx.memory(|m| m.focused())).and_then(|id| ctx.read_response(id));
    let focus = focus.expect("a field has the keyboard").rect;
    assert!(
        width.is_some_and(|w| w.intersects(focus)),
        "{width:?} {focus:?}"
    );
}

#[test]
fn fitting_an_import_requires_separate_confirmation() {
    use patiocnc_core::settings::{FieldContext, FieldValue};
    use patiocnc_core::tools::fit_joints as fj;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    );
    let a = App::new(Some(path.into()));
    assert_eq!(
        a.ui.import_offers.as_ref().unwrap().offers,
        [Preview::Clean]
    );
    // open contours to join: still a warning
    assert_eq!(
        a.ui.banner_level.as_ref().map(|(l, _)| *l),
        Some(crate::app::Level::Warning)
    );
    // Simulate importing a design exported with closed outlines.
    let mut drawing = imports::drawing(imports::load(path, Kind::Drawing).unwrap()).unwrap();
    let options = patiocnc_core::cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    drawing.loops = patiocnc_core::cleanup::clean(&drawing.loops, None, options).0;
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.stock.t = 4.;
        // room for the whole drawing (905 × 120 mm): nothing else to say than the joints
        d.stock.w = 1000.;
        d.stock.h = 200.;
    });
    a.place_import(drawing, "box".into());
    assert_eq!(
        a.ui.import_offers.as_ref().unwrap().offers,
        [Preview::FitJoints]
    );
    assert!(a.ui.error.as_ref().unwrap().contains("3.00"));
    // clean joinery that fits the stock is information, not a warning
    assert_eq!(
        a.ui.banner_level.as_ref().map(|(l, _)| *l),
        Some(crate::app::Level::Info)
    );
    let before = a.doc.data().clone();
    let steps = a.doc.history().undo_len();
    click_offer(&mut a);
    assert!(a.tools.host.is_open(fj::ID));
    let ctx = FieldContext::default();
    let tool = patiocnc_core::tools::find(fj::ID).unwrap();
    a.tools.host.values(tool);
    assert!(a
        .tools
        .host
        .set(fj::ID, fj::DESIGN, FieldValue::Choice(fj::TYPED), &ctx));
    assert!(a
        .tools
        .host
        .set(fj::ID, fj::DESIGN_MM, FieldValue::Length(3.05), &ctx));
    a.shape_tool_preview(tool);
    a.tools.host.close();
    assert_eq!(a.doc.data(), &before);
    assert_eq!(a.doc.history().undo_len(), steps);
    a.run_action(&eframe::egui::Context::default(), ActionId::FitJoints);
    // the typed design thickness is still the tool's value when it opens again
    let values = a.tools.host.values_of(fj::ID).unwrap();
    assert_eq!(values.get(fj::DESIGN_MM), Some(&FieldValue::Length(3.05)));
    assert_eq!(values.get(fj::DESIGN), Some(&FieldValue::Choice(fj::TYPED)));
    assert!(a.apply_shape_tool(fj::ID));
    assert_ne!(a.doc.data(), &before);
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    assert!(a.doc.undo(Scope::All).is_some());
    assert_eq!(a.doc.data(), &before);
    assert!(a.doc.redo(Scope::All).is_some());
}

#[test]
fn cancelled_pickers_and_pending_pictures_are_read_only() {
    let mut a = App::new(Some(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../assets/icons/patiocnc-16.png"
        )
        .into(),
    ));
    assert!(a.tools.pic.is_open());
    let before = a.doc.edit_ver();
    for kind in [DlgKind::Import, DlgKind::Model, DlgKind::Bitmap] {
        a.spawn_dialog(kind, || None);
        let d = a.ui.dlg.take().unwrap();
        a.ui.dlg = Some(Dlg {
            project: 0,
            kind,
            job: d.job.finished(),
            spare: false,
        });
        a.poll_dialog();
        assert!(a.ui.dlg.is_none());
        assert_eq!(a.doc.edit_ver(), before);
    }
}

#[test]
fn stale_offers_expire_and_oversize_placement_honours_explicit_origin() {
    let mut a = App::new(None);
    for origin in [None, Some([12., 15.])] {
        let width = a.doc.data().stock.w + 100.;
        let imp = patiocnc_core::svg::Imported {
            loops: vec![shapes::new_rect([0., 0.], [width, 10.], 0., None)],
            width_mm: width,
            height_mm: 10.,
            layers: vec![],
            warnings: vec![],
        };
        a.tools.place_origin = origin;
        a.place_import(imp, "wide".into());
        let b = shapes::bbox_many(a.doc.data().loops.last()).unwrap();
        assert_eq!([b[0], b[1]], origin.unwrap_or_default());
        assert!(a.ui.import_offers.as_ref().unwrap().offers.is_empty());
        assert!(a.ui.error.is_some());
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    );
    assert!(a.dispatch_import(path));
    assert!(a.ui.import_offers.is_some());
    a.doc.set_selection(Default::default());
    click_offer(&mut a);
    assert!(a.ui.import_offers.is_none());
    assert!(a.tools.host.open.is_none());
}

#[test]
fn model_picker_waits_for_placement_and_remembers_orientation() {
    use patiocnc_core::relief::{Orient, Up};
    let mut a = App::new(None);
    let path = std::env::temp_dir().join(format!("patio-model-{}.OBJ", std::process::id()));
    let data = b"v 0 0 0\nv 10000 0 0\nv 0 10000 1\nf 1 2 3\n";
    std::fs::write(&path, data).unwrap();
    let orientation = Orient {
        up: Up::Z,
        flip: false,
    };
    a.ui.prefs.model_orient_obj = Some(orientation);
    let before = a.doc.data().clone();
    a.finish_dialog(DlgKind::Model, path.clone());
    std::fs::remove_file(path).unwrap();
    assert!(a.tools.model3d.open);
    assert_eq!(a.tools.model3d.orient, orientation);
    assert_eq!(a.doc.data(), &before);
    let mesh = patiocnc_core::relief::Mesh::parse(data).unwrap();
    a.place_relief(mesh.relief("sample", 10000, orientation).unwrap());
    let d = a.doc.data();
    let r = d.relief.as_ref().unwrap();
    assert!(r.scale < 1.);
    assert_eq!(r.x, (d.stock.w - r.size().0) / 2.);
    assert_eq!(r.y, (d.stock.h - r.size().1) / 2.);
    assert!(a.doc.undo(Scope::All).is_some());
    assert_eq!(a.doc.data(), &before);
    assert!(a.doc.redo(Scope::All).is_some());
}

#[test]
fn dialog_rejects_unsupported_inputs_without_placing_an_object() {
    let mut a = App::new(None);
    let before = a.doc.edit_ver();
    // a picture's suffix in the drawing picker is refused before reading; an unknown suffix would be read as SVG
    a.finish_dialog(DlgKind::Import, "unsupported.png".into());
    assert!(a
        .ui
        .error
        .as_ref()
        .unwrap()
        .contains(tr("Unsupported file format.")));
    assert_eq!(a.doc.edit_ver(), before);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/egg-crate-3mm.dxf"
    );
    a.finish_dialog(DlgKind::Import, path.into());
    assert!(!a.doc.selection().is_empty());
}

#[test]
fn picker_filters_name_the_kind_and_list_the_catalogues_extensions() {
    assert_eq!(
        filter_label(Kind::Drawing),
        "Drawings (SVG, SVGZ, DXF, PDF)"
    );
    assert_eq!(filter_label(Kind::Bitmap), "Pictures (PNG, JPG, JPEG, BMP)");
    assert_eq!(filter_label(Kind::Model), "3D models (STL, OBJ)");
}

/// Offers last through whole frames of the window: nothing the frame does on its own (memos, deferred syncs, checks)
/// may count as an edit that expires them.
#[test]
fn offers_survive_full_frames_after_an_import() {
    let mut a = App::new(None);
    assert!(a.dispatch_import(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    )));
    let ctx = egui::Context::default();
    for i in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 900.0),
            )),
            time: Some(f64::from(i) / 60.0),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
    }
    assert_eq!(
        a.ui.import_offers.as_ref().map(|o| o.offers.clone()),
        Some(vec![Preview::Clean])
    );
}

/// An edit that leaves the selection as it was still expires the offers: they are bound to the document's version.
#[test]
fn offers_expire_after_an_edit_that_keeps_the_selection() {
    let mut a = App::new(None);
    assert!(a.dispatch_import(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    )));
    let selection = a.doc.selection().clone();
    a.edit(None, |d| d.stock.t += 1.0);
    assert_eq!(a.doc.selection(), &selection);
    click_offer(&mut a);
    let next = a.ui.import_offers.as_ref().expect("the other steps stay");
    assert!(next.offers.is_empty());
    assert!(a.tools.host.open.is_none());
}

/// A drawing with more closed shapes than joints are looked for in on import says so, as information, and offers nothing.
#[test]
fn a_large_drawing_says_joints_were_not_looked_for() {
    let n = patiocnc_core::imports::passes::MAX_JOINT_SHAPES + 1;
    let drawing = patiocnc_core::svg::Imported {
        loops: (0..n)
            .map(|i| {
                patiocnc_core::shapes::new_circle(
                    [(i % 40) as f64 * 20.0 + 10.0, (i / 40) as f64 * 20.0 + 10.0],
                    8.0,
                    None,
                )
            })
            .collect(),
        layers: vec![],
        width_mm: 800.0,
        height_mm: 520.0,
        warnings: vec![],
    };
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.stock.w = 1000.;
        d.stock.h = 1000.;
    });
    a.place_import(drawing, "circles".into());
    let (level, msg) = a.ui.banner_level.clone().expect("a message");
    assert!(msg.contains("too many to look for joints"), "{msg}");
    assert_eq!(level, crate::app::Level::Info);
    assert!(a.ui.import_offers.as_ref().unwrap().offers.is_empty());
}

/// An SVG or DXF drawing keeps its curves unless Preferences turned that off (the default switched in CV4b); the
/// clipboard's SVG follows the same setting.
#[test]
fn drawings_keep_their_curves_unless_the_setting_is_off() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><path d="M 10 60 C 40 0 60 120 90 60 L 90 20 L 10 20 Z"/></svg>"#;
    // a slot of two lines and two arcs
    let dxf = [
        "0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n8\n0\n10\n30\n20\n35\n11\n70\n21\n35\n",
        "0\nARC\n8\n0\n10\n70\n20\n50\n40\n15\n50\n-90\n51\n90\n",
        "0\nLINE\n8\n0\n10\n70\n20\n65\n11\n30\n21\n65\n",
        "0\nARC\n8\n0\n10\n30\n20\n50\n40\n15\n50\n90\n51\n270\n",
        "0\nENDSEC\n0\nEOF\n",
    ]
    .concat();
    let dxf = dxf.as_bytes();
    for (name, bytes) in [("curves.svg", &svg[..]), ("curves.dxf", dxf)] {
        let path = temp_file(name, bytes);
        for setting in [None, Some(true), Some(false)] {
            let mut a = App::new(None);
            a.ui.prefs.import_curves = setting;
            let before = shapes_in(&a).len();
            a.import_file(&path);
            let new = &shapes_in(&a)[before..];
            assert!(!new.is_empty(), "{name}: {:?}", a.ui.error);
            let kept = setting != Some(false);
            assert!(
                new.iter().all(|l| l.is_native() == kept),
                "{name} {setting:?}: {:?}",
                new.iter().map(|l| l.is_native()).collect::<Vec<_>>()
            );
        }
    }
}

/// A drawing from a file lands as one group, selected, in one step: its offers and the tools of the Modify menu work on it at once.
#[test]
fn an_import_lands_as_one_selected_group_with_its_offers_and_tools() {
    use crate::app::actions::{action, ActionId};
    let mut a = App::new(None);
    let before = a.doc.data().clone();
    let steps = a.doc.history().undo_len();
    assert!(a.dispatch_import(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/fit_joints/box-3mm.svg"
    )));
    let d = a.doc.data();
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    assert_eq!(d.loops, before.loops, "nothing loose came with it");
    assert_eq!(d.instances.len(), before.instances.len() + 1);
    let g = a.selected_instance().expect("the group is selected");
    assert_eq!(a.doc.selection().len(), 1);
    let part = patiocnc_core::parts::part_of(d, d.instances.last().unwrap()).unwrap();
    assert!(
        part.loops.len() > 1 && part.children.is_empty(),
        "one group"
    );
    let count = part.loops.len();
    let offers = a.ui.import_offers.as_ref().map(|o| o.offers.clone());
    assert_eq!(offers, Some(vec![Preview::Clean]));
    for id in [ActionId::Clean, ActionId::Offset, ActionId::Ungroup] {
        assert_eq!((action(id).why)(&a), None, "{id:?}");
    }
    click_offer(&mut a);
    assert!(a.tools.host.is_open(patiocnc_core::tools::clean::ID));
    // the offered tool works through the group: what it makes stays there, and the group stays selected
    let loose = |a: &App| a.doc.data().loops.clone();
    assert!(a.apply_shape_tool(patiocnc_core::tools::clean::ID));
    assert_eq!(a.selected_instance(), Some(g));
    let now = a.doc.data().parts.last().unwrap().loops.len();
    assert!(now > 0 && now < count, "{now} of {count}: ends joined");
    assert_eq!(loose(&a), before.loops);
    // its outlines are closed now
    for id in [ActionId::FitJoints, ActionId::Corners] {
        assert_eq!((action(id).why)(&a), None, "{id:?}");
    }
    assert_eq!(a.doc.history().undo_len(), steps + 2);
    a.do_undo();
    a.do_undo();
    assert_eq!(a.doc.data().instances, before.instances);
}
