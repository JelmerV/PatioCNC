//! The machine manager's Post tab: the post that writes the machine's G-code (one of the five built-ins, or the machine's own
//! package in its folder), Customise, Open folder, Reload, Test post, the capabilities in one line, what stops the machine from exporting,
//! and the post's settings as a form made from its `[properties]`. The decisions are the core's: `machines::set_post` (the values the new
//! post keeps), `Store::customise` / `use_own_post` / `reload`, `machines::post_issues`, `post::describe::caps_summary`, `post::props`
//! (reading a field, the check the export makes) and `machines::set_prop` (a default is not stored). This file draws and calls.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{n_, tr, tr_dyn, tr_f};
use patiocnc_core::machines::{self as machs, Customised};
use patiocnc_core::post::{self, props, Dialect, Post, PropKind, PropValue};

/// The titles of the built-in posts' and the TX-35's settings, so that they are translated (a post's own titles are shown as written).
#[cfg_attr(not(test), allow(dead_code))]
pub const TITLES: [&str; 8] = [
    n_("Line numbers (N10, N20…)"),
    n_("Arcs (G2/G3) for circles and rounded corners"),
    n_("Start code: your own lines after the setup, before the first move"),
    n_("End code: your own lines just before the program ends"),
    n_("Stop spindle (M5) before M06"),
    n_("Pre-select next tool after M06"),
    n_("Park height at the end (mm, work Z)"),
    n_("Feed set on the first line (mm/min): the controller has a feed before the first move"),
];

/// The hover help of a setting: PatioCNC's words for the settings it reads itself, the title and the default for a post's own.
pub fn help(key: &str, title: &str, default: &PropValue) -> String {
    match key {
        post::LINE_NUMBERS => tr("Number the G-code lines (N10, N20…), for controllers that want them").into(),
        post::ARCS => tr("Write circles and rounded corners as G2/G3 arcs: much shorter files. Grbl, Mach3 and LinuxCNC support them; check yours with the test lines first.").into(),
        post::START_CODE => tr("Written after the setup lines (units, absolute mode, work offset) and before the first tool is chosen: a warm-up, a probe, an M-code. One command per line.").into(),
        post::END_CODE => tr("Written at the very end, after the spindle stops and the tool returns to X0 Y0, just before the program ends: park the tool, switch on a dust shoe or light. One command per line.").into(),
        post::STOP_SPINDLE_BEFORE_TOOL_CHANGE => tr("M5 before every tool change while the spindle runs, so that stopping it does not rest on the controller's tool-change macro. Off: the program writes no M5 of its own before M06. The export checks the text either way.").into(),
        post::PARK_Z => tr("The height the program goes up to at its end, before X0 Y0, and before every tool change (work coordinates). Never lower than the safe height: the export says so when it raises it.").into(),
        _ => tr_f("{title}: a setting of this post ({key}, default {default}).", &[("title", &title), ("key", &key), ("default", &default.to_string())]),
    }
}

pub fn post_tab(ui: &mut Ui, app: &mut App) {
    let Some(mut m) = app.libs.machines.get(&app.libs.mach_sel).cloned() else {
        return;
    };
    let id = m.id.clone();
    let lw = 92.0_f32;
    let local = post::machine::choice(m.post.as_deref()) == post::machine::PostChoice::Local;
    // an action on the post itself (pick, Customise, Reload) is done on the list at once; settings are collected in `m`
    let mut post_action: Option<String> = None;
    let mut changed = false;

    egui::Grid::new("post_pick").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
        crate::widgets::label_cell(ui, lw, tr("Post"));
        ui.horizontal(|ui| {
            let own_name = m.post_package.as_ref().map(|p| post::machine::load_package(p).map(|k| k.name().to_string()).unwrap_or_else(|_| tr("its own post (does not load)").to_string()));
            let own_label = own_name.as_ref().map(|n| tr_f("{name} (this machine's own post)", &[("name", n)]));
            let cur: String = match post::machine::choice(m.post.as_deref()) {
                post::machine::PostChoice::Local => own_label.clone().unwrap_or_else(|| tr("its own post (no post.toml)").to_string()),
                post::machine::PostChoice::Builtin(d) => d.name().to_string(),
                // not a post this version has: the value as it is, until one is picked (the issues below say why it cannot export)
                _ => tr_f("{post} (choose a post)", &[("post", &format!("\"{}\"", m.post.as_deref().unwrap_or_default()))]),
            };
            let mut labels: Vec<&str> = Dialect::ALL.iter().map(|d| d.name()).collect();
            if let Some(o) = &own_label { labels.push(o.as_str()); }
            let gw = crate::widgets::combo_fit(ui, &labels).clamp(180.0, 280.0);
            let mut pick: Option<String> = None;
            let r = egui::ComboBox::from_id_salt("post_pick_combo").width(gw).selected_text(crate::widgets::combo_elide(ui, &cur, gw)).show_ui(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for d in Dialect::ALL {
                    let name = d.name();
                    let tip = match d {
                        Dialect::Mach => tr("Tool changes as T1 M6 (the controller asks you to swap the tool), a safe-start line, G54 and M30 at the end"),
                        Dialect::Marlin => tr("Motion only: no M3 or M5 and no G54. The program stops (M0 with a message) for you to start and stop the spindle by hand, has no M2 or M30 at the end, and the zero is wherever you set it with G92"),
                        Dialect::GrblHal | Dialect::FluidNc => tr("Written like GRBL for now; the name is kept with the machine and shown in the G-code's first line"),
                        Dialect::Grbl => tr("Tool changes as M0 with a message, G54 in the header and M2 at the end"),
                    };
                    if ui.selectable_label(!local && cur == name, name).on_hover_text(tip).clicked() { pick = Some(d.post_ref()); }
                }
                if let Some(own) = &own_label {
                    if ui.selectable_label(local, own.as_str()).on_hover_text(tr("The post package in this machine's folder (post.toml): edit it there")).clicked() { pick = Some("local".into()); }
                }
            });
            r.response.tip(tr("The post writes this machine's G-code: one of the built-ins, or a post of its own in the machine's folder (post.toml)."));
            if let Some(p) = pick.filter(|p| Some(p.as_str()) != m.post.as_deref()) { post_action = Some(p); }
            let cr = ui.add_enabled(!local, egui::Button::new(tr("Customise…"))).on_disabled_hover_text(tr("This machine already uses its own post: edit post.toml in its folder"))
                .tip(tr("Copy this built-in post into the machine's folder as post.toml, to change it there. The machine then uses its own post; its G-code stays the same until you edit the file."));
            if cr.clicked() { post_action = Some("customise".into()); }
        });
        ui.end_row();
        // the capabilities in one line
        ui.label("");
        match post::for_machine(&m) {
            Ok(p) => { ui.add(egui::Label::new(egui::RichText::new(post::describe::caps_summary(&p)).weak()).wrap()); }
            Err(_) => { ui.weak("—"); }
        }
        ui.end_row();
        crate::widgets::label_cell(ui, lw, tr("Folder"));
        ui.horizontal(|ui| {
            let dir = app.libs.mach_store.folder_of(&id);
            let shown = dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| tr("not saved yet").to_string());
            let room = (ui.available_width() - 200.0).max(60.0);
            ui.add(egui::Label::new(egui::RichText::new(crate::widgets::elide_text(ui, &shown, room)).monospace().weak())).on_hover_text(shown.clone());
            let tip_open = tr("Open the machine's folder (machine.json, and post.toml for a post of its own) in the file manager");
            if ui.button(tr("Open folder")).on_hover_text(tip_open).clicked() { post_action = Some("open".into()); }
            if ui.button(tr("Reload")).on_hover_text(tr("Read post.toml again from the machine's folder, after you edited it there")).clicked() { post_action = Some("reload".into()); }
        });
        ui.end_row();
    });
    ui.add_space(4.0);
    if ui.button(tr("Test post…")).on_hover_text(tr("The test program as this post writes it, beside the post's file: what patio-gcode --check-post prints for this machine")).clicked() { app.ui.win.test_post = true; }

    // Customise found a post.toml in the folder: replace it, or use it
    if app.libs.customise_ask {
        ui.add_space(6.0);
        let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
        ui.add(egui::Label::new(egui::RichText::new(tr("The machine's folder already has a post.toml. Replace it with a fresh copy of the built-in, or use the one that is there?")).color(col)).wrap());
        ui.horizontal(|ui| {
            if ui.button(tr("Replace it")).clicked() {
                post_action = Some("customise!".into());
            }
            if ui.button(tr("Use the one in the folder")).clicked() {
                post_action = Some("use-own".into());
            }
            if ui.button(tr("Cancel")).clicked() {
                app.libs.customise_ask = false;
            }
        });
    }

    // what stops this machine from exporting: the post's load error (file, line, fix), a setting it does not accept
    let issues = machs::post_issues(&m);
    if !issues.is_empty() {
        ui.add_space(8.0);
        let col = crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode);
        for i in &issues {
            let at = match (&i.file, i.line) {
                (Some(f), Some(l)) => tr_f("{file}, line {line}: ", &[("file", f), ("line", &l)]),
                (Some(f), None) => format!("{f}: "),
                _ => String::new(),
            };
            ui.add(
                egui::Label::new(egui::RichText::new(format!("{at}{}", i.message)).color(col))
                    .wrap(),
            );
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(tr("This machine cannot export until this is fixed."))
                    .color(col)
                    .strong(),
            )
            .wrap(),
        );
        // settings the post does not have or refuses: one click takes them out
        let mut fixed = m.clone();
        if m.post.is_some()
            && !machs::set_post(&mut fixed, m.post.as_deref().unwrap_or_default()).is_empty()
            && ui.button(tr("Remove these settings")).clicked()
        {
            m = fixed;
            changed = true;
        }
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tr("Settings of the post")).strong());
    ui.add_space(4.0);
    match post::for_machine(&m) {
        Ok(p) => changed |= settings(ui, app.ui.disp_in, &mut app.libs.mach_msg, &mut m, &p),
        Err(_) => {
            ui.weak(tr("The settings show when the post loads."));
        }
    }

    if let Some(a) = post_action {
        act(app, &id, &a);
        return;
    }
    if changed {
        if let Some(slot) = app.libs.machines.get_mut(&id) {
            *slot = m;
        }
        app.libs.mach_msg.clear();
        app.machine_edited();
    }
}

/// An action on the machine's post: a post picked, Customise (and its answers), Open folder, Reload.
fn act(app: &mut App, id: &str, a: &str) {
    let removed = |d: &[String]| {
        if d.is_empty() {
            String::new()
        } else {
            format!(
                " {}",
                tr_f(
                    "Settings the new post does not have were removed: {keys}.",
                    &[("keys", &d.join(", "))]
                )
            )
        }
    };
    match a {
        "open" => {
            if app.libs.mach_store.folder_of(id).is_none() {
                app.save_machines();
            }
            match app.libs.mach_store.folder_of(id) {
                Some(d) => { let _ = std::fs::create_dir_all(&d); let _ = open::that_detached(d); }
                None => app.libs.mach_msg = tr("PatioCNC has no settings folder on this computer, so a machine has no folder for a post of its own.").into(),
            }
            return;
        }
        "reload" => match app.libs.mach_store.reload(&mut app.libs.machines, id) {
            Ok(n) if n.is_empty() => {
                app.libs.mach_msg = tr("Read post.toml again from the machine's folder.").into()
            }
            Ok(n) => app.libs.mach_msg = n.join(" "),
            Err(e) => {
                app.libs.mach_msg = e;
                return;
            }
        },
        "customise" | "customise!" => {
            let name = app
                .libs
                .machines
                .get(id)
                .and_then(|m| post::for_machine(m).ok())
                .map(|p| p.name().to_string())
                .unwrap_or_default();
            match app
                .libs
                .mach_store
                .customise(&mut app.libs.machines, id, a == "customise!")
            {
                Ok(Customised::Done { dropped }) => {
                    app.libs.customise_ask = false;
                    app.libs.mach_msg = tr_f("{name} is now this machine's own post: edit post.toml in its folder, then press Reload.", &[("name", &name)]) + removed(&dropped).as_str();
                }
                Ok(Customised::Exists) => {
                    app.libs.customise_ask = true;
                    return;
                }
                Err(e) => {
                    app.libs.mach_msg = e;
                    return;
                }
            }
        }
        "use-own" => match app.libs.mach_store.use_own_post(&mut app.libs.machines, id) {
            Ok(d) => {
                app.libs.customise_ask = false;
                app.libs.mach_msg = tr("The machine uses the post.toml in its folder.").to_string()
                    + removed(&d).as_str();
            }
            Err(e) => {
                app.libs.mach_msg = e;
                return;
            }
        },
        p => {
            let Some(m) = app.libs.machines.get_mut(id) else {
                return;
            };
            let d = machs::set_post(m, p);
            app.libs.mach_msg = removed(&d).trim().to_string();
        }
    }
    app.post_changed(id);
}

/// The form of the post's settings: a checkbox, a number field (in the app's length units for a length), a drop-down or a text box, each
/// with its title and its help. A value is saved only when the post accepts it (the export's own check); a wrong one is shown at its
/// field. Returns true when a value changed.
fn settings(
    ui: &mut Ui,
    disp_in: bool,
    mach_msg: &mut String,
    m: &mut patiocnc_core::model::Machine,
    p: &post::machine::MachinePost,
) -> bool {
    let mut changed = false;
    if p.properties().is_empty() {
        ui.weak(tr("This post has no settings."));
    }
    let width = ui.available_width() - 12.0;
    for def in p.properties_in_file_order() {
        let cur = m
            .post_props
            .get(&def.key)
            .cloned()
            .unwrap_or_else(|| def.default.clone());
        let title = tr_dyn(&def.title).to_string();
        let tip = help(&def.key, &title, &def.default);
        match &def.kind {
            PropKind::Bool => {
                let mut b = matches!(cur, PropValue::Bool(true));
                if crate::widgets::check(ui, &mut b, title.as_str())
                    .tip(tip)
                    .changed()
                {
                    machs::set_prop(m, &def.key, PropValue::Bool(b));
                    changed = true;
                }
            }
            PropKind::Int | PropKind::Number => {
                let length = props::is_length(&def.key);
                let k = if length && disp_in { 25.4 } else { 1.0 };
                let bid = egui::Id::unique(("prop_text", &m.id, &def.key, length && disp_in));
                let eid = bid.with("error");
                let mut err: Option<String> = ui.data(|d| d.get_temp(eid));
                let mut text: String = ui
                    .data(|d| d.get_temp(bid))
                    .unwrap_or_else(|| props::input_text(&cur, k));
                ui.horizontal(|ui| {
                    let r = crate::theme::components::field(
                        ui,
                        egui::TextEdit::singleline(&mut text).desired_width(80.0),
                    )
                    .tip(tip.clone());
                    if length {
                        ui.weak(if disp_in { "in" } else { "mm" });
                    }
                    let lr = ui.add(egui::Label::new(title.as_str()).wrap());
                    crate::widgets::tip_rect(ui, lr.rect, &def.key, tip.clone());
                    if r.changed() {
                        match props::parse_input(def, &text, k)
                            .and_then(|v| p.check_prop(&def.key, &v))
                        {
                            Ok(v) => {
                                machs::set_prop(m, &def.key, v);
                                changed = true;
                                err = None;
                            }
                            Err(e) => err = Some(e.message()),
                        }
                    }
                    // not being typed in and right: the field shows the saved value (after a Reload, a switch of units)
                    if !r.has_focus() && err.is_none() {
                        text = props::input_text(
                            m.post_props.get(&def.key).unwrap_or(&def.default),
                            k,
                        );
                    }
                });
                ui.data_mut(|d| {
                    d.insert_temp(bid, text);
                    match &err {
                        Some(e) => {
                            d.insert_temp(eid, e.clone());
                        }
                        None => {
                            d.remove::<String>(eid);
                        }
                    }
                });
                if let Some(e) = err {
                    ui.colored_label(
                        crate::msg::colour(crate::app::Level::Error, ui.visuals().dark_mode),
                        tr_f("Not saved: {why}", &[("why", &e)]),
                    );
                }
            }
            PropKind::Enum(opts) => {
                let mut pick: Option<String> = None;
                ui.horizontal(|ui| {
                    let shown = cur.to_string();
                    let r = egui::ComboBox::from_id_salt(("prop_enum", &def.key))
                        .selected_text(shown.clone())
                        .show_ui(ui, |ui| {
                            for o in opts {
                                if ui.selectable_label(*o == shown, o).clicked() {
                                    pick = Some(o.clone());
                                }
                            }
                        });
                    r.response.tip(tip.clone());
                    let lr = ui.add(egui::Label::new(title.as_str()).wrap());
                    crate::widgets::tip_rect(ui, lr.rect, &def.key, tip.clone());
                });
                if let Some(o) = pick {
                    if let Ok(v) = p.check_prop(&def.key, &PropValue::Text(o)) {
                        machs::set_prop(m, &def.key, v);
                        changed = true;
                    }
                }
            }
            PropKind::Text => {
                let lr = ui.add(egui::Label::new(title.as_str()).wrap());
                crate::widgets::tip_rect(ui, lr.rect, &def.key, tip.clone());
                let mut s = match &cur {
                    PropValue::Text(t) => t.clone(),
                    v => v.to_string(),
                };
                let one = p.prop_one_line(&def.key);
                let hint = match def.key.as_str() {
                    post::START_CODE => "e.g. M3 S8000",
                    post::END_CODE => "e.g. G53 G0 X0 Y200",
                    _ => "",
                };
                let r = if one {
                    crate::theme::components::field(
                        ui,
                        egui::TextEdit::singleline(&mut s)
                            .desired_width(width)
                            .hint_text(hint),
                    )
                } else {
                    crate::theme::components::field(
                        ui,
                        egui::TextEdit::multiline(&mut s)
                            .code_editor()
                            .desired_rows(3)
                            .desired_width(width)
                            .hint_text(hint),
                    )
                }
                .tip(tip.clone());
                if r.changed() {
                    let v = PropValue::Text(if s.trim().is_empty() {
                        String::new()
                    } else {
                        s
                    });
                    match p.check_prop(&def.key, &v) {
                        Ok(v) => {
                            machs::set_prop(m, &def.key, v);
                            changed = true;
                        }
                        Err(e) => {
                            ui.colored_label(
                                crate::msg::colour(
                                    crate::app::Level::Error,
                                    ui.visuals().dark_mode,
                                ),
                                tr_f("Not saved: {why}", &[("why", &e.message())]),
                            );
                        }
                    }
                }
                if !one {
                    ui.add(egui::Label::new(egui::RichText::new(tr("Added as typed. The time estimate and the 3D preview ignore any moves in these lines.")).small().weak()).wrap());
                }
            }
        }
        ui.add_space(4.0);
    }
    // a machine whose post can write arcs: the lines that show whether the controller runs them
    if p.properties().iter().any(|d| d.key == post::ARCS) {
        ui.add_space(4.0);
        if ui.button(tr("Copy test lines")).on_hover_text(tr("A half circle to send with the spindle off and the tool well above the work. If the machine draws it, it supports arcs.")).clicked() {
            ui.ctx().copy_text("G21 G90 G17\nG0 X0 Y0\nG2 X10 Y0 I5 J0 F300\n".into());
            *mach_msg = tr("Test lines copied. Send them with the spindle off and the tool well above the work: a half circle means arcs work, a straight move or an error means they don't.").into();
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every title of a built-in's or the TX-35's settings is in `TITLES`, so that the translation has it.
    #[test]
    fn the_shipped_posts_settings_are_translated() {
        let tx = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/machines/tx35/post.toml"
        ))
        .unwrap();
        let tx = patiocnc_core::post::Package::load("tx35", &tx).unwrap();
        let mut all: Vec<&patiocnc_core::post::Package> = patiocnc_core::post::Dialect::ALL
            .iter()
            .map(|d| patiocnc_core::post::builtin(*d))
            .collect();
        all.push(&tx);
        for p in all {
            for d in p.properties() {
                assert!(
                    TITLES.contains(&d.title.as_str()),
                    "{}: \"{}\" is not in TITLES",
                    p.name(),
                    d.title
                );
            }
        }
    }
}
