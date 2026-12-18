//! Side panels, toolbar and status bar.
use crate::app::{Action, App, ExportTab, Level, Step};
use crate::csd::ShowFollowing;
use crate::icons::{icon_text_button, paint_icon, small_icon_button, Icon};
use crate::toolmgr::rlabel;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::ids::OperationId;
mod bottom;
mod dialogs;
mod flutecard;
mod menu;
mod project;
pub mod status;
mod stock;
pub use self::bottom::*;
pub use self::dialogs::*;
pub use self::menu::*;
pub use self::project::*;
pub use self::status::status_bar;
use self::stock::*;

/// User names are project metadata; operation types still determine machining behavior.
pub fn operation_name(op: &patiocnc_core::model::Operation) -> String {
    patiocnc_core::objects::operation_name(op)
}

/// The default font has no ″ glyph; show a plain quote instead.
pub(super) fn clean(s: &str) -> String {
    s.replace('″', "\"")
}

pub(super) const DIRS: &[(&str, &str)] = &[("climb", n_("Climb")), ("conv", n_("Conventional"))];
pub(super) const ZEROS: &[(&str, &str)] = &[
    ("ll", n_("Lower-left")),
    ("lr", n_("Lower-right")),
    ("ul", n_("Upper-left")),
    ("ur", n_("Upper-right")),
    ("c", n_("Center")),
];
pub(super) const MATERIALS: &[(&str, &str)] = &[
    ("wood", n_("Light wood")),
    ("darkwood", n_("Dark wood")),
    ("plywood", n_("Plywood")),
    ("mdf", "MDF"),
    ("acrylic", n_("Acrylic")),
    ("metal", n_("Metal")),
    ("foam", n_("Foam")),
    ("paper", n_("Paper")),
];
/// The same two choices for a plug piece, with a shorter first name so that the box is no wider than the fields above it.
pub(super) const PIECE_ZMODES: &[(&str, &str)] = &[("top", n_("Top")), ("h", n_("Height"))];
pub(super) const ZMODES: &[(&str, &str)] = &[("top", n_("Stock top")), ("h", n_("Height"))];

pub fn label_of(opts: &[(&str, &str)], v: &str) -> String {
    opts.iter()
        .find(|(k, _)| *k == v)
        .map(|(_, l)| patiocnc_core::i18n::tr_dyn(l))
        .unwrap_or_else(|| v.to_string())
}

pub(super) fn tool_pd_of(tools: &[patiocnc_core::model::Tool], id: &str) -> Option<f64> {
    tools.iter().find(|t| t.id == id).map(|t| t.pd)
}

/// Little up/down arrows (a spin button) for whole-number fields. Returns true when a value changed.
pub(super) fn spin_arrows(ui: &mut Ui, v: &mut f64, lo: f64, hi: f64) -> bool {
    let h = ui.spacing().interact_size.y;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, h), egui::Sense::hover());
    let mut changed = false;
    for (k, up) in [(0, true), (1, false)] {
        let r = egui::Rect::from_min_size(
            rect.min + egui::vec2(0.0, k as f32 * h / 2.0),
            egui::vec2(16.0, h / 2.0),
        );
        let resp = ui.interact(r, ui.scope_id().with(("spin", k)), egui::Sense::click());
        let enabled = if up { *v < hi } else { *v > lo };
        if resp.hovered() && enabled {
            ui.painter().rect_filled(
                r.shrink(1.0),
                crate::theme::radius::S,
                ui.visuals().widgets.hovered.bg_fill,
            );
        }
        let col = if enabled {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color().gamma_multiply(0.5)
        };
        let c = r.center();
        let d = if up { -1.0_f32 } else { 1.0 };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                c + egui::vec2(-3.5, -d * 1.5),
                c + egui::vec2(3.5, -d * 1.5),
                c + egui::vec2(0.0, d * 2.0),
            ],
            col,
            egui::Stroke::NONE,
        ));
        if resp.clicked() && enabled {
            *v = (*v + if up { 1.0 } else { -1.0 }).clamp(lo, hi);
            changed = true;
        }
    }
    changed
}

#[track_caller]
pub(super) fn dv_w(ui: &mut Ui, w: f32, v: &mut f64, lo: f64, hi: f64, suffix: &str) -> bool {
    dv_r(ui, w, v, lo, hi, suffix).changed()
}

/// Like [`dv_w`], returning the field's response (to give it help).
#[track_caller]
pub(super) fn dv_r(
    ui: &mut Ui,
    w: f32,
    v: &mut f64,
    lo: f64,
    hi: f64,
    suffix: &str,
) -> egui::Response {
    crate::widgets::num(
        ui,
        [w, ui.spacing().interact_size.y],
        v,
        lo,
        hi,
        0.25,
        2,
        suffix,
    )
}

/// Length versions of `dv_w` / `dv_r`: the value is in mm, the field shows the Display units.
#[track_caller]
pub(super) fn dl_w(ui: &mut Ui, w: f32, v: &mut f64, lo: f64, hi: f64, suffix: &str) -> bool {
    dl_r(ui, w, v, lo, hi, suffix).changed()
}
#[track_caller]
pub(super) fn dl_r(
    ui: &mut Ui,
    w: f32,
    v: &mut f64,
    lo: f64,
    hi: f64,
    suffix: &str,
) -> egui::Response {
    crate::widgets::len(
        ui,
        [w, ui.spacing().interact_size.y],
        v,
        lo,
        hi,
        0.25,
        2,
        suffix,
    )
}

pub(super) fn combo_w2(
    ui: &mut Ui,
    w: f32,
    id: &str,
    cur: &mut String,
    opts: &[(&str, &str)],
    prefix: &str,
    tip: &str,
) -> (bool, egui::Rect) {
    let mut ch = false;
    // a long name is cut short to the box, rather than the box growing past the card
    let shown = elide(
        ui,
        &format!("{prefix}{}", label_of(opts, cur)),
        (w - 30.0).max(40.0),
    );
    let r = egui::ComboBox::from_id_salt(id)
        .width(w - 10.0)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (k, l) in opts {
                if ui
                    .selectable_label(cur == k, patiocnc_core::i18n::tr_dyn(l))
                    .clicked()
                    && cur != k
                {
                    *cur = k.to_string();
                    ch = true;
                }
            }
        });
    if !tip.is_empty() {
        {
            use crate::widgets::Tip;
            r.response.clone().tip(tip);
        }
    }
    (ch, r.response.rect)
}

pub(super) fn combo_w(
    ui: &mut Ui,
    w: f32,
    id: &str,
    cur: &mut String,
    opts: &[(&str, &str)],
    prefix: &str,
    tip: &str,
) -> bool {
    combo_w2(ui, w, id, cur, opts, prefix, tip).0
}

pub fn right_panel(ui: &mut Ui, app: &mut App) {
    let theme = app.ui.theme;
    // `Operations` has the operation cards; `Export` its three tabs
    if app.ui.step != Step::Export {
        ops_panel(ui, app);
        return;
    }
    crate::view3d::tabs_badged(
        ui,
        &theme,
        &mut app.ui.export_tab,
        &[
            (ExportTab::Export, tr("Export"), 0),
            (ExportTab::Gcode, tr("G-code"), 0),
            (ExportTab::Notes, tr("Notes"), 0),
        ],
    );
    ui.separator();
    let tab = app.ui.export_tab;
    if tab == ExportTab::Notes {
        if notes_panel(ui, &mut app.doc) {
            app.after_doc_edit();
        }
        return;
    }
    {
        let (d, n) = (app.doc.data().post_name(), app.doc.data().numbered());
        ui.add(egui::Label::new(egui::RichText::new(tr_f("Output for {dialect}{numbered}. Dialect, units, line numbers and safe Z are set per machine (File → Machines).", &[("dialect", &d), ("numbered", &if n { tr(", numbered lines") } else { "" })])).weak()).wrap());
        ui.add_space(4.0);
        if crate::exportui::wcs_pick(ui, &mut app.doc) {
            app.after_doc_edit();
        }
        ui.add_space(4.0);
        // plug pieces have a file of their own: choose which one to read
        if app.tp.state.gcode_part > app.tp.state.pieces.len() && !app.gen_stale() {
            app.tp.state.gcode_part = 0;
        }
        if !app.tp.state.pieces.is_empty() {
            if app.tp.state.pieces.len() == 1 {
                let (c, _) = crate::zoomcard::seg2(ui, [tr("Main piece"), tr("Plug piece")], [tr("The G-code for the main stock"), tr("The G-code for the separate piece the plug is cut from (its own file, its own work zero)")], app.tp.state.gcode_part.min(1));
                if let Some(i) = c {
                    app.tp.state.gcode_part = i;
                }
            } else {
                let names: Vec<String> = app
                    .tp
                    .state
                    .pieces
                    .iter()
                    .map(|pp| {
                        tr_f(
                            "Plug piece (operation {n})",
                            &[("n", &(pp.job.op_index + 1))],
                        )
                    })
                    .collect();
                let cur = if app.tp.state.gcode_part == 0 {
                    tr("Main piece").to_string()
                } else {
                    names[app.tp.state.gcode_part - 1].clone()
                };
                egui::ComboBox::from_id_salt("gcode_part_pick")
                    .selected_text(cur)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.tp.state.gcode_part, 0, tr("Main piece"));
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut app.tp.state.gcode_part, i + 1, n.as_str());
                        }
                    });
            }
            ui.add_space(4.0);
        }
    }
    let mut export = false;
    let mut copy: Option<String> = None;
    // the lines of the event the 3D preview is at are highlighted (the source map links them, `gcodelink`); a click on a line takes the
    // preview there
    let cur = if app.ui.v3.part == app.tp.state.gcode_part {
        app.current_gcode_lines()
    } else {
        None
    };
    let first = cur.as_ref().map(|r| r.start);
    let scroll_to = if first != app.tp.state.gcode_seen {
        app.tp.state.gcode_seen = first;
        first
    } else {
        None
    };
    let mut clicked = None;
    let mut sheet = false;
    let mut export_ops = app.export_ops();
    let mut export_checks = ExportChecks::of(&app.tp, app.gen_stale());
    match (&app.tp.state.output, tab) {
        (Some(main), ExportTab::Gcode | ExportTab::Export) => {
            let o = std::sync::Arc::clone(
                app.tp
                    .state
                    .gcode_part
                    .checked_sub(1)
                    .and_then(|i| app.tp.state.pieces.get(i))
                    .map_or(main, |pp| &pp.output),
            );
            let several = !app.tp.state.pieces.is_empty();
            // what the program will do, in plain words; read again (beside the window: it reads every line) only when the G-code changed
            let key = (app.tp.state.out_ver, app.tp.state.gcode_part);
            let fresh = app.summary_for(key, &o);
            // the `Export` tab has what the program will do; the `G-code` tab its lines
            if let (ExportTab::Export, Some((_, rows))) = (
                tab,
                app.tp
                    .state
                    .summary
                    .as_ref()
                    .or(Some(&((0, 0), Vec::new()))),
            ) {
                let warn_col = crate::theme::status(ui.visuals().dark_mode).attention;
                // on a short window the summary scrolls, so the G-code list and the buttons below it always keep their room
                let cap = (ui.available_height() - 60.0).max(90.0);
                egui::ScrollArea::vertical()
                    .id_salt("gcode_summary_scroll")
                    .max_height(cap)
                    .auto_shrink([false, true])
                    .show_following(ui, |ui| {
                        egui::CollapsingHeader::new(egui::RichText::new(tr("Operations")).strong())
                            .id_salt("export_ops")
                            .default_open(true)
                            .show(ui, |ui| {
                                export_ops.show(ui);
                            });
                        egui::CollapsingHeader::new(
                            egui::RichText::new(tr("Checks and warnings")).strong(),
                        )
                        .id_salt("export_checks")
                        .default_open(true)
                        .show(ui, |ui| {
                            export_checks.show(ui, warn_col);
                        });
                        egui::CollapsingHeader::new(
                            egui::RichText::new(tr("What this will do")).strong(),
                        )
                        .id_salt("gcode_summary")
                        .default_open(true)
                        .show(ui, |ui| {
                            if !fresh {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Spinner::new());
                                    ui.weak(tr("Reading the program…"));
                                });
                                return;
                            }
                            let lw = rows.iter().map(|r| tw(ui, r.label)).fold(0.0_f32, f32::max);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for r in rows {
                                // the label stays level with the first line of a text that wraps
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(lw, 0.0),
                                        egui::Layout::top_down(egui::Align::Max),
                                        |ui| {
                                            ui.set_width(lw);
                                            ui.label(r.label);
                                        },
                                    );
                                    let t = egui::RichText::new(&r.text);
                                    ui.add(
                                        egui::Label::new(if r.warn {
                                            t.color(warn_col)
                                        } else {
                                            t
                                        })
                                        .wrap(),
                                    );
                                });
                            }
                        });
                        // what the generator chose or skipped, apart from the summary above (its warnings are in the warnings list)
                        let infos: Vec<&str> = o
                            .notes
                            .iter()
                            .filter(|n| n.level == patiocnc_core::toolpath::NoteLevel::Info)
                            .map(|n| n.text.as_str())
                            .collect();
                        if !infos.is_empty() {
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(2.0);
                            egui::CollapsingHeader::new(
                                egui::RichText::new(tr("Notes on the toolpath")).strong(),
                            )
                            .id_salt("gcode_notes")
                            .default_open(true)
                            .show(ui, |ui| {
                                for n in infos {
                                    crate::msg::line(ui, Level::Info, n);
                                }
                            });
                        }
                    });
            }
            if tab == ExportTab::Gcode {
                ui.label(
                    egui::RichText::new(tr_f("G-code ({n} lines)", &[("n", &o.lines.len())]))
                        .strong(),
                );
                ui.add_space(2.0);
            }
            // Copy / Export sit at the bottom; the G-code takes the rest of the height
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.add_space(8.0);
                if tab == ExportTab::Export {
                    ui.horizontal(|ui| {
                        if ui.button(tr("Export G-code…")).on_hover_text(if several { tr("Save the G-code to files: one for the main piece and one for each plug piece (Ctrl+E)") } else { tr("Save the G-code to a file (Ctrl+E)") }).clicked() { export = true; }
                        if app.setup_sheet_pending() {
                            ui.spinner();
                            ui.label(tr("Preparing setup sheet…"));
                        } else {
                            let no_sheet = patiocnc_core::why::toolpath(true, app.gen_stale(), None).map(tr).unwrap_or("");
                            if ui.add_enabled(!app.gen_stale(), egui::Button::new(tr("Setup sheet…"))).on_disabled_hover_text(no_sheet).clicked() { sheet = true; }
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Copy")).on_hover_text(if several { tr("Copy the G-code shown to the clipboard") } else { tr("Copy the G-code to the clipboard") }).clicked() { copy = Some(o.gcode()); }
                    if ui.button(tr("Export G-code…")).on_hover_text(if several { tr("Save the G-code to files: one for the main piece and one for each plug piece (Ctrl+E)") } else { tr("Save the G-code to a file (Ctrl+E)") }).clicked() { export = true; }
                });
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
                    let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
                    if let Some(c) = scroll_to {
                        let step = row_h + ui.spacing().item_spacing.y;
                        area = area.vertical_scroll_offset((c as f32 * step - 100.0).max(0.0));
                    }
                    let (hi, hover) = (ui.visuals().selection.bg_fill, ui.visuals().widgets.hovered.weak_bg_fill);
                    let col = ui.visuals().text_color();
                    area.show_rows(ui, row_h, o.lines.len(), |ui, range| {
                        for i in range {
                            let g = ui.painter().layout_no_wrap(o.lines[i].clone(), egui::TextStyle::Monospace.resolve(ui.style()), col);
                            let w = g.size().x.max(ui.available_width());
                            let (r, resp) = ui.allocate_exact_size(egui::vec2(w, row_h), egui::Sense::click());
                            if cur.as_ref().is_some_and(|c| c.contains(&i)) { ui.painter().rect_filled(r, crate::theme::radius::S, hi); } else if resp.hovered() { ui.painter().rect_filled(r, crate::theme::radius::S, hover); }
                            ui.painter().galley(r.min, g, col);
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { clicked = Some(i); }
                        }
                    });

                });
            });
        }
        (_, ExportTab::Notes) => {}
        (None, _) if app.doc.data().ops.is_empty() => {
            ui.weak(tr("Add an operation to generate G-code."));
        }
        (None, _) => {
            ui.label(crate::widgets::localize(
                ui,
                &app.tp
                    .state
                    .gen_error
                    .clone()
                    .unwrap_or_else(|| "Nothing generated yet.".into()),
            ));
        }
    }
    if let Some(t) = copy {
        ui.ctx().copy_text(t);
    }
    app.apply_export_ops(&export_ops);
    if let Some(i) = export_checks.show {
        crate::checkui::show_in_3d(&app.tp, &mut app.ui, i);
    }
    if export {
        app.export_gcode_dialog();
    }
    if sheet {
        app.setup_sheet_dialog();
    }
    if let Some(i) = clicked {
        app.ui.v3.part = app.tp.state.gcode_part;
        app.ui.v3.goto_line = Some(i);
        app.show_in_3d();
    }
}

/// The Notes tab: the project's own notes (always editable, saved with the project). What the toolpath generator
/// has to say is in the G-code tab, under "Notes on the toolpath".
pub(super) fn notes_panel(ui: &mut Ui, doc: &mut crate::app::Document) -> bool {
    ui.label(tr("Project notes"));
    let row_h = ui.text_style_height(&egui::TextStyle::Body);
    let rows = (((ui.available_height() - 12.0) / row_h).floor() as usize).max(4);
    let mut notes = doc.data().notes.clone();
    // the field fills the panel and grows with its text: a scroll area keeps the rest reachable when the text is longer than the panel (the
    // field scrolls to the text cursor by itself while typing)
    let r = egui::ScrollArea::vertical()
        .id_salt("notes_scroll")
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| {
            crate::theme::components::field(
                ui,
                egui::TextEdit::multiline(&mut notes)
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .hint_text(tr("Material, fixtures, jobs to remember…")),
            )
        })
        .inner;
    // one undo step per editing session (the gesture stays open while the field has focus); Ctrl+Z in the field undoes the typing itself
    r.changed()
        && patiocnc_core::commands::project::set_notes(doc, notes).is_ok_and(|o| o.changed.any())
}

/// Work-origin picker: a square with a point at each corner and one in the centre.
/// `val` is one of ll, lr, ul, ur, c. Returns true when it changed.
pub fn tw(ui: &Ui, s: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.fonts_mut(|f| {
        f.layout_no_wrap(s.to_string(), font, Color32::WHITE)
            .size()
            .x
    })
    .ceil()
}

/// Shorten `s` with an ellipsis so it fits in `max_w` pixels.
pub(super) fn elide(ui: &Ui, s: &str, max_w: f32) -> String {
    if tw(ui, s) <= max_w {
        return s.to_string();
    }
    let mut t: Vec<char> = s.chars().collect();
    while !t.is_empty() {
        t.pop();
        let c: String = t.iter().collect::<String>().trim_end().to_string() + "…";
        if tw(ui, &c) <= max_w {
            return c;
        }
    }
    "…".into()
}

pub(super) fn xy_picker(ui: &mut Ui, val: &mut String) -> bool {
    let size = 76.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let vis = ui.visuals().clone();
    let accent = vis.selection.bg_fill;
    let sq = rect.shrink(8.0);
    let p = ui.painter();
    p.rect(
        sq,
        crate::theme::radius::S,
        vis.extreme_bg_color,
        egui::Stroke::new(1.5_f32, vis.widgets.inactive.fg_stroke.color),
        egui::StrokeKind::Middle,
    );
    let pts = [
        ("ul", sq.left_top()),
        ("ur", sq.right_top()),
        ("ll", sq.left_bottom()),
        ("lr", sq.right_bottom()),
        ("c", sq.center()),
    ];
    let hover = resp.hover_pos();
    let near = hover.and_then(|h| {
        pts.iter()
            .filter(|(_, q)| q.distance(h) < 16.0)
            .min_by(|a, b| a.1.distance(h).total_cmp(&b.1.distance(h)))
            .map(|(k, _)| *k)
    });
    let mut changed = false;
    if resp.clicked() {
        if let Some(k) = near {
            if *val != k {
                *val = k.to_string();
                changed = true;
            }
        }
    }
    for (k, q) in pts {
        let sel = *val == k;
        if sel {
            p.circle_filled(q, 6.5, accent);
            let ring = vis.selection.stroke.color;
            p.circle_stroke(q, 6.5, egui::Stroke::new(1.5_f32, ring));
        } else {
            let hot = near == Some(k);
            p.circle(
                q,
                4.5,
                if hot {
                    vis.widgets.hovered.bg_fill
                } else {
                    vis.window_fill
                },
                egui::Stroke::new(
                    1.5_f32,
                    if hot {
                        accent
                    } else {
                        vis.widgets.inactive.fg_stroke.color
                    },
                ),
            );
        }
    }
    if near.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let name = ZEROS
        .iter()
        .find(|(k, _)| *k == val.as_str())
        .map(|(_, n)| *n)
        .unwrap_or("");
    resp.on_hover_text(tr_f(
        "Work origin (X0 Y0): {name}",
        &[("name", &patiocnc_core::i18n::tr_dyn(name))],
    ));
    changed
}

pub fn fmt_num(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Dismissible message bar under the view tabs (import warnings, save errors...). Wraps at any width.
pub fn message_bar(ui: &mut Ui, chrome: &mut crate::app::Chrome) {
    let Some(msg) = chrome.error.clone() else {
        return;
    };
    let level = chrome.banner_level_now();
    let dark = chrome.theme.dark;
    let col = crate::msg::colour(level, dark);
    let mut close = false;
    ui.horizontal_top(|ui| {
        ui.add_space(2.0);
        crate::msg::sign(ui, level);
        let w = (ui.available_width() - 34.0).max(60.0);
        ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
            ui.set_width(w);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(crate::widgets::localize(ui, &msg)).color(col),
                )
                .wrap(),
            );
        });
        if icon_close(ui).clicked() {
            close = true;
        }
    });
    if close {
        chrome.error = None;
    }
}

/// The bar for clamp collisions: which operations run into which clamps, and a way to see where. It cannot be dismissed; it is there
/// while the toolpath hits a clamp. (The warnings bar's count and list still include these.)
pub fn clamp_bar(ui: &mut Ui, tp: &crate::app::Toolpaths, chrome: &mut crate::app::Chrome) {
    let col = crate::msg::colour(Level::Error, chrome.theme.dark);
    let mut ops: Vec<usize> = tp
        .state
        .clamp_hits
        .iter()
        .flat_map(|h| h.1.iter().copied())
        .collect();
    ops.sort_unstable();
    ops.dedup();
    let mut clamps: Vec<usize> = tp.state.clamp_hits.iter().map(|h| h.0).collect();
    clamps.sort_unstable();
    clamps.dedup();
    let list = |v: &[usize]| -> String {
        let n: Vec<String> = v.iter().map(|x| (x + 1).to_string()).collect();
        match n.split_last() {
            None => String::new(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => tr_f(
                "{list} and {last}",
                &[("list", &rest.join(", ")), ("last", last)],
            ),
        }
    };
    let text = match (ops.len() == 1, clamps.len() == 1) {
        (true, true) => tr_f(
            "Operation {ops} runs into clamp {clamps}. Move the clamp or change the drawing.",
            &[("ops", &list(&ops)), ("clamps", &list(&clamps))],
        ),
        (true, false) => tr_f(
            "Operation {ops} runs into clamps {clamps}. Move the clamp or change the drawing.",
            &[("ops", &list(&ops)), ("clamps", &list(&clamps))],
        ),
        (false, true) => tr_f(
            "Operations {ops} run into clamp {clamps}. Move the clamp or change the drawing.",
            &[("ops", &list(&ops)), ("clamps", &list(&clamps))],
        ),
        (false, false) => tr_f(
            "Operations {ops} run into clamps {clamps}. Move the clamp or change the drawing.",
            &[("ops", &list(&ops)), ("clamps", &list(&clamps))],
        ),
    };
    // the first finding about a clamp, once the checks have listed them
    let first = tp
        .state
        .checks
        .findings()
        .position(|f| f.kind.about_clamps() && f.mv.is_some());
    let mut show = false;
    // the button at the right, the sign and the text in what is left; everything centred on the row's middle
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .add_enabled(first.is_some(), egui::Button::new(tr("Show in 3D")))
            .on_disabled_hover_text(tr("No move of the toolpath hits this clamp"))
            .on_hover_text(tr(
                "Jump the 3D preview to the first move that hits the clamp",
            ))
            .clicked()
        {
            show = true;
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(2.0);
            crate::msg::sign(ui, Level::Error);
            ui.add(egui::Label::new(egui::RichText::new(&text).color(col)).wrap());
        });
    });
    if show {
        if let Some(i) = first {
            crate::checkui::show_in_3d(tp, chrome, i);
        }
    }
}

pub(super) fn icon_close(ui: &mut Ui) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(
        egui::Vec2::splat(crate::theme::button::SMALL),
        egui::Sense::click(),
    );
    if resp.hovered() {
        ui.painter().rect_filled(
            r,
            crate::theme::radius::M,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    paint_icon(
        ui.painter(),
        Icon::Close,
        r.center(),
        ui.visuals().text_color(),
        crate::theme::icon::SMALL,
    );
    resp.on_hover_text(tr("Dismiss"))
}

/// A number for a one-line summary: no trailing zeros.
pub(super) fn fnum(v: f64) -> String {
    let t = format!("{:.1}", v);
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The `Export` tab's list of operations: read-only names, cutters and times, each with its eye and Solo for the 3D view, and an edit
/// button that goes to the operation's card in `Operations`.
struct ExportOps {
    rows: Vec<(OperationId, String, String, f64, bool, bool)>,
    eye: Option<OperationId>,
    solo: Option<OperationId>,
    edit: Option<OperationId>,
}

impl App {
    /// The rows of the `Export` tab's operations list.
    fn export_ops(&mut self) -> ExportOps {
        let app = self;
        let n = app.doc.data().ops.len();
        let times: Vec<f64> = crate::timeui::total_timing(&mut app.tp, &app.doc).map_or_else(
            || vec![0.0; n],
            |t| t.ops.iter().map(|o| o.total()).collect(),
        );
        let d = app.doc.data();
        let rows = d
            .ops
            .iter()
            .enumerate()
            .map(|(k, o)| {
                let tool = d
                    .tools
                    .iter()
                    .find(|t| t.id == o.p.tool)
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                (
                    o.id,
                    format!("{}. {}", k + 1, patiocnc_core::objects::operation_name(o)),
                    tool,
                    times.get(k).copied().unwrap_or(0.0),
                    d.hidden_ops.contains(&o.id),
                    app.canvas.solo_op == Some(o.id),
                )
            })
            .collect();
        ExportOps {
            rows,
            eye: None,
            solo: None,
            edit: None,
        }
    }

    /// What was clicked in the `Export` tab's operations list.
    fn apply_export_ops(&mut self, e: &ExportOps) {
        if let Some(id) = e.eye {
            self.doc.toggle_hidden_op(id);
        }
        if let Some(id) = e.solo {
            self.canvas.solo_op = if self.canvas.solo_op == Some(id) {
                None
            } else {
                Some(id)
            };
        }
        if let Some(id) = e.edit {
            self.doc.set_active_op(Some(id));
            self.ui.show_operations();
        }
    }
}

impl ExportOps {
    fn show(&mut self, ui: &mut Ui) {
        if self.rows.is_empty() {
            crate::theme::components::empty_state(
                ui,
                tr("No operations yet: add them in Operations."),
            );
            return;
        }
        for (id, name, tool, min, off, solo) in &self.rows {
            ui.horizontal(|ui| {
                let tip = if *off {
                    tr("Hidden in the 3D preview only: it is still exported. Click to show it")
                } else {
                    tr("Shown in the 3D preview. Click to hide it")
                };
                if crate::icons::small_icon_button(
                    ui,
                    if *off {
                        crate::icons::Icon::EyeOff
                    } else {
                        crate::icons::Icon::Eye
                    },
                    true,
                    tip,
                )
                .clicked()
                {
                    self.eye = Some(*id);
                }
                if crate::icons::small_toggle_button(
                    ui,
                    crate::icons::Icon::Solo,
                    *solo,
                    tr("Solo this operation in 2D and 3D; click again to show all"),
                )
                .clicked()
                {
                    self.solo = Some(*id);
                }
                let t = egui::RichText::new(name);
                ui.add(egui::Label::new(if *off { t.weak() } else { t }).truncate())
                    .on_hover_text(tool.as_str());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::icons::small_icon_button(
                        ui,
                        crate::icons::Icon::ChevR,
                        true,
                        tr("Edit it in Operations"),
                    )
                    .clicked()
                    {
                        self.edit = Some(*id);
                    }
                    if *min > 0.0 {
                        ui.weak(crate::app::fmt_time(*min));
                    }
                });
            });
        }
    }
}

/// The `Export` tab's checks: the warnings inline with *Show in 3D*, or a green line when there are none.
struct ExportChecks {
    rows: Vec<(usize, Level, String, bool)>,
    done: bool,
    show: Option<usize>,
}

impl ExportChecks {
    fn of(tp: &crate::app::Toolpaths, stale: bool) -> Self {
        let st = &tp.state;
        let rows = st
            .checks
            .rows()
            .enumerate()
            .map(|(i, (_, f))| {
                (
                    i,
                    if f.kind.about_clamps() {
                        Level::Error
                    } else {
                        Level::Warning
                    },
                    f.msg.clone(),
                    f.mv.is_some(),
                )
            })
            .collect();
        ExportChecks {
            rows,
            done: !stale && st.output.is_some() && st.checks_ver == st.out_ver,
            show: None,
        }
    }
    fn show(&mut self, ui: &mut Ui, _warn: Color32) {
        if !self.done {
            ui.weak(tr("Checking the toolpath…"));
            return;
        }
        if self.rows.is_empty() {
            let green = crate::theme::status(ui.visuals().dark_mode).success;
            ui.label(
                egui::RichText::new(tr(
                    "✔ No warnings: nothing too deep, outside the machine or in a clamp's way.",
                ))
                .color(green),
            );
            return;
        }
        for (i, level, msg, at) in &self.rows {
            let r = crate::msg::line(ui, *level, &crate::widgets::localize(ui, msg));
            if *at
                && r.interact(egui::Sense::click())
                    .on_hover_text(tr("Show in 3D"))
                    .clicked()
            {
                self.show = Some(*i);
            }
        }
    }
}
