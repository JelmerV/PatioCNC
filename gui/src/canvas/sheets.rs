//! The sheets on the drawing, when there are several: the label above each, its menu, and what lies beside them all.
use super::View;
use crate::app::actions::ActionId;
use crate::app::App;
use eframe::egui::{self, Galley, Pos2, Rect, TextStyle, Ui};
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::sheets;
use std::sync::Arc;

/// Room between a label and its sheet.
const GAP: f32 = 4.0;

/// The label above a sheet: its number and name, and what it is made of when there is room.
pub(crate) struct Label {
    pub id: ObjectId,
    /// Where a click counts as one on the label. The name starts at its corner.
    pub rect: Rect,
    pub name: Arc<Galley>,
    pub detail: Option<(Pos2, Arc<Galley>)>,
}

/// The labels in view. None for a sheet that is too narrow on the screen for even its number.
pub(super) fn labels(ui: &Ui, app: &App, view: &View, area: Rect) -> Arc<Vec<Label>> {
    let d = app.doc.data();
    if !sheets::several(d) {
        return Arc::default();
    }
    let lay = |text: String, style: TextStyle| {
        let font = style.resolve(ui.style());
        (ui.painter()).layout_no_wrap(text, font, egui::Color32::PLACEHOLDER)
    };
    let high = ui.text_style_height(&TextStyle::Button);
    let mut out = vec![];
    for (k, s) in sheets::all(d).iter().enumerate() {
        let [x0, _, x1, y1] = s.rect();
        let (left, right) = (view.w2s([x0, y1]), view.w2s([x1, y1]));
        let top = left - egui::vec2(0.0, high + GAP);
        let room = right.x - left.x;
        if !area.intersects(Rect::from_min_max(top, right)) {
            continue;
        }
        let number = lay((k + 1).to_string(), TextStyle::Button);
        if number.size().x > room {
            continue;
        }
        let whole = lay(sheets::listed(d, k), TextStyle::Button);
        // a name of which only a letter or two would be left is not shown
        let name = match whole.size().x <= room {
            true => whole,
            false if room < 3.0 * high => number,
            false => {
                let short = crate::widgets::elide_text(ui, &sheets::listed(d, k), room);
                lay(short, TextStyle::Button)
            }
        };
        let mut rect = Rect::from_min_size(top, egui::vec2(name.size().x, high));
        let mut about = crate::panels::board(ui, s.stock);
        if s.stock.nest_lock {
            about = format!("{about} · {}", tr("locked for nesting"));
        }
        let detail = lay(about, TextStyle::Small);
        let at = rect.right_bottom() + egui::vec2(high * 0.7, -detail.size().y - 1.0);
        let detail = (at.x + detail.size().x <= right.x).then_some((at, detail));
        if let Some((at, g)) = &detail {
            rect.max.x = at.x + g.size().x;
        }
        out.push(Label {
            id: s.id,
            rect,
            name,
            detail,
        });
    }
    Arc::new(out)
}

/// The commands on the active sheet, for its label's menu and that of its row in the list.
pub(crate) fn menu_items(ui: &mut Ui, app: &mut App) {
    use ActionId as A;
    let mut done = false;
    for id in [A::RenameSheet, A::DuplicateSheet, A::ZoomToSheet] {
        done |= app.menu_item(ui, id);
    }
    ui.separator();
    for id in [A::NestSheet, A::LockSheetNesting] {
        done |= app.menu_item(ui, id);
    }
    ui.separator();
    done |= app.menu_item(ui, A::RemoveSheet);
    if done {
        ui.close();
    }
}

/// The menu a right-click on a label opened.
pub(super) fn menu(ctx: &egui::Context, app: &mut App) {
    let Some(at) = app.canvas.sheet_menu else {
        return;
    };
    let _surface = crate::usage::MenuSurface::enter(patiocnc_core::usage::Surface::RightClick);
    let mut open = sheets::several(app.doc.data());
    egui::Popup::new(
        egui::Id::unique("sheet_menu"),
        ctx.clone(),
        at,
        egui::LayerId::background(),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .style(egui::containers::menu::menu_style)
    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
    .open_bool(&mut open)
    .show(|ui| menu_items(ui, app));
    if !open {
        app.canvas.sheet_menu = None;
    }
}

/// *Move to sheet* in the right-click menu of the selection. True when it moved.
pub(super) fn move_to(ctx: &egui::Context, ui: &mut Ui, app: &mut App) -> bool {
    if let Some(why) = app.to_sheet_why() {
        app.blocked_entry(ui, tr("Move to sheet"), &why);
        return false;
    }
    let d = app.doc.data();
    let on = sheets::holding(d, app.doc.selection());
    let to: Vec<(ObjectId, String)> = (sheets::all(d).iter().enumerate())
        .filter(|(_, s)| on.first() != Some(&s.id))
        .map(|(k, s)| (s.id, sheets::listed(d, k)))
        .collect();
    let names: Vec<&str> = to.iter().map(|t| t.1.as_str()).collect();
    let chosen = super::palette::submenu(ctx, ui, "sheet", tr("Move to sheet"), &names);
    if let Some((id, _)) = chosen.and_then(|k| to.get(k)) {
        app.move_to_sheet(*id);
    }
    chosen.is_some()
}

/// What has an operation and lies on none of several sheets, the relief included.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Waiting {
    /// Round the parts, one box for those that lie together, mm.
    pub boxes: Vec<[f64; 4]>,
    /// How many shapes and groups there are, and one for the relief.
    pub objects: usize,
    /// It is the relief alone, which cannot be selected.
    relief_only: bool,
}

/// Parts nearer to each other than this lie together, mm.
const TOGETHER: f64 = 60.0;
/// With more boxes than this, one goes round everything.
const MAX_BOXES: usize = 40;

impl Waiting {
    pub fn of(d: &ProjectData) -> Self {
        let mut all: Vec<[f64; 4]> = sheets::waiting(d).into_iter().map(|(_, b)| b).collect();
        let relief = sheets::relief_beside(d);
        let relief_only = all.is_empty() && relief.is_some();
        all.extend(relief);
        let near = |a: &[f64; 4], b: &[f64; 4]| {
            let apart = |i: usize| (a[i] - b[i + 2]).max(b[i] - a[i + 2]);
            apart(0).max(apart(1)) < TOGETHER
        };
        let join = |a: [f64; 4], b: [f64; 4]| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        };
        let mut boxes: Vec<[f64; 4]> = vec![];
        for mut b in all.iter().copied() {
            // a box that grew can reach others
            while let Some(i) = boxes.iter().position(|o| near(o, &b)) {
                b = join(b, boxes.swap_remove(i));
            }
            boxes.push(b);
        }
        if boxes.len() > MAX_BOXES {
            boxes = boxes.into_iter().reduce(join).into_iter().collect();
        }
        Self {
            boxes,
            objects: all.len(),
            relief_only,
        }
    }

    pub fn text(&self) -> String {
        tr_n(
            self.objects as u64,
            "{n} object lies on no sheet: it is not cut",
            "{n} objects lie on no sheet: they are not cut",
        )
    }

    pub fn advice(&self) -> &'static str {
        match self.relief_only {
            true => tr("Drag it onto a sheet in Design"),
            false => tr("Drag them onto a sheet, or right-click > Move to sheet"),
        }
    }
}

#[cfg(test)]
mod tests;
