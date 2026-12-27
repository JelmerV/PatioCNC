//! File → Preferences: the settings that belong to the person and not to a project: the look (theme, language) and how lengths and
//! speeds are shown. A choice takes effect at once and is remembered, so there is nothing to apply: the window closes with the cross in its header.
use crate::app::App;
use crate::widgets::Tip;
use crate::zoomcard::{seg2, seg3};
use eframe::egui;
use patiocnc_core::i18n::tr;
use patiocnc_core::toollib::SPEED_UNITS;

/// A section title with a thin rule under it, the same in every section and window.
fn section(ui: &mut egui::Ui, title: &str) {
    crate::theme::components::section_header(ui, title);
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.prefs {
        return;
    }
    let mut close = false;
    let mut theme: Option<&str> = None;
    let mut look_changed = false;
    let mut fonts_changed = false;
    let mut lang: Option<String> = None;
    egui::Window::new("Preferences").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Preferences", egui::pos2(560.0, 120.0))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(420.0));
        if crate::csd::dialog_header(ui, tr("Preferences"), true) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
            let lw = [tr("Theme"), tr("Colours"), tr("Fonts"), tr("Language"), tr("Show"), tr("Show lengths in"), tr("Speeds in"), tr("Decimals in millimetres"), tr("Decimals in inches"), tr("Smallest fraction"), tr("Projects"), tr("Imports"), tr("G-code"), tr("Settings")].iter().map(|t| crate::panels::tw(ui, t)).fold(0.0_f32, f32::max);
            // the choices sit in one column, as wide as the widest of them
            let field_w = |ui: &egui::Ui| (ui.available_width() - lw - 10.0).max(120.0);
            section(ui, tr("Appearance"));
            egui::Grid::new("pref_look").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Theme"));
                let sel = match app.ui.theme_mode.as_str() { "light" => 1, "dark" => 2, _ => 0 };
                let (c, _) = seg3(ui, [tr("System"), tr("Light"), tr("Dark")], [tr("Follow the light or dark setting of the desktop"), tr("Always light, whatever the desktop uses"), tr("Always dark, whatever the desktop uses")], sel);
                if let Some(i) = c { theme = Some(["system", "light", "dark"][i]); }
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Colours"));
                let colours = crate::theme::Colours::parse(app.ui.prefs.colours.as_deref());
                let sel = usize::from(colours == crate::theme::Colours::Desktop);
                let (c, _) = seg2(ui, ["PatioCNC", tr("Desktop")], [tr("The PatioCNC colours: petrol and jade on calm neutral surfaces"), tr("The accent colour of the desktop on grey surfaces, like other apps of the desktop")], sel);
                if let Some(i) = c {
                    app.ui.prefs.colours = Some([crate::theme::Colours::Brand, crate::theme::Colours::Desktop][i].key().to_string());
                    look_changed = true;
                }
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Fonts"));
                let mut desktop_fonts = app.ui.prefs.desktop_fonts.unwrap_or(false);
                if crate::widgets::check(ui, &mut desktop_fonts, tr("Use desktop fonts")).tip(tr("The fonts of the desktop instead of Inter and IBM Plex Mono, which come with PatioCNC")).changed() {
                    app.ui.prefs.desktop_fonts = Some(desktop_fonts);
                    fonts_changed = true;
                }
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Language"));
                let saved = app.ui.prefs.language.clone().unwrap_or_else(|| "auto".into());
                let name_of = |code: &str| if code == "auto" { tr("Automatic") } else { patiocnc_core::i18n::LANGUAGES.iter().find(|(c, _, _)| *c == code).map(|(_, n, _)| *n).unwrap_or(tr("Automatic")) };
                let w = field_w(ui).min(220.0);
                egui::ComboBox::from_id_salt("pref_lang").width(w).selected_text(name_of(&saved)).show_ui(ui, |ui| {
                    ui.horizontal(|ui| { crate::widgets::flag(ui, ""); if ui.selectable_label(saved == "auto", tr("Automatic")).clicked() { lang = Some("auto".into()); } });
                    for (code, name, _) in patiocnc_core::i18n::LANGUAGES { ui.horizontal(|ui| { crate::widgets::flag(ui, code); if ui.selectable_label(saved == *code, *name).clicked() { lang = Some(code.to_string()); } }); }
                    if std::env::var_os("PATIOCNC_PSEUDO").is_some() && ui.selectable_label(saved == patiocnc_core::i18n::PSEUDO, tr("Pseudo (test)")).clicked() { lang = Some(patiocnc_core::i18n::PSEUDO.into()); }
                }).response.tip(tr("The language of the menus and windows. Automatic follows the system."));
                ui.end_row();
                // two switches, as asked for in issue #24: on a small screen with both views open the hints take room from the drawing
                crate::toolmgr::rlabel(ui, lw, tr("Show"));
                crate::widgets::check(ui, &mut app.ui.show_hints, tr("Navigation hints")).tip(tr("The hints for moving the 2D and 3D views at the left of the status bar (\"Drag: orbit · …\"). The instructions a tool shows while you use it stay."));
                ui.end_row();
                ui.label("");
                crate::widgets::check(ui, &mut app.ui.show_card_notes, tr("Explanations in the cards")).tip(tr("Sentences that explain a setting, like the one under the Draw settings or in an empty Clamps card. Warnings, and the words that complete a setting, stay."));
                ui.end_row();
            });
            ui.add_space(8.0);
            section(ui, tr("Drawing view"));
            ui.horizontal(|ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Navigation"));
                app.ui.prefs.navigation.choose(ui, field_w(ui).min(220.0));
            });
            ui.weak(app.ui.prefs.navigation.hint());
            ui.horizontal(|ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Display DPI"));
                let mut dpi = crate::zoomcard::display_dpi(ctx, app.ui.prefs.display_dpi);
                if crate::widgets::num(ui, [80.0, 24.0], &mut dpi, 30.0, 1000.0, 1.0, 1, "").changed() { app.ui.prefs.display_dpi = Some(dpi); }
                if ui.small_button(tr("Auto")).clicked() { app.ui.prefs.display_dpi = None; }
            });
            calibration(ui, &mut app.ui.prefs.display_dpi);
            if let Some(dpi) = crate::display_dpi::detected(ctx) {
                ui.weak(patiocnc_core::i18n::tr_f("Detected: {dpi} DPI", &[("dpi", &format!("{dpi:.1}"))]));
            } else {
                ui.weak(tr("Monitor dimensions unavailable; using a system scaling estimate."));
            }
            ui.horizontal(|ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Toolpath opacity"));
                let mut opacity = app.ui.prefs.toolpath_opacity.unwrap_or(0.4);
                if crate::theme::components::slider(ui, egui::Slider::new(&mut opacity, 0.1..=1.0).show_value(true)).changed() { app.ui.prefs.toolpath_opacity = Some(opacity); }
            });
            ui.add_space(8.0);
            section(ui, tr("Units"));
            for (label,unit,setting,default) in [
                (tr("Length step"),"mm",&mut app.ui.prefs.number_step,1.0),
                (tr("Angle step"),"°",&mut app.ui.prefs.angle_step,1.0),
                (tr("Feed step"),"mm/min",&mut app.ui.prefs.feed_step,50.0),
                (tr("Spindle step"),"rpm",&mut app.ui.prefs.rpm_step,100.0),
            ] {
                ui.horizontal(|ui| {
                    crate::toolmgr::rlabel(ui,lw,label);
                    let mut value=setting.unwrap_or(default);
                    if crate::widgets::num(ui,[80.0,24.0],&mut value,0.001,10000.0,1.0,3,"").changed() {*setting=Some(value);}
                    ui.weak(unit);
                });
            }
            ui.weak(tr("Arrow buttons and Up/Down use these steps. Hold Shift for 10×. Length and feed steps follow display units automatically."));

            egui::Grid::new("pref_units").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Show lengths in"));
                let (c, _) = seg2(ui, [tr("Millimetres"), tr("Inches")], [tr("Lengths are shown and typed in millimetres"), tr("Lengths are shown and typed in inches")], app.ui.disp_in as usize);
                if let Some(i) = c { app.ui.disp_in = i == 1; }
                ui.end_row();
                ui.label("");
                crate::widgets::why_ui(ui.add_enabled_ui(app.ui.disp_in, |ui| { crate::widgets::check(ui, &mut app.ui.frac_in, tr("Fractions (3/16)")).tip(tr("Show inch values as fractions of an inch, where they are one")); }), (!app.ui.disp_in).then(|| tr("Only for inches: choose inches above")));
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Decimals in millimetres"));
                crate::widgets::why_ui(ui.add_enabled_ui(!app.ui.disp_in, |ui| {
                    let ex = |n: usize| format!("{n} ({:.*})", n, 12.3456789);
                    let names: Vec<String> = (0..=crate::widgets::MAX_MM_DECIMALS).map(ex).collect();
                    let w = crate::widgets::combo_fit(ui, &names.iter().map(|s| s.as_str()).collect::<Vec<_>>()).max(90.0);
                    egui::ComboBox::from_id_salt("pref_mm_dec").width(w).selected_text(ex(app.ui.mm_dec)).show_ui(ui, |ui| {
                        for n in 0..=crate::widgets::MAX_MM_DECIMALS { ui.selectable_value(&mut app.ui.mm_dec, n, ex(n)); }
                    }).response.tip(tr("How many decimals a millimetre field shows, for a typical length (a field that needs more or fewer keeps the difference). Typed values are never rounded."));
                }), app.ui.disp_in.then(|| tr("Only for millimetres: choose millimetres above")));
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Decimals in inches"));
                crate::widgets::why_ui(ui.add_enabled_ui(app.ui.disp_in, |ui| {
                    let ex = |n: usize| format!("{n} ({:.*})", n, 12.3456789);
                    let names: Vec<String> = (2..=5).map(ex).collect();
                    let w = crate::widgets::combo_fit(ui, &names.iter().map(|s| s.as_str()).collect::<Vec<_>>()).max(90.0);
                    egui::ComboBox::from_id_salt("pref_inch_dec").width(w).selected_text(ex(app.ui.inch_dec)).show_ui(ui, |ui| {
                        for n in 2..=5 { ui.selectable_value(&mut app.ui.inch_dec, n, ex(n)); }
                    }).response.tip(tr("How many decimals an inch field shows, for a typical length (a field that needs more or fewer keeps the difference). Typed values are never rounded."));
                }), (!app.ui.disp_in).then(|| tr("Only for inches: choose inches above")));
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Smallest fraction"));
                crate::widgets::why_ui(ui.add_enabled_ui(app.ui.disp_in && app.ui.frac_in, |ui| {
                    let nm = |d: u32| format!("1/{d}");
                    let names = crate::widgets::FRACTION_DENOMS.map(nm);
                    let w = crate::widgets::combo_fit(ui, &names.each_ref().map(|s| s.as_str())).max(70.0);
                    egui::ComboBox::from_id_salt("pref_frac_den").width(w).selected_text(nm(app.ui.frac_den)).show_ui(ui, |ui| {
                        for d in crate::widgets::FRACTION_DENOMS { ui.selectable_value(&mut app.ui.frac_den, d, nm(d)); }
                    }).response.tip(tr("The smallest fraction of an inch that shown values are rounded to. Typed values are never rounded."));
                }), (!(app.ui.disp_in && app.ui.frac_in)).then(|| tr("Only with inches shown as fractions")));
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Speeds in"));
                let sname = app.tool_speed().0;
                let w = crate::widgets::combo_fit(ui, &SPEED_UNITS.iter().map(|(n, _)| *n).collect::<Vec<_>>()).max(90.0);
                egui::ComboBox::from_id_salt("pref_speed").width(w).selected_text(sname).show_ui(ui, |ui| {
                    let slot = app.tool_speed_slot();
                    for (i, (n, _)) in SPEED_UNITS.iter().enumerate() { ui.selectable_value(slot, i, *n); }
                }).response.tip(tr("The unit of feeds in the tool library and the operations. The G-code units are set by the machine."));
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.label(egui::RichText::new(tr("Decimals and fractions only change how values are shown: what you type is kept in full.")).weak());
            ui.label(egui::RichText::new(tr("The G-code units are set by the machine, not here.")).weak());
            ui.add_space(8.0);
            section(ui, tr("Drawing import"));
            let mut keep = crate::prefs::keep_curves(&app.ui.prefs);
            if crate::widgets::check(ui, &mut keep, tr("Keep curves of SVG and DXF drawings")).tip(tr("Lines, arcs and curves of an imported drawing become curve shapes: their nodes can be edited, and operations cut them within the job accuracy. Off, they become polylines as in earlier versions.")).changed() {
                app.ui.prefs.import_curves = Some(keep);
            }
            ui.weak(tr("Only for drawings imported from now on: shapes already in a project stay as they are."));
            ui.add_space(8.0);
            section(ui, tr("Recovery"));
            let mut autosave=app.ui.prefs.autosave_enabled.unwrap_or(true);
            if crate::widgets::check(ui,&mut autosave,tr("Save recovery copies automatically")).changed(){app.ui.prefs.autosave_enabled=Some(autosave);}
            ui.horizontal(|ui| {
                ui.label(tr("Interval"));
                let mut seconds=app.ui.prefs.autosave_seconds.unwrap_or(30);
                egui::ComboBox::from_id_salt("recovery_interval").selected_text(format!("{seconds} s")).show_ui(ui,|ui|{
                    for n in [30,60,300]{ui.selectable_value(&mut seconds,n,format!("{n} s"));}
                });
                app.ui.prefs.autosave_seconds=Some(seconds);
            });
            ui.weak(tr("Recovery copies are separate from your saved project. After a crash, restore a copy at startup or from the File menu."));
            section(ui, tr("Data"));
            let btn_w = 96.0;
            let rows: [(&str, Option<String>, crate::app::DlgKind); 3] = [
                (tr("Projects"), app.ui.prefs.dir_project.clone(), crate::app::DlgKind::DirProject),
                (tr("Imports"), app.ui.prefs.dir_svg.clone(), crate::app::DlgKind::DirImport),
                (tr("G-code"), app.ui.prefs.dir_gcode.clone(), crate::app::DlgKind::DirGcode),
            ];
            for (name, dir, kind) in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    crate::toolmgr::rlabel(ui, lw, name);
                    let path_w = (ui.available_width() - btn_w - 28.0 - 2.0 * 10.0).max(60.0);
                    let shown = dir.as_deref().map(|d| crate::widgets::elide_text(ui, &crate::about::home_short(d), path_w)).unwrap_or_else(|| tr("Not set yet").to_string());
                    ui.allocate_ui_with_layout(egui::vec2(path_w, ui.spacing().interact_size.y), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.set_width(path_w); ui.add(egui::Label::new(egui::RichText::new(shown).weak()).truncate()).on_hover_text(dir.clone().unwrap_or_default()); });
                    if ui.add_sized([btn_w, ui.spacing().interact_size.y], egui::Button::new(tr("Choose…"))).clicked() {
                        let start = crate::prefs::StartDir::default().or(&dir);
                        app.spawn_dialog(kind, move || { let mut dlg = rfd::FileDialog::new(); if let Some(d) = start.find() { dlg = dlg.set_directory(d); } dlg.pick_folder() });
                    }
                    if crate::icons::small_icon_button_why(ui, crate::icons::Icon::Close, dir.is_none().then(|| tr("No folder remembered yet")), tr("Forget this folder")).clicked() {
                        match kind { crate::app::DlgKind::DirProject => app.ui.prefs.dir_project = None, crate::app::DlgKind::DirImport => app.ui.prefs.dir_svg = None, _ => app.ui.prefs.dir_gcode = None }
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                crate::toolmgr::rlabel(ui, lw, tr("Settings"));
                if ui.button(tr("Open config folder")).tip(tr("Where your tool libraries, machines and settings are saved")).clicked() {
                    if let Some(d) = crate::toolmgr::config_dir() { let _ = std::fs::create_dir_all(&d); let _ = open::that_detached(d); }
                }
            });
            #[cfg(target_os = "macos")]
            {
                if let Some(dir) = crate::toolmgr::config_dir() {
                    ui.weak(dir.display().to_string());
                }
                ui.weak(tr("If access is denied, choose another folder or grant access in Privacy & Security, then retry."));
            }
            ui.add_space(6.0);
            section(ui, tr("Backup"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                crate::toolmgr::rlabel(ui, lw, tr("Settings and libraries"));
                if ui.button(tr("Export…")).tip(tr("Write your settings, tool libraries and machines into one file, to keep a copy or to move to another computer")).clicked() {
                    app.export_setup_dialog();
                }
                if ui.button(tr("Import…")).tip(tr("Restore your settings, tool libraries and machines from a file written by PatioCNC (or PutiaCNC)")).clicked() {
                    app.import_setup_dialog();
                }
            });
            ui.weak(tr("Export saves your settings, your tool libraries and your machines in one file. Importing such a file replaces your current setup; the setup it replaces is kept in the config folder, not deleted."));
            ui.add_space(8.0);
            section(ui, tr("Privacy"));
            egui::Grid::new("pref_usage").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("");
                let mut on = !app.ui.prefs.usage_off;
                if crate::widgets::check(ui, &mut on, tr("Record usage and performance on this computer")).tip(tr("Keeps a record of what you do in PatioCNC and how long it takes, to help fix bugs. It is never sent: Help → Usage data shows it and saves it as a file for you to send.")).changed() {
                    app.ui.prefs.usage_off = !on;
                    crate::prefs::modify(|s| s.usage_off = !on);
                    let info = app.ui.usage_info.unwrap_or_default();
                    crate::usage::set_recording(on, crate::toolmgr::config_dir(), info);
                }
                ui.end_row();
                ui.label("");
                if ui.button(tr("Usage data…")).tip(tr("What PatioCNC has recorded on this computer to help fix bugs; save it as a file to send, or delete it")).clicked() { app.ui.usage.open(ctx); }
                ui.end_row();
            });
            ui.add_space(8.0);
            section(ui, tr("Updates"));
            egui::Grid::new("pref_updates").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("");
                let mut auto = app.ui.updater.auto;
                crate::widgets::check(ui, &mut auto, tr("Check for updates when PatioCNC starts")).tip(tr("Asks GitHub for the latest release once, when the program starts. Nothing else is sent."));
                if auto != app.ui.updater.auto { app.ui.updater.auto = auto; crate::prefs::modify(|s| s.update_check = auto); }
                ui.end_row();
                ui.label("");
                if ui.button(tr("Check for updates…")).tip(tr("Asks GitHub for the latest release; nothing is contacted unless you ask")).clicked() { app.ui.updater.open = true; app.ui.updater.check(ctx, false); }
                ui.end_row();
            });
        });
    }));
    if let Some(m) = theme {
        app.ui.theme_mode = m.to_string();
        look_changed = true;
    }
    if look_changed {
        app.ui.theme = app.current_theme();
        crate::theme::apply_style(ctx, &app.ui.theme);
    }
    if fonts_changed {
        crate::theme::apply_fonts(ctx, app.ui.prefs.desktop_fonts.unwrap_or(false));
    }
    if let Some(code) = lang {
        patiocnc_core::i18n::set_language(&code);
        crate::prefs::modify(|s| s.language = Some(code.clone()));
        app.ui.prefs.language = Some(code);
    }
    if close {
        app.ui.win.prefs = false;
    }
}

/// Keep the physical scale intact on narrow displays by shortening the ruler in whole millimetres.
fn calibration(ui: &mut egui::Ui, saved: &mut Option<f64>) {
    let dpi = crate::zoomcard::display_dpi(ui.ctx(), *saved);
    let scale = crate::zoomcard::actual_scale(dpi, ui.ctx().pixels_per_point());
    let length = ((ui.available_width() - 2.) / scale)
        .floor()
        .clamp(1., 100.);
    ui.weak(patiocnc_core::i18n::tr_f(
        "Measure the {length} mm bar with a ruler and enter its actual length.",
        &[("length", &length)],
    ));
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(length * scale, ui.spacing().interact_size.y),
        egui::Sense::hover(),
    );
    let stroke = ui.visuals().widgets.noninteractive.fg_stroke;
    ui.painter().hline(rect.x_range(), rect.center().y, stroke);
    for x in [rect.left(), rect.right()] {
        ui.painter().vline(x, rect.y_range(), stroke);
    }
    let id = ui
        .scope_id()
        .with(("measurement", dpi.to_bits(), length.to_bits()));
    let mut measured = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(length as f64);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{} (mm)", tr("Measured")));
        crate::widgets::num(ui, [80., 24.], &mut measured, 0.1, 2000., 0.1, 1, "");
        let corrected = corrected_dpi(dpi, length, measured);
        if ui
            .add_enabled(
                (30.0..=1000.0).contains(&corrected),
                egui::Button::new(tr("Calibrate")),
            )
            .on_disabled_hover_text(tr(
                "Check the measured length. Display DPI must be between 30 and 1000.",
            ))
            .clicked()
        {
            *saved = Some(corrected);
            measured = length as f64;
        }
    });
    ui.data_mut(|d| d.insert_temp(id, measured));
}

fn corrected_dpi(dpi: f64, nominal_mm: f32, measured_mm: f64) -> f64 {
    dpi * f64::from(nominal_mm) / measured_mm
}

#[test]
fn calibration_compensates_for_short_and_long_measurements() {
    assert_eq!(corrected_dpi(96., 100., 80.), 120.);
    assert_eq!(corrected_dpi(192., 75., 90.), 160.);
}
