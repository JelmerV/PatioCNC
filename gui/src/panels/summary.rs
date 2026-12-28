//! The Job summary, Preview's inspector: what the program will do and the settings of its files, the G-code, and the project's notes.
//!
//! All but the settings and the notes is read from the program on hand. While a newer one is worked out it is of the project before the
//! last change: it stays where it is and looks it.
use super::*;
use crate::app::{Chrome, Document, Toolpaths};
use crate::fields::{combo, combo_width, row::Section};
use crate::theme::space;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::split::Split;

/// What the summary shows that is worked out elsewhere.
pub(super) struct Facts {
    pub drawn: crate::checkui::Drawn,
    pub can_split: bool,
    pub sheet_pending: bool,
    /// Why there can be no setup sheet now.
    pub no_sheet: Option<String>,
    /// The active sheet: what is said about one program is about its.
    pub sheet: ObjectId,
    /// All sheets, when there are several.
    pub sheets: Vec<SheetLine>,
}

/// One of several sheets.
pub(super) struct SheetLine {
    pub id: ObjectId,
    pub name: String,
    /// How long its program takes, minutes. `None` when nothing is cut from it.
    pub time: Option<f64>,
}

impl Facts {
    /// Whose program is shown, when there are several sheets.
    fn sheet_name(&self, ui: &mut Ui) {
        if let Some(on) = self.sheets.iter().find(|s| s.id == self.sheet) {
            let name = egui::RichText::new(&on.name).strong();
            (ui.add(egui::Label::new(name).truncate())).on_hover_text(&on.name);
        }
    }
}

/// What a click in the panel asks of the window.
pub(super) enum Ask {
    /// The project was changed.
    Edited,
    SetupSheet,
}

pub(super) fn show(
    ui: &mut Ui,
    doc: &mut Document,
    tp: &mut Toolpaths,
    chrome: &mut Chrome,
    facts: &Facts,
) -> Option<Ask> {
    ui.heading(tr("Job summary"));
    tabs(ui, chrome.theme.accent(), &mut chrome.export_tab);
    ui.separator();
    match chrome.export_tab {
        ExportTab::Export => summary(ui, doc, tp, chrome, facts),
        ExportTab::Gcode => {
            gcode(ui, tp, chrome, facts);
            None
        }
        ExportTab::Notes => notes_panel(ui, doc).then_some(Ask::Edited),
    }
}

/// The row of tabs, the open one underlined. The room around the words gives way before a word runs out of the panel.
fn tabs(ui: &mut Ui, accent: Color32, open: &mut ExportTab) {
    let words = [
        (ExportTab::Export, tr("Summary")),
        (ExportTab::Gcode, tr("G-code")),
        (ExportTab::Notes, tr("Notes")),
    ];
    let widest = words.iter().map(|(_, word)| tw(ui, word)).sum::<f32>();
    let gap = space::XS;
    let room = ui.available_width() - widest - gap * (words.len() - 1) as f32;
    let pad = (room / words.len() as f32).clamp(space::S, 28.0);
    let height = ui.text_style_height(&egui::TextStyle::Body) + 2.0 * space::XS;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (tab, word) in words {
            let size = egui::vec2(tw(ui, word) + pad, height);
            let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
            let now = *open == tab;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, now, word));
            let v = ui.visuals();
            if resp.hovered() && !now {
                let fill = v.widgets.hovered.weak_bg_fill;
                let r = rect.shrink2(egui::vec2(0.0, space::XS));
                ui.painter().rect_filled(r, crate::theme::radius::S, fill);
            }
            let ink = if now || resp.hovered() {
                v.strong_text_color()
            } else {
                v.weak_text_color()
            };
            let font = egui::TextStyle::Body.resolve(ui.style());
            let middle = egui::Align2::CENTER_CENTER;
            ui.painter().text(rect.center(), middle, word, font, ink);
            if now {
                let line = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + pad / 3.0, rect.bottom() - 2.0),
                    egui::pos2(rect.right() - pad / 3.0, rect.bottom()),
                );
                ui.painter().rect_filled(line, 1.0, accent);
            }
            if resp.clicked() {
                *open = tab;
            }
        }
    });
}

/// The tabs for the component gallery.
pub(crate) fn tabs_sample(ui: &mut Ui) {
    let accent = crate::theme::tokens(ui.ctx()).selection_bg;
    tabs(ui, accent, &mut ExportTab::Export);
}

/// The word beside what is read from the program on hand, while a newer one is worked out.
fn older(tp: &Toolpaths) -> Option<&'static str> {
    crate::notices::outdated(tp).filter(|_| tp.gen_stale())
}

/// Why there is no program, and what to do about it.
fn no_program(ui: &mut Ui, tp: &Toolpaths) {
    match &tp.state.gen_error {
        Some(e) => {
            crate::msg::line(ui, Level::Error, e);
        }
        None if tp.state.output.is_some() && !tp.gen_stale() => {
            ui.weak(tr("Nothing is cut from this sheet."));
        }
        None => {
            let why = patiocnc_core::why::toolpath(false, tp.gen_stale(), None);
            ui.add(
                egui::Label::new(egui::RichText::new(why.map(tr).unwrap_or_default()).weak())
                    .wrap(),
            );
        }
    }
}

/// The title of a part that folds, with the word that says it is of an older program (`older`, told whether the part is open). True
/// when it is open.
fn part(
    ui: &mut Ui,
    key: &str,
    title: &str,
    older: impl FnOnce(bool) -> Option<&'static str>,
) -> bool {
    ui.add_space(space::S);
    ui.horizontal(|ui| {
        let open = crate::widgets::sidebar_header(ui, key, title);
        if let Some(word) = older(open) {
            ui.add(egui::Label::new(egui::RichText::new(word).weak()).truncate());
        }
        open
    })
    .inner
}

fn summary(
    ui: &mut Ui,
    doc: &mut Document,
    tp: &mut Toolpaths,
    chrome: &mut Chrome,
    facts: &Facts,
) -> Option<Ask> {
    let out = tp.state.of_sheet(facts.sheet).map(|p| p.output.clone());
    let old = older(tp);
    let mut edited = false;
    let sheet = ui.spacing().interact_size.y + 2.0 * space::M;
    let room = (ui.available_height() - sheet).max(90.0);
    egui::ScrollArea::vertical()
        .id_salt("job_summary")
        .max_height(room)
        .auto_shrink([false, false])
        .show_following(ui, |ui| {
            if counts(ui, tp, &facts.drawn) {
                chrome.open_checks();
            }
            let any = tp.state.output.is_some();
            if any && !facts.sheets.is_empty() && part(ui, "all_sheets", tr("All sheets"), |_| old)
            {
                all_sheets(ui, facts, old.is_some());
            }
            if any {
                let ctx = ui.ctx().clone();
                let mut word = None;
                let open = part(ui, "summary", tr("What this will do"), |open| {
                    let read = !open || out.is_none() || tp.read_summary(&ctx, facts.sheet);
                    let behind = !read && tp.summary_lines(facts.sheet).is_some();
                    word = old.or(behind.then(|| tr("Reading the program…")));
                    word
                });
                if open {
                    facts.sheet_name(ui);
                    match out {
                        Some(_) => what_it_does(ui, tp.summary_lines(facts.sheet), word.is_some()),
                        None => no_program(ui, tp),
                    }
                }
            }
            if part(ui, "output", tr("Output"), |_| None) {
                edited = output(ui, doc, &mut chrome.export_split, facts.can_split);
            }
            // what the generator chose or skipped, without what the Checks say
            let said = tp.state.checks.findings();
            let notes = patiocnc_core::checks::job::news(out.iter().map(|o| &**o), said);
            if !notes.is_empty() && part(ui, "toolpath_notes", tr("Notes on the toolpath"), |_| old)
            {
                for n in notes {
                    if old.is_some() {
                        let text = crate::widgets::localize(ui, &n.text);
                        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
                    } else {
                        crate::msg::line(ui, Level::Info, &n.text);
                    }
                }
            }
        });
    ui.add_space(space::M);
    let sheet = setup_sheet(ui, facts);
    edited
        .then_some(Ask::Edited)
        .or(sheet.then_some(Ask::SetupSheet))
}

/// The counts of the Checks. While they are not known their place is kept, so that nothing below moves. True on a click.
fn counts(ui: &mut Ui, tp: &Toolpaths, drawn: &crate::checkui::Drawn) -> bool {
    let id = ui.scope_id().with("counts_height");
    let known = crate::checkui::unavailable(tp).is_none();
    let line = ui.scope(|ui| {
        if !known {
            ui.set_min_height(ui.data(|d| d.get_temp(id)).unwrap_or(0.0));
        }
        crate::checkui::counts::line(ui, tp, drawn)
    });
    if known {
        ui.data_mut(|d| d.insert_temp(id, line.response.rect.height()));
    }
    line.inner
}

/// How long the program of each sheet takes, and all of them together. The active one is marked.
fn all_sheets(ui: &mut Ui, facts: &Facts, old: bool) {
    let total: f64 = facts.sheets.iter().filter_map(|s| s.time).sum();
    let mut row = |name: &str, time: Option<f64>, strong: bool| {
        ui.horizontal(|ui| {
            let look = |t: egui::RichText| match (old, strong) {
                (true, _) => t.weak(),
                (_, true) => t.strong(),
                _ => t,
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match time {
                    Some(t) => ui.label(look(egui::RichText::new(crate::app::fmt_time(t)))),
                    None => ui.weak(tr("nothing is cut")),
                };
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(look(egui::RichText::new(name))).truncate())
                        .on_hover_text(name);
                });
            });
        });
    };
    for s in &facts.sheets {
        row(&s.name, s.time, s.id == facts.sheet);
    }
    row(tr("Total"), Some(total), true);
}

/// What the program does, from start to end. The lines of a program before it stay, as `old`, until its own are read.
fn what_it_does(ui: &mut Ui, rows: Option<&[patiocnc_core::summary::Row]>, old: bool) {
    let Some(rows) = rows else {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new());
            ui.weak(tr("Reading the program…"));
        });
        return;
    };
    let (weak, warn) = (
        ui.visuals().weak_text_color(),
        crate::theme::status(ui.visuals().dark_mode).attention,
    );
    // a long label wraps between its words, so that the text beside it keeps most of the panel
    let widest =
        |words: &mut dyn Iterator<Item = &str>| words.map(|s| tw(ui, s)).fold(0.0, f32::max);
    let label_w = widest(&mut rows.iter().map(|r| r.label))
        .min(ui.available_width() * 0.3)
        .max(widest(&mut rows.iter().flat_map(|r| r.label.split(' '))));
    ui.spacing_mut().item_spacing.y = space::XS;
    for r in rows {
        // the label stays level with the first line of a text that wraps
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::M;
            let right = egui::Layout::top_down(egui::Align::Max);
            ui.allocate_ui_with_layout(egui::vec2(label_w, 0.0), right, |ui| {
                ui.set_width(label_w);
                let label = egui::Label::new(egui::RichText::new(r.label).weak());
                ui.add(label.halign(egui::Align::Max).wrap());
            });
            let text = egui::RichText::new(&r.text);
            ui.add(
                egui::Label::new(match (old, r.warn) {
                    (true, _) => text.color(weak),
                    (_, true) => text.color(warn),
                    _ => text,
                })
                .wrap(),
            );
        });
    }
}

/// The settings of the files, which the export review starts from. True when the project was changed.
fn output(ui: &mut Ui, doc: &mut Document, export_split: &mut Split, can_split: bool) -> bool {
    let d = doc.data();
    let numbered = if d.numbered() {
        tr(", numbered lines")
    } else {
        ""
    };
    let text = tr_f("Output for {dialect}{numbered}. Dialect, units, line numbers and safe Z are set per machine (File → Machines).", &[("dialect", &d.post_name()), ("numbered", &numbered)]);
    // a controller with one fixed system (Marlin) has nothing to choose
    let systems = d.wcs_count();
    let wcs: Vec<(&str, &str)> = patiocnc_core::model::WCS
        .iter()
        .take(systems)
        .map(|name| (*name, *name))
        .collect();
    let mut system = d.wcs_name().to_owned();
    let splits = crate::exportui::OPTIONS.map(|(mode, label, _)| (mode.id(), label));
    let mut split = export_split.id().to_owned();
    let about = crate::exportui::OPTIONS
        .iter()
        .find(|(mode, _, _)| mode == export_split)
        .map_or("", |(_, _, about)| tr(about));
    let mut rows = Section::new("job_output");
    if systems > 1 {
        rows = rows
            .custom(
                "wcs",
                tr("Work coordinates"),
                combo_width(ui, &wcs),
                |ui, w| combo(ui, "wcs_pick", w, &mut system, &wcs),
            )
            .tip(tr(crate::exportui::WCS_TIP));
    }
    if can_split {
        rows = rows
            .custom(
                "split",
                tr("Split into"),
                combo_width(ui, &splits),
                |ui, w| combo(ui, "split_pick", w, &mut split, &splits),
            )
            .narrows()
            .tip(about);
    }
    let changed = rows.show(ui);
    let (wcs_changed, split_changed) = (changed.changed("wcs"), changed.changed("split"));
    ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
    if split_changed {
        *export_split = Split::from_id(&split);
    }
    let system = wcs.iter().position(|(name, _)| *name == system);
    system
        .filter(|_| wcs_changed)
        .is_some_and(|i| patiocnc_core::commands::set_job_wcs(doc, i as u8).is_ok_and(|o| o.value))
}

/// True when it is asked for.
fn setup_sheet(ui: &mut Ui, facts: &Facts) -> bool {
    if facts.sheet_pending {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr("Preparing setup sheet…"));
        });
        return false;
    }
    let a = actions::action(ActionId::SetupSheet);
    let why = facts.no_sheet.as_deref();
    ui.add_enabled(why.is_none(), egui::Button::new(tr(a.label)))
        .on_disabled_hover_text(why.unwrap_or_default())
        .clicked()
}

fn gcode(ui: &mut Ui, tp: &mut Toolpaths, chrome: &mut Chrome, facts: &Facts) {
    let out = tp.state.of_sheet(facts.sheet).map(|p| p.output.clone());
    if tp.state.output.is_some() {
        facts.sheet_name(ui);
    }
    let Some(o) = out else {
        return no_program(ui, tp);
    };
    let old = older(tp);
    ui.horizontal(|ui| {
        ui.strong(tr_f("G-code ({n} lines)", &[("n", &o.lines.len())]));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let why = patiocnc_core::why::toolpath(true, tp.gen_stale(), None);
            let tip = if tp.state.others.is_empty() {
                tr("Copy the G-code to the clipboard")
            } else {
                tr("Copy the G-code shown to the clipboard")
            };
            let copy = ui
                .add_enabled(why.is_none(), egui::Button::new(tr("Copy")))
                .on_hover_text(tip)
                .on_disabled_hover_text(why.map(tr).unwrap_or_default());
            if copy.clicked() {
                ui.ctx().copy_text(o.gcode());
                match crate::checkui::counts::copied(tp, &facts.drawn) {
                    (Level::Info, said) => chrome.note = Some(said),
                    (level, said) => chrome.say(level, said),
                }
            }
            if let Some(word) = old {
                ui.add(egui::Label::new(egui::RichText::new(word).weak()).truncate());
            }
        });
    });
    ui.add_space(space::XS);
    // the lines of the event the 3D preview is at are highlighted (the source map links them, `gcodelink`); a click on a line takes the
    // preview there
    let now = chrome.v3.gcode_lines(tp, facts.sheet);
    let first = now.as_ref().map(|r| r.start);
    let moved = first != tp.state.gcode_seen;
    tp.state.gcode_seen = first;
    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
    let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
    if let Some(line) = first.filter(|_| moved) {
        let step = row_h + ui.spacing().item_spacing.y;
        area = area.vertical_scroll_offset((line as f32 * step - 100.0).max(0.0));
    }
    let v = ui.visuals();
    let (here, hover) = (v.selection.bg_fill, v.widgets.hovered.weak_bg_fill);
    let on_here = crate::theme::tokens(ui.ctx()).text_on_accent;
    // the lines of an older program lead nowhere: its places are gone with the next one. They are for the mouse: of thousands Tab
    // would stop at each, which has no name to say
    let (ink, sense) = match old {
        Some(_) => (v.weak_text_color(), egui::Sense::hover()),
        None => (v.text_color(), egui::Sense::CLICK),
    };
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let mut clicked = None;
    area.show_rows(ui, row_h, o.lines.len(), |ui, range| {
        for i in range {
            let at = now.as_ref().is_some_and(|lines| lines.contains(&i));
            let ink = if at { on_here } else { ink };
            let p = ui.painter();
            let g = p.layout_no_wrap(o.lines[i].clone(), font.clone(), ink);
            let w = g.size().x.max(ui.available_width());
            let (r, resp) = ui.allocate_exact_size(egui::vec2(w, row_h), sense);
            let fill = if at {
                Some(here)
            } else {
                (old.is_none() && resp.hovered()).then_some(hover)
            };
            if let Some(fill) = fill {
                ui.painter().rect_filled(r, crate::theme::radius::S, fill);
            }
            ui.painter().galley(r.min, g, ink);
            if old.is_none()
                && resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                clicked = Some(i);
            }
        }
    });
    if let Some(i) = clicked {
        chrome.v3.goto_line = Some(i);
        chrome.show_in_3d();
    }
}
