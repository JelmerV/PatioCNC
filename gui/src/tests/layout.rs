//! The side panels keep their width whatever the language, the units, the project and the operation being edited: a card that is too
//! wide for its panel would push the panel wider. The check runs the real panels without a window, once per language in a process of
//! its own (the language is a global setting).

use crate::*;
use patiocnc_core::backdrop::Backdrop;
use patiocnc_core::model::{Clamp, Operation};

/// Every kind of operation, the Inlay plug included.
const KINDS: [patiocnc_core::opkind::OpKind; 14] = patiocnc_core::opkind::OpKind::ALL;

/// Runs a few frames (layouts settle over two) and returns the panel and content widths of the last one.
fn widths(ctx: &egui::Context, app: &mut App) -> [f32; 4] {
    let mut out = [0.0; 4];
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1876.0, 1500.0),
            )),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(ctx, input, |ui| {
            widgets::set_inches(ui.ctx(), app.ui.disp_in);
            let l = app.show_left(ui);
            let r = app.show_right(ui);
            out = [
                l.response.rect.width(),
                l.inner.width(),
                r.response.rect.width(),
                r.inner.width(),
            ];
        });
    }
    out
}

fn check(ctx: &egui::Context, app: &mut App, what: &str) {
    let w = widths(ctx, app);
    let lang = patiocnc_core::i18n::language();
    let lw = app.ui.left_width;
    let rw = app.ui.right_width;
    assert!(
        (w[0] - lw).abs() < 0.5 && w[1] <= lw + 0.5,
        "left panel is {:.1} wide with content {:.1} (should be {lw}): {what} [{lang}, inches {}]",
        w[0],
        w[1],
        app.ui.disp_in
    );
    assert!(
        (w[2] - rw).abs() < 0.5 && w[3] <= rw + 0.5,
        "right panel is {:.1} wide with content {:.1} (should be {rw}): {what} [{lang}, inches {}]",
        w[2],
        w[3],
        app.ui.disp_in
    );
}

/// A busy project: clamps, a backdrop, and every kind of operation.
fn busy(app: &mut App) {
    app.edit(None, |d| {
        for i in 0..3 {
            d.clamps.push(Clamp {
                x: -30.0 - i as f64,
                y: 60.0,
                w: 30.0,
                h: 30.0,
                height: 20.0,
            });
        }
        d.backdrop = Some(Backdrop {
            name: "a long picture name for a backdrop.jpg".into(),
            x: 0.0,
            y: 0.0,
            w: 150.0,
            aspect: 0.7,
            opacity: 0.4,
            visible: true,
            locked: false,
            img: "".into(),
        });
        let tool = d.tools[0].id.clone();
        for k in KINDS {
            let mut p = patiocnc_core::shapes::default_op_params(&tool);
            p.kind = k;
            let id = d.new_operation_id();
            d.ops.push(Operation {
                name: String::new(),
                id,
                p,
            });
        }
    });
}

fn run_language(code: &str) {
    patiocnc_core::i18n::set_language(code);
    let ctx = egui::Context::default();
    theme::apply_style(
        &ctx,
        &theme::Theme {
            dark: true,
            desktop_accent: egui::Color32::from_rgb(0x35, 0x84, 0xe4),
            size: 14.0,
            colours: theme::Colours::Brand,
        },
    );
    for inches in [false, true] {
        use patiocnc_core::sample::Kind;
        for kind in [
            None,
            Some(Kind::NamePlate),
            Some(Kind::Box),
            Some(Kind::TwoSheets),
            Some(Kind::Relief),
            Some(Kind::ShapedRelief),
            Some(Kind::Oval),
            Some(Kind::FlutedColumn),
        ] {
            let mut app = App::new(None);
            app.ui.disp_in = inches;
            if let Some(k) = kind {
                app.load_sample(k);
            }
            for busy_too in [false, true] {
                if busy_too {
                    busy(&mut app);
                }
                let what = format!("{:?} sample, busy {busy_too}", kind.map(|k| k.title()));
                // Job setup contains the imported placements and clamps. Selecting
                // the drawing below replaces this entire subject.
                app.ui.step = app::Step::Design;
                app.doc.sel_mut().clear();
                check(&ctx, &mut app, &format!("{what}, job setup"));
                // every operation in turn, with all the shapes selected, in each step and on each tab of the Job summary (the
                // panels are drawn in every step here, so each one is measured with every content it can have)
                let ops: Vec<patiocnc_core::ids::OperationId> =
                    app.doc.data().ops.iter().map(|o| o.id).collect();
                app.doc
                    .set_selection(app.doc.data().loops.iter().map(|l| l.id).collect());
                use app::{ExportTab, Step};
                for tab in [
                    (Step::Design, ExportTab::Export),
                    (Step::Operations, ExportTab::Export),
                    (Step::Export, ExportTab::Export),
                    (Step::Export, ExportTab::Gcode),
                    (Step::Export, ExportTab::Notes),
                ] {
                    (app.ui.step, app.ui.export_tab) = tab;
                    check(
                        &ctx,
                        &mut app,
                        &format!("{what}, no operation, tab {tab:?}"),
                    );
                    for id in &ops {
                        app.edit(None, |d| {
                            d.act = Some(*id);
                        });
                        check(
                            &ctx,
                            &mut app,
                            &format!("{what}, operation {id}, tab {tab:?}"),
                        );
                    }
                }
            }
        }
    }
}

/// A Flute with its pattern on and the advanced settings shown: the maintainer's recorded session saw the right panel
/// cut off on its left after ticking *Pattern*, for the rest of the session.
#[test]
fn a_flute_pattern_keeps_the_panel_width() {
    patiocnc_core::i18n::set_language("en");
    let ctx = egui::Context::default();
    theme::apply_style(
        &ctx,
        &theme::Theme {
            dark: true,
            desktop_accent: egui::Color32::from_rgb(0x35, 0x84, 0xe4),
            size: 14.0,
            colours: theme::Colours::Brand,
        },
    );
    for inches in [false, true] {
        let mut app = App::new(None);
        app.ui.disp_in = inches;
        app.ui.show_op_advanced = true;
        app.ui.step = app::Step::Operations;
        app.edit(None, |d| {
            let tool = d.tools[0].id.clone();
            let mut p = patiocnc_core::shapes::default_op_params(&tool);
            p.kind = patiocnc_core::opkind::OpKind::Flute;
            let mut f = patiocnc_core::flute::Flute::default();
            (f.rise, f.side) = patiocnc_core::flute::Pattern::Zigzag.waves(3.0, 1.5);
            p.flute = Some(f);
            let id = d.new_operation_id();
            d.ops.push(Operation {
                name: String::new(),
                id,
                p,
            });
            d.act = Some(id);
        });
        check(&ctx, &mut app, "a flute with a pattern");
    }
}

/// The child process of `panels_keep_their_width`: does nothing unless it is told which language to try.
#[test]
fn panel_width_in_one_language() {
    if let Ok(code) = std::env::var("PATIOCNC_LAYOUT_LANG") {
        run_language(&code);
    }
}

#[test]
fn panels_keep_their_width() {
    let exe = std::env::current_exe().unwrap();
    for code in ["en", "it", "pseudo"] {
        let out = std::process::Command::new(&exe)
            .args([
                "--exact",
                "tests::layout::panel_width_in_one_language",
                "--nocapture",
            ])
            .env("PATIOCNC_LAYOUT_LANG", code)
            .env(
                "PATIOCNC_CONFIG_DIR",
                std::env::temp_dir().join(format!("patio-layout-test-{code}")),
            )
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{code}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn panels_keep_their_width_at_min_and_max_bounds() {
    let exe = std::env::current_exe().unwrap();
    for code in ["en", "it", "pseudo"] {
        let out = std::process::Command::new(&exe)
            .args([
                "--exact",
                "tests::layout::panel_bounds_in_one_language",
                "--nocapture",
            ])
            .env("PATIOCNC_LAYOUT_BOUNDS_LANG", code)
            .env(
                "PATIOCNC_CONFIG_DIR",
                std::env::temp_dir().join(format!("patio-layout-bounds-test-{code}")),
            )
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{code}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn panel_bounds_in_one_language() {
    let Ok(code) = std::env::var("PATIOCNC_LAYOUT_BOUNDS_LANG") else {
        return;
    };
    patiocnc_core::i18n::set_language(&code);
    let ctx = egui::Context::default();
    theme::apply_style(
        &ctx,
        &theme::Theme {
            dark: true,
            desktop_accent: egui::Color32::from_rgb(0x35, 0x84, 0xe4),
            size: 14.0,
            colours: theme::Colours::Brand,
        },
    );
    for (lw, rw, tag) in [
        (crate::frame::LEFT_MIN_W, crate::frame::RIGHT_MIN_W, "min"),
        (crate::frame::LEFT_MAX_W, crate::frame::RIGHT_MAX_W, "max"),
    ] {
        for inches in [false, true] {
            let mut app = App::new(None);
            app.ui.disp_in = inches;
            app.ui.frac_in = inches;
            app.ui.show_op_advanced = true;
            app.ui.left_width = lw;
            app.ui.right_width = rw;
            app.load_sample(patiocnc_core::sample::Kind::Box);
            busy(&mut app);
            app.ui.step = app::Step::Design;
            app.doc.sel_mut().clear();
            check(&ctx, &mut app, &format!("{tag} job setup"));
            let ops: Vec<patiocnc_core::ids::OperationId> =
                app.doc.data().ops.iter().map(|o| o.id).collect();
            app.doc
                .set_selection(app.doc.data().loops.iter().map(|l| l.id).collect());
            use app::{ExportTab, Step};
            for tab in [
                (Step::Design, ExportTab::Export),
                (Step::Operations, ExportTab::Export),
                (Step::Export, ExportTab::Export),
                (Step::Export, ExportTab::Gcode),
                (Step::Export, ExportTab::Notes),
            ] {
                (app.ui.step, app.ui.export_tab) = tab;
                check(&ctx, &mut app, &format!("{tag}, no op, {tab:?}"));
                for id in &ops {
                    app.edit(None, |d| {
                        d.act = Some(*id);
                    });
                    check(&ctx, &mut app, &format!("{tag}, op {id}, {tab:?}"));
                }
            }
        }
    }
}
