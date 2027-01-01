//! The tool editor: the fields of the selected tool, and the units they are shown in.
use super::{rack_machine, rlabel, DEFAULT_INK};
use crate::app::App;
use crate::icons::paint_cutter;
use crate::widgets::Tip;
use eframe::egui::{self, Align, Layout, Sense, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::toollib::{has_angle, shape_label, SHAPES, SPEED_UNITS};

fn unit_k(app: &App) -> f64 {
    if app.ui.disp_in {
        25.4
    } else {
        1.0
    }
}

fn units_row(
    ui: &mut Ui,
    disp_in: &mut bool,
    tool_speed_mm: &mut usize,
    tool_speed_in: &mut usize,
) {
    let slot = if *disp_in {
        tool_speed_in
    } else {
        tool_speed_mm
    };
    let sname = SPEED_UNITS[(*slot).min(SPEED_UNITS.len() - 1)].0;
    let mut speed = |ui: &mut Ui| {
        let names: Vec<_> = SPEED_UNITS.iter().map(|(n, _)| *n).collect();
        let width = crate::widgets::combo_fit(ui, &names).max(90.0);
        egui::ComboBox::from_id_salt("tspd")
            .width(width)
            .selected_text(sname)
            .show_ui(ui, |ui| {
                for (i, (n, _)) in SPEED_UNITS.iter().enumerate() {
                    ui.selectable_value(slot, i, *n);
                }
            });
        ui.label(tr("Speeds in"));
    };
    let mut length = |ui: &mut Ui| {
        let (c, _) = crate::zoomcard::seg2(ui, ["mm", "in"], ["", ""], *disp_in as usize);
        if let Some(i) = c {
            *disp_in = i == 1;
        }
        ui.label(tr("Show lengths in"));
    };
    let words =
        crate::panels::tw(ui, tr("Speeds in")) + crate::panels::tw(ui, tr("Show lengths in"));
    // the list, the two buttons and the gaps
    let narrow = words + 230.0 * crate::theme::text_scale(ui.ctx()) > ui.available_width();
    let mut line = |add: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal(|ui| {
            ui.set_max_width((ui.available_width() - 1.0).max(100.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| add(ui));
        });
    };
    // one line, or two where a narrow window has no room for both
    if narrow {
        line(&mut length);
        line(&mut speed);
    } else {
        line(&mut |ui| {
            speed(ui);
            ui.add_space(8.0);
            length(ui);
        });
    }
}

pub(super) fn tool_form(ui: &mut Ui, app: &mut App) {
    let uname = if app.ui.disp_in { "in" } else { "mm" };
    let k = unit_k(app);
    let (sname, fspd) = app.tool_speed();
    let Some(idx) = app
        .libs
        .tool_libs
        .current()
        .tools
        .iter()
        .position(|t| t.id == app.libs.tool_sel)
    else {
        return;
    };
    let mut t = app.libs.tool_libs.current().tools[idx].clone();
    let mut changed = false;

    // display units
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let aw = ui.available_width() - 10.0;
            let lw = crate::panels::tw(ui, tr("Stepover")).max(crate::panels::tw(ui, tr("Diameter"))).max(crate::panels::tw(ui, tr("Max pass"))).max(crate::panels::tw(ui, tr("Tip radius"))).max(crate::panels::tw(ui, tr("Arc radius"))).max(crate::panels::tw(ui, tr("Line width"))).max(crate::panels::tw(ui, tr("Draw speed"))) + 2.0;
            // a pen has a line width and two speeds: no spindle, flutes, stepover or depth per pass
            let pen = t.shape == "pen";
            // wide enough for the longest shape name, or the dropdown pushes the form (and the window) wider every frame
            let fw = SHAPES.iter().map(|(_, l)| crate::panels::tw(ui, tr(l)) + 34.0).fold(120.0_f32, f32::max).max(crate::widgets::combo_fit(ui, &SHAPES.iter().map(|(_, l)| tr(l)).collect::<Vec<_>>()) + 4.0);
            // every number of the form is as wide as the widest of them needs (each as it is drawn below), its unit beside it
            let need = |lo: f64, hi: f64, dec: usize, v: f64| crate::fields::number::need_plain(ui, lo, hi, dec, v);
            let fpt = [t.dia, t.pd].map(|v| need(0.01 / k, 1000.0 / k, 4, v / k)).into_iter()
                .chain([t.flute, t.shank, t.stick].map(|v| need(0.0, 1000.0 / k, 3, v / k)))
                .chain([t.feed, t.plunge].map(|v| need(0.001, 100000.0, 3, v / fspd)))
                .chain([need(0.0, 100000.0, 0, t.rpm), need(0.0, 50.0 / k, 3, t.tip / k), need(0.1 / k, 100.0 / k, 3, t.arc / k), need(10.0, 150.0, 3, t.angle)])
                .fold(60.0_f32, f32::max);
            let unit_w = [uname, "rpm", sname, "%"].iter().map(|u| crate::panels::tw(ui, u)).fold(0.0_f32, f32::max);
            let fw = fw.max(fpt + 8.0 + unit_w);
            // (a field's own width is given at the default font size)
            let fu = fpt / crate::theme::text_scale(ui.ctx());
            let sp = 8.0_f32; // label-to-field gap
            let gap = (aw - 2.0 * (lw + fw) - 4.0 * sp).max(8.0); // space between the two column pairs
            // One pair per row where the window with two side by side would not fit the screen (large text in a small window); the
            // tool list and the window's margins take the rest of its width.
            const BESIDE_THE_FORM: f32 = 370.0;
            let screen = crate::csd::dialog_bounds(ui.ctx()).width();
            let per_row = if BESIDE_THE_FORM + 2.0 * (lw + fw) + 4.0 * sp + 8.0 > screen { 1 } else { 2 };
            egui::Grid::new("tool_form_top").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
                rlabel(ui, lw, tr("Name"));
                changed |= crate::theme::components::field(ui, egui::TextEdit::singleline(&mut t.name).desired_width(aw - lw - sp).char_limit(60)).changed(); ui.end_row();
            });
            ui.add_space(2.0);
            // two columns of label + field pairs
            egui::Grid::new("tool_form").num_columns(5).spacing([sp, 8.0]).show(ui, |ui| {
                // shape block: picture in the right-hand columns of the first row, painted over the rows below
                // the picture of the cutter stands beside the first rows where there is room for it
                let pictured = per_row == 2 || lw + fw + 130.0 < aw;
                macro_rules! side { ($first:expr) => { if !pictured { ui.end_row(); } else {
                    ui.allocate_exact_size(egui::vec2(gap, 1.0), Sense::hover());
                    if $first {
                        let (cell, _) = ui.allocate_exact_size(egui::vec2(10.0, 22.0), Sense::hover());
                        let rect = egui::Rect::from_min_size(egui::pos2(cell.min.x + if per_row == 2 { (lw + sp + fw) / 2.0 - 30.0 } else { 0.0 }, cell.min.y - 2.0), egui::vec2(60.0, if has_angle(&t.shape) { 128.0 } else if t.shape == "arc" { 98.0 } else { 62.0 }));
                        paint_cutter(ui.painter(), rect, &t.shape, t.angle, if t.shape == "pen" { t.dia } else { t.tip / (t.dia / 2.0).max(1e-6) }, (t.arc / (t.dia / 2.0).max(1e-6), t.concave), ui.visuals().text_color());
                    } else { ui.label(""); }
                    ui.label("");
                    ui.end_row();
                } }; }
                rlabel(ui, lw, tr("Shape"));
                egui::ComboBox::from_id_salt("tshape").width(fw - 4.0).selected_text(shape_label(&t.shape)).show_ui(ui, |ui| {
                    for (key, lab) in SHAPES { if ui.selectable_label(t.shape == key, tr(lab)).clicked() {
                        t.shape = key.into();
                        // a tapered ball nose has a rounded tip by definition
                        if key == "taper" && t.tip <= 0.0 { t.tip = 0.5; }
                        // an arc profile bit starts as a plain round-over (arc = half the diameter)
                        if key == "arc" && t.arc <= 0.0 { t.arc = t.dia / 2.0; }
                        changed = true;
                    } }
                });
                side!(true);
                if t.shape == "arc" {
                    rlabel(ui, lw, tr("Arc radius"));
                    let mut r = t.arc / k;
                    if ui.horizontal(|ui| { let c = crate::widgets::num(ui, [fu, 22.0], &mut r, if t.concave { t.dia / 2.0 / k } else { 0.1 / k }, 100.0 / k, 0.1 / k, 3, "").tip(tr("The radius of the bit's rounded edge")).changed(); ui.weak(uname); c }).inner { t.arc = (r * k).max(if t.concave { t.dia / 2.0 } else { 0.1 }); changed = true; }
                    side!(false);
                    rlabel(ui, lw, tr("Edge"));
                    let (c, _) = crate::zoomcard::seg2(ui, [tr("Convex"), tr("Concave")], ["", ""], t.concave as usize);
                    if let Some(i) = c { t.concave = i == 1; changed = true; }
                    side!(false);
                }
                if has_angle(&t.shape) {
                    rlabel(ui, lw, tr("Angle"));
                    changed |= ui.horizontal(|ui| { let c = crate::widgets::num_kind(ui, [fu, 22.0], &mut t.angle, 10.0, 150.0, 0.5, 3, "", crate::widgets::NumberKind::Angle).tip(tr("The included angle of the tip: 90° cuts a groove as wide as twice its depth")).changed(); ui.weak("°"); c }).inner;
                    side!(false);
                    rlabel(ui, lw, tr("Tip radius"));
                    let mut r = t.tip / k;
                    if ui.horizontal(|ui| { let c = crate::widgets::num(ui, [fu, 22.0], &mut r, 0.0, 50.0 / k, 0.05 / k, 3, "").tip(tr("The radius of the rounded tip; 0 for a sharp point")).changed(); ui.weak(uname); c }).inner { t.tip = (r * k).max(0.0); changed = true; }
                    side!(false);
                }
                if pen {
                    // the picture takes the two right-hand cells of this row and the one above: keep them free of fields
                    rlabel(ui, lw, tr("Ink colour"));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let mut rgb = t.ink_rgb().unwrap_or(DEFAULT_INK);
                        if crate::colorpick::button(ui, "ink", &mut rgb, tr("The colour of the ink: shown in the 3D preview and next to the pen in the lists. It does not change the G-code")).changed() { t.color = Some(patiocnc_core::model::hex_rgb(rgb)); changed = true; }
                        if t.color.is_some() && crate::panels::reset_button(ui, tr("Back to the usual dark ink")) { t.color = None; changed = true; }
                    });
                    side!(false);
                } else {
                    rlabel(ui, lw, tr("Flutes"));
                    let mut fl = t.flutes as f64;
                    if crate::widgets::num(ui, [fu, 22.0], &mut fl, 1.0, 12.0, 0.1, 0, "").tip(tr("The number of cutting edges: with the feed and spindle speed it gives the chip load")).changed() { t.flutes = fl.round() as u32; changed = true; }
                    side!(false);
                }
                let holder_on = app.doc.data().machine.as_ref().is_some_and(|m| m.holder_on);
                let mut n = 0;
                let uw = fw - fpt - 8.0;
                macro_rules! cell { ($label:expr, $unit:expr, $ui:ident, $body:block) => {{
                    rlabel($ui, lw, $label);
                    $ui.horizontal(|$ui| {
                        $ui.spacing_mut().item_spacing.x = 8.0;
                        $body;
                        let (r, _) = $ui.allocate_exact_size(egui::vec2(uw, 22.0), Sense::hover());
                        $ui.painter().text(egui::pos2(r.min.x, r.center().y), egui::Align2::LEFT_CENTER, $unit, egui::TextStyle::Body.resolve($ui.style()), $ui.visuals().weak_text_color());
                    });
                    n += 1; if n % per_row == 0 { $ui.end_row(); } else { $ui.allocate_exact_size(egui::vec2(gap, 1.0), Sense::hover()); }
                }}; }
                cell!(if pen { tr("Line width") } else { tr("Diameter") }, uname, ui, {
                    let mut d = t.dia / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.01 / k, 1000.0 / k, 0.05 / k, 4, "").tip(if pen { tr("How wide the pen's line is") } else { tr("The cutting diameter of the bit") }).changed() { t.dia = d * k; t.sys = if app.ui.disp_in { "in" } else { "mm" }.into(); changed = true; }
                });
                if !pen { cell!(tr("Spindle"), "rpm", ui, { changed |= crate::widgets::num_kind(ui, [fu, 22.0], &mut t.rpm, 0.0, 100000.0, 50.0, 0, "", crate::widgets::NumberKind::Rpm).tip(tr("How fast the spindle turns while this tool cuts")).changed(); }); }
                cell!(if pen { tr("Draw speed") } else { tr("Feed") }, sname, ui, {
                    let mut f = t.feed / fspd;
                    if crate::widgets::num_kind(ui, [fu, 22.0], &mut f, 0.001, 100000.0, 1.0 / fspd.max(1.0), 3, "", crate::widgets::NumberKind::Feed(fspd)).tip(if pen { tr("How fast the pen moves over the paper") } else { tr("How fast the tool moves sideways through the material") }).changed() { t.feed = f * fspd; changed = true; }
                });
                cell!(if pen { tr("Pen down") } else { tr("Plunge") }, sname, ui, {
                    let mut f = t.plunge / fspd;
                    if crate::widgets::num_kind(ui, [fu, 22.0], &mut f, 0.001, 100000.0, 1.0 / fspd.max(1.0), 3, "", crate::widgets::NumberKind::Feed(fspd)).tip(if pen { tr("How fast the pen lowers onto the paper") } else { tr("How fast the tool goes down into the material") }).changed() { t.plunge = f * fspd; changed = true; }
                });
                if !pen { cell!(tr("Stepover"), "%", ui, { changed |= crate::widgets::num(ui, [fu, 22.0], &mut t.so, 1.0, 100.0, 0.5, 1, "").tip(tr("How far apart the passes of a pocket are, as a share of the diameter")).changed(); }); }
                if !pen { cell!(tr("Max pass"), uname, ui, {
                    let mut d = t.pd / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.01 / k, 1000.0 / k, 0.05 / k, 4, "").tip(tr("The deepest cut this tool takes in one pass; an operation can ask for less")).changed() { t.pd = d * k; changed = true; }
                }); }
                if !pen {
                cell!(tr("Cut length"), uname, ui, {
                    let mut d = t.flute / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.0, 1000.0 / k, 0.5 / k, 3, "").tip(tr("How deep the flutes reach: a deeper cut is flagged. 0 = unknown")).changed() { t.flute = (d * k).max(0.0); changed = true; }
                });
                cell!(tr("Shank dia."), uname, ui, {
                    let mut d = t.shank / k;
                    if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.0, 1000.0 / k, 0.05 / k, 3, "").tip(tr("The diameter of the shank above the flutes, checked against narrow cuts. 0 = unknown")).changed() { t.shank = (d * k).max(0.0); changed = true; }
                });
                }
                if holder_on && !pen {
                    cell!(tr("Stick-out"), uname, ui, {
                        let mut d = t.stick / k;
                        if crate::widgets::num(ui, [fu, 22.0], &mut d, 0.0, 1000.0 / k, 0.5 / k, 3, "").tip(tr("How far the tip sticks out below the holder. With the holder diameter in the machine settings, the holder is checked against the clamps.")).changed() { t.stick = (d * k).max(0.0); changed = true; }
                    });
                }
                if n % per_row != 0 { ui.end_row(); }
            });
            if pen {
                ui.add(egui::Label::new(egui::RichText::new(tr("A pen has no spindle. Line width is how wide its line is; draw speed is how fast it moves on the paper and pen down is how fast it lowers.")).weak()).wrap());
            } else {
            ui.add(egui::Label::new(egui::RichText::new(tr_f("Cut length is how deep the flutes reach and shank dia. the bit above them{stickout}; 0 means unknown.", &[("stickout", &if app.doc.data().machine.as_ref().is_some_and(|m| m.holder_on) { tr(", stick-out how far the tip stands below the holder") } else { "" })])).small().weak()).wrap());
            if let Some(m) = &app.doc.data().machine {
                let held = m.limits().held(&t, patiocnc_core::Units::Metric);
                if !held.what.is_empty() {
                    ui.add_space(4.0);
                    crate::msg::line(ui, crate::msg::held(&held), &tr_f("\"{machine}\" holds this tool to {warn}.", &[("machine", &m.name), ("warn", &held.what)]))
                        .tip(tr("The G-code uses the machine's limits, not the tool's values. Change them in File → Machines."));
                }
            }
            ui.add_space(8.0);
            // what these numbers mean for the cut
            egui::Grid::new("tool_form_est").num_columns(2).spacing([sp, 4.0]).show(ui, |ui| {
                use patiocnc_core::toollib::{chip_load, chip_load_range, load_level, removal_rate, Load};
                let (unit_len, per) = if app.ui.disp_in { ("in", 25.4) } else { ("mm", 1.0) };
                rlabel(ui, lw, tr("Chip load"));
                match chip_load(&t) {
                    Some(c) => {
                        let (lo, hi) = chip_load_range(&t);
                        let dark = ui.visuals().dark_mode;
                        let (txt, col) = match load_level(&t) {
                            Some(Load::Light) => (tr("light: the cutter may rub and heat up"), crate::msg::colour(crate::app::Level::Warning, dark)),
                            Some(Load::Heavy) => (tr("heavy: risk of a rough cut or a broken bit"), crate::msg::colour(crate::app::Level::Error, dark)),
                            _ => (tr("in the usual range"), crate::theme::status(dark).success),
                        };
                        // the help sits on both texts: a row that holds them would not get the pointer, the texts do
                        let help = tr_f("Feed / (spindle speed x flutes). A usual range for wood and plastics at this size is {lo} to {hi} {unit}/tooth; adjust it for your material and machine.", &[("lo", &format!("{:.4}", lo / per)), ("hi", &format!("{:.4}", hi / per)), ("unit", &unit_len)]);
                        let dir = if per_row == 1 { egui::Direction::TopDown } else { egui::Direction::LeftToRight };
                        ui.with_layout(Layout::from_main_dir_and_cross_align(dir, Align::Min), |ui| {
                            ui.label(tr_f("{v} {unit}/tooth", &[("v", &format!("{:.4}", c / per)), ("unit", &unit_len)])).tip(help.clone());
                            ui.label(egui::RichText::new(txt).color(col)).tip(help);
                        });
                    }
                    None => { ui.weak(tr("set the spindle speed to see it")); }
                }
                ui.end_row();
                rlabel(ui, lw, tr("Removal"));
                let r = removal_rate(&t);
                let txt = if app.ui.disp_in { format!("{:.2} in³/min", r / 16387.064) } else { format!("{:.1} cm³/min", r / 1000.0) };
                ui.weak(txt).tip(tr("Material removed per minute by a cut as wide as the stepover and as deep as the maximum pass"));
                ui.end_row();
            });
            }
            ui.add_space(8.0);
            // the tool's slot in the tool rack of the project's machine: shown here, set on the machine's Tool rack tab
            if let Some(m) = rack_machine(app) {
                let mut jump = false;
                egui::Grid::new("tool_form_slot").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
                    rlabel(ui, lw, tr("Rack slot"));
                    ui.horizontal(|ui| {
                        let text = match patiocnc_core::toolnum::slot_of(&m, &t.id) {
                            Some(s) => tr_f("T{n}, H{h} on \"{machine}\"", &[("n", &s.number), ("h", &s.length_offset.unwrap_or(s.number)), ("machine", &m.name)]),
                            None => tr_f("not in the tool rack of \"{machine}\"", &[("machine", &m.name)]),
                        };
                        let button = crate::panels::tw(ui, tr("Tool rack…")) + 30.0;
                        let room = (aw - lw - 2.0 * sp - button).max(60.0);
                        let tip = tr("The slot this tool sits in on the project's machine (T#) and its length offset (H#). Set it on the machine's Tool rack tab.");
                        let r = ui.add(egui::Label::new(crate::widgets::elide_text(ui, &text, room)).sense(egui::Sense::hover())).tip(tip);
                        let _ = r;
                        if ui.button(tr("Tool rack…")).on_hover_text(tr("Open the machine's Tool rack tab")).clicked() { jump = true; }
                    });
                    ui.end_row();
                });
                if jump { app.libs.mach_sel = m.id.clone(); app.libs.mach_tab = crate::machmgr::MachTab::Rack; app.ui.win.machines = true; }
                ui.add_space(8.0);
            }
            egui::Grid::new("tool_form_notes").num_columns(2).spacing([sp, 8.0]).show(ui, |ui| {
                rlabel(ui, lw, tr("Notes"));
                changed |= crate::theme::components::field(ui, egui::TextEdit::multiline(&mut t.notes).desired_rows(3).desired_width(aw - lw - sp)).changed(); ui.end_row();
            });
        });
    });

    if changed {
        app.libs.tool_libs.current_mut().tools[idx] = t;
        app.tools_edited();
        app.libs.tool_msg.clear();
    }
    ui.add_space((ui.available_height() - 56.0).max(0.0));
    // its own line, so it never runs into the unit selectors however narrow the window is
    let used = app
        .doc
        .data()
        .ops
        .iter()
        .filter(|o| o.p.tool == app.libs.tool_sel)
        .count();
    ui.weak(if used > 0 {
        tr_n(
            used as u64,
            "Used by {n} operation in this project.",
            "Used by {n} operations in this project.",
        )
    } else {
        " ".to_string()
    });
    units_row(
        ui,
        &mut app.ui.disp_in,
        &mut app.ui.tool_speed_mm,
        &mut app.ui.tool_speed_in,
    );
}
