//! The menu bar. Every row is an action of the action list (`app::actions`), apart from the list of recent projects.
use super::*;
use crate::app::actions::ActionId as A;
use patiocnc_core::i18n::tr;

/// Roomier, rounded menu buttons like a GNOME header bar (`menu::bar` sets tight defaults).
pub fn menu_style(ui: &mut Ui) {
    let st = ui.style_mut();
    st.spacing.button_padding = egui::vec2(12.0, 6.0);
    st.spacing.item_spacing.x = 4.0;
    st.spacing.interact_size.y = 32.0;
    let r = egui::CornerRadius::same(crate::theme::radius::M as u8);
    st.visuals.widgets.hovered.corner_radius = r;
    st.visuals.widgets.active.corner_radius = r;
    st.visuals.widgets.open.corner_radius = r;
    st.visuals.widgets.inactive.corner_radius = r;
}

/// A menu row that opens a submenu, greyed out (with why) when it does not apply. Only the greyed row is wrapped in a ui of its own:
/// egui closes an open submenu when another row of the same menu is hovered, and it cannot see the other rows from inside such a
/// wrapper (the submenu then stayed open).
fn sub(ui: &mut Ui, why: Option<String>, label: &str, add: impl FnOnce(&mut Ui)) {
    match why {
        None => {
            crate::widgets::menu_button(ui, label, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                add(ui);
            });
        }
        Some(why) => {
            let _ = ui
                .add_enabled(false, egui::Button::new(label))
                .on_disabled_hover_text(why);
        }
    }
}

fn open(ui: &mut Ui, w: f32) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    ui.set_min_width(w);
}

/// The seven menus in a row, or folded into one `☰` button on a narrow window. Returns where the last one ends.
pub fn menu_bar(ui: &mut Ui, app: &mut App, folded: bool) -> f32 {
    let menus = |ui: &mut Ui, app: &mut App| -> f32 {
        crate::widgets::menu_button(ui, tr("File"), |ui| {
            open(ui, 200.0);
            app.menu_item(ui, A::New);
            app.menu_item(ui, A::Open);
            let recent =
                app.ui
                    .recent_files
                    .shown(ui.ctx(), &app.ui.prefs.recent, std::path::Path::is_file);
            let none = recent.is_empty().then(|| {
                tr("No project opened yet: the projects you open are listed here").to_string()
            });
            sub(ui, none, tr("Open recent"), |ui| {
                for p in &recent {
                    let path = std::path::Path::new(p);
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.clone());
                    let dir = path
                        .parent()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default();
                    if ui.button(name).on_hover_text(dir).clicked() {
                        app.request(Action::Open(p.clone()));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(tr("Clear list")).clicked() {
                    app.ui.prefs.recent.clear();
                    ui.close();
                }
            });
            ui.separator();
            for id in [A::ImportVectors, A::ImportBitmap, A::ImportModel] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [A::Save, A::SaveAs, A::Compare] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for (label, svg, dxf) in [
                (
                    tr("Export drawing"),
                    A::ExportDrawingSvg,
                    A::ExportDrawingDxf,
                ),
                (
                    tr("Export selection"),
                    A::ExportSelectionSvg,
                    A::ExportSelectionDxf,
                ),
            ] {
                let why = (crate::app::actions::action(svg).why)(app);
                sub(ui, why, label, |ui| {
                    app.menu_item_short(ui, svg);
                    app.menu_item_short(ui, dxf);
                });
            }
            for id in [A::Export, A::SetupSheet] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [
                A::ToolLibrary,
                A::Machines,
                A::Recover,
                A::ImportMachine,
                A::ExportMachine,
                A::Preferences,
            ] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [A::ExportSetup, A::ImportSetup] {
                app.menu_item(ui, id);
            }
            ui.separator();
            app.menu_item(ui, A::Quit);
        });
        crate::widgets::menu_button(ui, tr("Edit"), |ui| {
            open(ui, 200.0);
            for id in [A::Undo, A::Redo, A::History] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [
                A::SelectAll,
                A::Duplicate,
                A::DuplicateLinked,
                A::PasteArtwork,
                A::Delete,
            ] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [A::Group, A::Ungroup, A::Unlink, A::EditGroup, A::SkipCut] {
                app.menu_item(ui, id);
            }
            ui.separator();
            if patiocnc_core::sheets::several(app.doc.data()) {
                sub(ui, None, tr("Sheet"), |ui| {
                    for id in [
                        A::AddSheet,
                        A::DuplicateSheet,
                        A::RenameSheet,
                        A::ZoomToSheet,
                    ] {
                        app.menu_item(ui, id);
                    }
                    ui.separator();
                    move_to_sheet(ui, app);
                    for id in [A::NestSheet, A::LockSheetNesting] {
                        app.menu_item(ui, id);
                    }
                    ui.separator();
                    app.menu_item(ui, A::RemoveSheet);
                });
            } else {
                app.menu_item(ui, A::AddSheet);
            }
        });
        crate::widgets::menu_button(ui, tr("Draw"), |ui| {
            open(ui, 250.0);
            for id in [A::ToolSelect, A::ToolNode] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [
                A::ToolLine,
                A::ToolPath,
                A::ToolRect,
                A::ToolEllipse,
                A::ToolPolygon,
                A::ToolPoint,
                A::ToolText,
            ] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [A::ToolTrim, A::ToolMeasure] {
                app.menu_item(ui, id);
            }
        });
        crate::widgets::menu_button(ui, tr("Modify"), |ui| {
            open(ui, 200.0);
            // move and copy
            let why = (crate::app::actions::action(A::MirrorX).why)(app);
            sub(ui, why.clone(), tr("Mirror"), |ui| {
                for id in [A::MirrorX, A::MirrorY] {
                    app.menu_item_short(ui, id);
                }
                ui.separator();
                for id in [A::MirrorCopyX, A::MirrorCopyY] {
                    app.menu_item_short(ui, id);
                }
            });
            sub(ui, why, tr("Rotate"), |ui| {
                for id in [A::RotateCcw, A::RotateCw, A::RotateAny] {
                    app.menu_item_short(ui, id);
                }
            });
            for id in [A::Align, A::Array, A::Nest, A::TileFill, A::EditFeature] {
                app.menu_item(ui, id);
            }
            ui.separator();
            // reshape
            for id in [
                A::Offset,
                A::LinkedOffset,
                A::Corners,
                A::LinkedFillet,
                A::LinkedInlay,
                A::Combine,
                A::Join,
            ] {
                app.menu_item(ui, id);
            }
            ui.separator();
            // joinery and tidy-up
            for id in [A::Fingers, A::FitJoints, A::Clean] {
                app.menu_item(ui, id);
            }
            ui.separator();
            // native curves: the segments at the selected nodes, and whole curves
            sub(ui, None, tr("Curve"), |ui| {
                for id in [A::CurveLines, A::CurveArcs, A::CurveCubics] {
                    app.menu_item(ui, id);
                }
                ui.separator();
                for id in [A::CurveCorner, A::CurveSmooth, A::CurveSymmetric] {
                    app.menu_item(ui, id);
                }
                ui.separator();
                for id in [A::CurveReverse, A::CurveOpenClose] {
                    app.menu_item(ui, id);
                }
                ui.separator();
                for id in [A::CurveFromPolyline, A::CurveToPath, A::CurveToPolyline] {
                    app.menu_item(ui, id);
                }
            });
        });
        crate::widgets::menu_button(ui, tr("Generate"), |ui| {
            open(ui, 200.0);
            for id in [A::GenBox, A::GenRelief, A::Surface] {
                app.menu_item(ui, id);
            }
            ui.separator();
            crate::widgets::menu_button(ui, tr("Sample projects"), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for id in [
                    A::SampleDiamondSign,
                    A::SampleNamePlate,
                    A::SampleBox,
                    A::SampleRelief,
                    A::SampleShapedRelief,
                    A::SampleOval,
                    A::SampleFlutedColumn,
                    A::SampleTwoSheets,
                ] {
                    app.menu_item(ui, id);
                }
            });
        });
        crate::widgets::menu_button(ui, tr("View"), |ui| {
            // wide enough for the longest checkbox, so the shortcut of the action row sits at the real right edge
            open(ui, 236.0);
            for id in [A::StepDesign, A::StepOperations, A::StepExport] {
                app.menu_item(ui, id);
            }
            ui.separator();
            app.menu_item(ui, A::Fit);
            ui.separator();
            for id in [
                A::ShowToolpaths,
                A::ShowRapids,
                A::ShowBadges,
                A::ShowGuides,
                A::ShowCutCues,
                A::ShowFlutePaths,
            ] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [A::ShowMachineArea, A::ShowClamps] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [
                A::ShowGrid,
                A::ShowRulers,
                A::ShowAxes,
                A::ShowOpenEnds,
                A::ShowJoints,
            ] {
                app.menu_item(ui, id);
            }
            ui.separator();
            for id in [
                A::ShowLeft,
                A::ShowRight,
                A::ResetPanelWidths,
                A::Stock,
                A::Checks,
            ] {
                app.menu_item(ui, id);
            }
        });
        let help = crate::widgets::menu_button(ui, tr("Help"), |ui| {
            open(ui, 200.0);
            app.menu_item(ui, A::Palette);
            for id in [A::Tour, A::SetupAssistant] {
                app.menu_item(ui, id);
            }
            ui.separator();
            app.menu_item(ui, A::Shortcuts);
            ui.separator();
            app.menu_item(ui, A::Updates);
            app.menu_item(ui, A::UsageData);
            ui.separator();
            app.menu_item(ui, A::About);
        });
        // where the last menu ends (the bar itself takes the whole width)
        help.response.rect.right()
    };
    if folded {
        menu_style(ui);
        let r = crate::widgets::menu_button(ui, "☰", |ui| {
            menus(ui, app);
        })
        .response
        .on_hover_text(tr("Menu"));
        return r.rect.right();
    }
    egui::MenuBar::new()
        .config(crate::widgets::menu_config())
        .ui(ui, |ui| {
            menu_style(ui);
            ui.spacing_mut().button_padding.x = crate::csd::HEADER_PAD;
            menus(ui, app)
        })
        .inner
}

/// *Move to sheet*, with the sheets the selection can go to.
fn move_to_sheet(ui: &mut Ui, app: &mut App) {
    use patiocnc_core::sheets;
    let mut to = None;
    sub(ui, app.to_sheet_why(), tr("Move to sheet"), |ui| {
        app.menu_item(ui, A::MoveToNextSheet);
        ui.separator();
        let d = app.doc.data();
        let on = sheets::holding(d, app.doc.selection());
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for (k, s) in sheets::all(d).iter().enumerate() {
                    if on.first() != Some(&s.id) && ui.button(sheets::listed(d, k)).clicked() {
                        to = Some(s.id);
                        ui.close();
                    }
                }
            });
    });
    if let Some(id) = to {
        app.move_to_sheet(id);
    }
}
