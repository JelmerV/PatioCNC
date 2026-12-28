//! Side panels, toolbar and status bar.
use crate::app::actions::{self, ActionId};
use crate::app::{Action, App, ExportTab, Level, Step};
use crate::csd::ShowFollowing;
use crate::icons::{icon_text_button, paint_icon, small_icon_button, Icon};
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::ids::OperationId;
mod bottom;
mod dialogs;
mod flutecard;
mod menu;
pub mod opstate;
mod project;
pub(crate) use project::folded_operations;
pub use project::show_setting;
pub mod status;
mod stock;
mod summary;
#[cfg(test)]
mod tests;
pub use self::bottom::*;
pub use self::dialogs::*;
pub use self::menu::*;
pub use self::project::*;
pub use self::status::status_bar;
use self::stock::*;
pub use self::stock::{name_sheet, show_clamp};
pub(crate) use self::summary::tabs_sample as summary_tabs_sample;

/// User names are project metadata; operation types still determine machining behavior.
pub fn operation_name(op: &patiocnc_core::model::Operation) -> String {
    patiocnc_core::objects::operation_name(op)
}

/// The default font has no ″ glyph; show a plain quote instead.
pub(super) fn clean(s: &str) -> String {
    s.replace('″', "\"")
}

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
/// The same two choices for the sheet of a plug, with a shorter first name so that the box is no wider than the fields above it.
pub(super) const SHEET_ZMODES: &[(&str, &str)] = &[("top", n_("Top")), ("h", n_("Bottom"))];
pub(super) const ZMODES: &[(&str, &str)] = &[("top", n_("Stock top")), ("h", n_("Stock bottom"))];

/// Where X0 Y0 is: a corner of the stock or its centre.
pub(crate) fn xy_zero_label(st: &patiocnc_core::model::Stock) -> String {
    use patiocnc_core::modes::XyZero;
    let key = match st.xy_zero() {
        XyZero::LowerLeft => "ll",
        XyZero::LowerRight => "lr",
        XyZero::UpperLeft => "ul",
        XyZero::UpperRight => "ur",
        XyZero::Center => "c",
    };
    label_of(ZEROS, key)
}

/// Where Z0 is, in a few words: the stock's top or bottom, or its height above the bottom.
pub(crate) fn z_zero_label(ui: &Ui, st: &patiocnc_core::model::Stock) -> String {
    use patiocnc_core::modes::ZZero;
    match st.z_zero() {
        ZZero::Top => tr("Stock top").to_owned(),
        ZZero::Height if st.zh == 0.0 => tr("Stock bottom").to_owned(),
        ZZero::Height => crate::widgets::fmt_len(ui, st.zh),
    }
}

pub fn label_of(opts: &[(&str, &str)], v: &str) -> String {
    opts.iter()
        .find(|(k, _)| *k == v)
        .map(|(_, l)| patiocnc_core::i18n::tr_dyn(l))
        .unwrap_or_else(|| v.to_string())
}

pub(super) fn tool_pd_of(tools: &[patiocnc_core::model::Tool], id: &str) -> Option<f64> {
    tools.iter().find(|t| t.id == id).map(|t| t.pd)
}

pub fn right_panel(ui: &mut Ui, app: &mut App) {
    if app.inspect_project(ui) {
        return;
    }
    let facts = summary::Facts {
        drawn: app.drawing_checks(),
        can_split: crate::exportui::can_split(ui.ctx(), app),
        sheet_pending: app.setup_sheet_pending(),
        no_sheet: (actions::action(ActionId::SetupSheet).why)(app),
        sheet: app.active_sheet(),
        sheets: sheet_lines(&app.doc, &mut app.tp),
    };
    match summary::show(ui, &mut app.doc, &mut app.tp, &mut app.ui, &facts) {
        Some(summary::Ask::Edited) => app.after_doc_edit(),
        Some(summary::Ask::SetupSheet) => app.run_action(ui.ctx(), ActionId::SetupSheet),
        None => {}
    }
}

/// The sheets with the time of each, when there are several.
fn sheet_lines(
    doc: &crate::app::Document,
    tp: &mut crate::app::Toolpaths,
) -> Vec<summary::SheetLine> {
    let d = doc.data();
    if !patiocnc_core::sheets::several(d) {
        return vec![];
    }
    let n = d.ops.len();
    let sheets = patiocnc_core::sheets::all(d).into_iter().enumerate();
    let sheets: Vec<_> = sheets
        .map(|(k, s)| (s.id, patiocnc_core::sheets::numbered(d, k)))
        .collect();
    let mut lines = Vec::with_capacity(sheets.len());
    for (id, name) in sheets {
        let time = tp.sheet_timing(n, id).map(|t| t.total());
        lines.push(summary::SheetLine { id, name, time });
    }
    lines
}

/// The Notes tab: the project's own notes (always editable, saved with the project). What the toolpath generator
/// has to say is in the Summary tab, under "Notes on the toolpath".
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

/// Dismissible message over the top of the view (import warnings, save errors...). Wraps at any width.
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
