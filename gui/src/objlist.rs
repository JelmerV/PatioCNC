//! The *Layers* and *Objects* sections of the left panel. Layers say how the drawing is organised and what is seen; objects are what is
//! drawn: groups in groups, texts, features and shapes, as a tree.
//!
//! - A click on a layer selects what is on it ([`layers`]); a click on an object selects it, Ctrl and Shift as in any list.
//! - Dragging objects onto a group puts them in it, out of their group takes them out, onto a layer moves them there.
//! - A search opens the groups it finds something in; clearing it brings back what was open.
//! - Large drawings stay fast: the rows are worked out once per edit ([`objects::ObjectIndex`]), the lines once per change of what is
//!   open or searched, and only those in view are drawn.
mod layers;
pub use layers::layer_operations;
mod rows;
#[cfg(test)]
mod tests;

use crate::icons::{row_toggle_button, Icon};
use eframe::egui::{self, Color32, Pos2, Rect, Ui, Vec2};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::model::ProjectData;
use patiocnc_core::objects::{self, Drop, ObjectIndex, Tree};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use std::collections::HashSet;
use std::sync::Arc;

const ROW_H: f32 = 25.0;

fn query_id() -> egui::Id {
    egui::Id::unique("objects_query")
}
fn open_id() -> egui::Id {
    egui::Id::unique("objects_open_groups")
}
fn rename_id() -> egui::Id {
    egui::Id::unique("objects_rename_target")
}
fn index_id() -> egui::Id {
    egui::Id::unique("objects_index")
}
fn memo_id() -> egui::Id {
    egui::Id::unique("objects_tree_memo")
}
fn anchor_id() -> egui::Id {
    egui::Id::unique("objects_sel_anchor")
}
fn reveal_id() -> egui::Id {
    egui::Id::unique("objects_reveal")
}
fn drag_id() -> egui::Id {
    egui::Id::unique("objects_layer_drag")
}

/// Whether something is dragged in the lists: Esc then ends that drag and nothing else.
pub fn dragging(ctx: &egui::Context) -> bool {
    ctx.data(|x| x.get_temp::<DragPayload>(drag_id()).is_some())
        && ctx.input(|i| i.pointer.any_down())
}

/// What the lists ask of the app itself: commands that say why when they are refused, or that open something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    Group,
    Ungroup,
    /// Open this placed group in the group editor.
    Edit(ObjectId),
    IntoGroup(Vec<ObjectId>, ObjectId),
    OutOfGroup(Vec<ObjectId>),
    Move(Vec<ObjectId>, LayerId),
    AddOperation(LayerId, OpKind),
    DeleteLayer(LayerId),
    /// A control was tried that is greyed out, for this reason.
    Blocked(&'static str),
}

/// The groups that are open, by [`objects::Line::key`].
#[derive(Clone, Default)]
struct Open {
    ver: u64,
    set: HashSet<u64>,
}

struct Memo {
    edit_ver: u64,
    query: String,
    open_ver: u64,
    tree: Tree,
}

/// What is being renamed, on the line with this key, and the text so far (`None`: not drawn yet).
#[derive(Clone)]
enum RenameTarget {
    Layer(LayerId, String),
    /// The group itself, in all its copies.
    Group(u64, ObjectId, String),
    Object(u64, Option<String>),
}

#[derive(Clone)]
struct DragPayload {
    ids: Vec<ObjectId>,
    label: String,
    /// The definition the objects are in.
    scope: Option<ObjectId>,
    /// The layer they are all on.
    layer: Option<LayerId>,
}

/// Where a drop would go now; a group with its name.
#[derive(Clone)]
enum Target {
    Layer(LayerId),
    Place(Drop, String),
}

/// Sets the search query programmatically (used by screenshot scenes and tests).
pub fn set_query(ctx: &egui::Context, query: String) {
    ctx.data_mut(|d| {
        if query.is_empty() {
            d.remove::<String>(query_id());
        } else {
            d.insert_temp(query_id(), query);
        }
    });
}

/// Asks the list to start renaming the row of this shape or group (`Rename…` in the selection menu), and to show it.
pub fn start_rename(ctx: &egui::Context, id: ObjectId) {
    ctx.data_mut(|d| d.insert_temp(reveal_id(), id));
    crate::widgets::unfold_section(ctx, "objects");
}

pub(crate) fn object_index(ui: &Ui, d: &ProjectData, edit_ver: u64) -> Arc<ObjectIndex> {
    if let Some((version, index)) = ui.data(|x| x.get_temp::<(u64, Arc<ObjectIndex>)>(index_id())) {
        if version == edit_ver {
            return index;
        }
    }
    let index = Arc::new(ObjectIndex::new(d));
    ui.data_mut(|x| x.insert_temp(index_id(), (edit_ver, Arc::clone(&index))));
    index
}

fn invalidate_index(ui: &Ui) {
    ui.data_mut(|x| {
        x.remove::<(u64, Arc<ObjectIndex>)>(index_id());
        x.remove::<Arc<Memo>>(memo_id());
    });
}

fn tree_memo(ui: &Ui, index: &ObjectIndex, edit_ver: u64, query: &str, open: &Open) -> Arc<Memo> {
    let known: Option<Arc<Memo>> = ui.data(|x| x.get_temp(memo_id()));
    let current =
        |m: &Arc<Memo>| m.edit_ver == edit_ver && m.query == query && m.open_ver == open.ver;
    known.filter(current).unwrap_or_else(|| {
        let memo = Arc::new(Memo {
            edit_ver,
            query: query.to_string(),
            open_ver: open.ver,
            tree: index.tree(query, &open.set),
        });
        ui.data_mut(|x| x.insert_temp(memo_id(), Arc::clone(&memo)));
        memo
    })
}

/// The two lists while they are drawn.
struct List<'a> {
    d: &'a ProjectData,
    index: &'a ObjectIndex,
    tree: &'a Tree,
    sel: &'a mut Selection,
    out: &'a mut Vec<Intent>,
    searching: bool,
    open: HashSet<u64>,
    open_changed: bool,
    rename: Option<RenameTarget>,
    action: Option<PanelAction>,
    pointer: Option<Pos2>,
    drag: Option<DragPayload>,
    target: Option<Target>,
    /// The row under the pointer, into `index.rows`.
    hovered: Option<usize>,
    anchor: Option<u64>,
}

/// The Layers and Objects sections. Edits are asked for in `out` (the lists draw from `d` as it is); clicks update `sel`.
pub fn section(
    ui: &mut Ui,
    d: &ProjectData,
    sel: &mut Selection,
    edit_ver: u64,
    out: &mut Vec<Intent>,
) -> Option<PanelAction> {
    let asked = out.len();
    ui.separator();
    let index = object_index(ui, d, edit_ver);
    let mut query: String = ui.data(|x| x.get_temp(query_id())).unwrap_or_default();
    let mut open: Open = ui.data(|x| x.get_temp(open_id())).unwrap_or_default();
    let mut rename: Option<RenameTarget> = ui.data(|x| x.get_temp(rename_id()));
    let reveal: Option<ObjectId> = ui.data_mut(|x| x.remove_temp(reveal_id()));
    let mut reveal_key = None;
    if let Some(mut path) = reveal.and_then(|id| index.path(id)) {
        let key = path.pop().unwrap_or_default();
        if !path.iter().all(|k| open.set.contains(k)) {
            open.set.extend(path);
            open.ver += 1;
            ui.data_mut(|x| x.insert_temp(open_id(), open.clone()));
        }
        let shown = index.tree(&query, &open.set);
        if !query.is_empty() && !shown.lines.iter().any(|l| l.key == key) {
            query.clear();
        }
        rename = Some(RenameTarget::Object(key, None));
        reveal_key = Some(key);
    }

    let mut drag: Option<DragPayload> = ui.data(|x| x.get_temp(drag_id()));
    if drag.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        drag = None;
        ui.data_mut(|x| x.remove::<DragPayload>(drag_id()));
    }
    let nothing = Tree::default();
    let mut list = List {
        d,
        index: &index,
        tree: &nothing,
        sel,
        out,
        searching: false,
        open: std::mem::take(&mut open.set),
        open_changed: false,
        rename,
        action: None,
        pointer: ui.input(|i| i.pointer.interact_pos()),
        drag,
        target: None,
        hovered: None,
        anchor: ui.data(|x| x.get_temp(anchor_id())),
    };
    list.layers(ui);
    ui.add_space(4.0);

    let title = match index.object_count {
        0 => tr("Objects").to_string(),
        n => tr_f("Objects ({n})", &[("n", &n)]),
    };
    let memo;
    if crate::widgets::sidebar_header(ui, "objects", &title) {
        let search = list.search(ui, &mut query);
        open.set = std::mem::take(&mut list.open);
        memo = tree_memo(ui, &index, edit_ver, &query, &open);
        list.open = std::mem::take(&mut open.set);
        list.tree = &memo.tree;
        list.searching = !query.trim().is_empty();
        // Enter in the search box selects every visible match
        if search && list.searching {
            *list.sel = memo.tree.found.clone();
        }
        let extras = list.extras(&query);
        if memo.tree.lines.is_empty() && extras.is_empty() {
            ui.add_space(2.0);
            let text = match list.searching {
                true => tr("No object matches the search."),
                false => tr("Nothing is drawn yet."),
            };
            crate::theme::components::empty_state(ui, text);
        } else {
            list.objects(ui, &extras, reveal_key);
        }
        list.notices(ui);
    }
    ui.data_mut(|x| x.insert_temp(query_id(), query));
    list.finish_drag(ui);

    let List {
        out,
        open: set,
        open_changed,
        rename,
        action,
        hovered,
        anchor,
        ..
    } = list;
    ui.data_mut(|x| {
        match rename {
            Some(r) => {
                x.insert_temp(rename_id(), r);
            }
            None => x.remove::<RenameTarget>(rename_id()),
        }
        if let Some(a) = anchor {
            x.insert_temp(anchor_id(), a);
        }
        if open_changed {
            let ver = open.ver + 1;
            x.insert_temp(open_id(), Open { ver, set });
        }
    });
    let under = hovered.map(|k| index.rows[k].shapes.iter().copied().collect());
    crate::hoverlink::loops(
        ui.ctx(),
        patiocnc_core::ids::positions(d, &under.unwrap_or_default()),
    );
    if out.len() != asked {
        invalidate_index(ui);
    }
    action
}

impl List<'_> {
    /// The search box. True when Enter was pressed in it.
    fn search(&mut self, ui: &mut Ui, query: &mut String) -> bool {
        if self.index.object_count == 0 && query.is_empty() {
            return false;
        }
        let r = ui
            .horizontal(|ui| {
                let clear = if query.is_empty() { 0.0 } else { 26.0 };
                let w = (ui.available_width() - clear).max(60.0);
                let r = crate::theme::components::field(
                    ui,
                    egui::TextEdit::singleline(query)
                        .hint_text(tr("Find by name, kind, operation or layer"))
                        .desired_width(w),
                );
                if clear > 0.0
                    && row_toggle_button(ui, Icon::Close, false, false, tr("Clear search"))
                        .clicked()
                {
                    query.clear();
                }
                r
            })
            .inner;
        r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    }

    /// What is said below the list while something is hidden.
    fn notices(&mut self, ui: &mut Ui) {
        let hidden = self.index.hidden_objects;
        if hidden > 0 {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.weak(tr_n(
                    hidden as u64,
                    "{n} hidden object",
                    "{n} hidden objects",
                ));
                let tip = tr(
                    "Show every object that is hidden, in groups too (hidden layers stay hidden)",
                );
                if ui.small_button(tr("Show all")).on_hover_text(tip).clicked() {
                    self.out
                        .push(Intent::Hidden(objects::everything(self.d), false));
                }
            });
        }
        if hidden > 0 || self.index.any_layer_hidden {
            let text =
                tr("Hidden layers and objects are still cut by the operations that use them.");
            ui.add(egui::Label::new(egui::RichText::new(text).weak().small()).wrap());
        }
    }

    /// Says beside the pointer what a drop does here, and does it when the button goes up.
    fn finish_drag(&mut self, ui: &Ui) {
        let Some(drag) = self.drag.take() else { return };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(p) = self.pointer {
            let what = ("what", &drag.label as &dyn std::fmt::Display);
            let text = match &self.target {
                Some(Target::Layer(id)) => {
                    let layer = self.index.layer_names.get(id).cloned().unwrap_or_default();
                    tr_f("Move {what} → {layer}", &[what, ("layer", &layer)])
                }
                Some(Target::Place(Drop::Into(_), group)) => {
                    tr_f("Put {what} into {group}", &[what, ("group", group)])
                }
                Some(Target::Place(Drop::Out, _)) => tr_f("Take {what} out of its group", &[what]),
                None => tr_f("Move {what}", &[what]),
            };
            egui::Area::new(egui::Id::unique("objects_drag_pill"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .fixed_pos(p + Vec2::new(14.0, 12.0))
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| ui.label(text));
                });
        }
        let (released, down) = ui.input(|i| (i.pointer.any_released(), i.pointer.any_down()));
        if released {
            self.action = match self.target.take() {
                Some(Target::Layer(id)) => {
                    Some(PanelAction::Move(objects::shapes_in(self.d, &drag.ids), id))
                }
                Some(Target::Place(Drop::Into(group), _)) => {
                    Some(PanelAction::IntoGroup(drag.ids, group))
                }
                Some(Target::Place(Drop::Out, _)) => Some(PanelAction::OutOfGroup(drag.ids)),
                None => self.action.take(),
            };
        }
        if released || !down {
            ui.data_mut(|x| x.remove::<DragPayload>(drag_id()));
        }
    }
}

/// The colour of a row's icon.
fn icon_col(ui: &Ui, dimmed: bool, selected: bool) -> Color32 {
    let v = ui.visuals();
    if dimmed {
        v.weak_text_color().gamma_multiply(0.55)
    } else if selected {
        v.text_color().gamma_multiply(0.85)
    } else {
        v.weak_text_color()
    }
}

/// One line of text in `rect`: the name (its text, colour, and whether it is only a kind and a number), then smaller what more there is
/// to say.
fn text_line(ui: &Ui, rect: Rect, name: (&str, Color32, bool), detail: (&str, Color32)) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat {
        font_id: font.clone(),
        color: name.1,
        italics: name.2,
        ..Default::default()
    };
    job.append(name.0, 0.0, format);
    if !detail.0.is_empty() {
        let format = egui::TextFormat {
            font_id: egui::FontId::new(font.size * 0.85, font.family),
            color: detail.1,
            ..Default::default()
        };
        job.append(&format!("  {}", detail.0), 0.0, format);
    }
    job.wrap = egui::text::TextWrapping {
        max_width: line_w(rect),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.painter().layout_job(job);
    let at = Pos2::new(rect.left() + 3.0, rect.center().y - galley.size().y / 2.0);
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .galley(at, galley, name.1);
}

/// How wide the text of a row can be.
fn line_w(rect: Rect) -> f32 {
    (rect.width() - 6.0).max(20.0)
}

/// The number at the end of `label` with what `copy` writes before one (" #3", " n.º 3"), or the digits alone, or nothing.
fn number_in(label: &str, copy: impl Fn(&str) -> String) -> &str {
    let head = label.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &label[head.len()..];
    let copy = copy(number);
    match label.strip_suffix(copy.as_str()) {
        Some(name) if !number.is_empty() => &label[name.len()..],
        _ => number,
    }
}

/// `label` as it fits a row: its number at the end, by which linked copies differ, stays, and the name before it is cut. False when
/// the row has no room for a detail after it (`detail`: there is one).
fn label_in(ui: &Ui, rect: Rect, label: &str, detail: bool) -> (String, bool) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = |t: &str| {
        let galley = (ui.painter()).layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE);
        galley.size().x
    };
    let room = line_w(rect);
    if w(label) <= room {
        return (label.into(), !detail || w(&format!("{label}  …")) <= room);
    }
    let copy = |n: &str| patiocnc_core::i18n::tr_f("{part} #{n}", &[("part", &""), ("n", &n)]);
    let tail = number_in(label, copy);
    let mut name = label[..label.len() - tail.len()].to_string();
    while name.pop().is_some() {
        let short = format!("{}…{tail}", name.trim_end());
        if w(&short) <= room {
            return (short, false);
        }
    }
    (label.into(), false)
}

/// The field of a row being renamed. True when the name is entered, false when it is given up.
fn name_field(ui: &mut Ui, name: &mut String, hint: &str, w: f32) -> Option<bool> {
    let edit = egui::TextEdit::singleline(name)
        .hint_text(hint)
        .desired_width(w);
    let r = crate::theme::components::field(ui, edit);
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    let (escape, away) = ui.input(|i| {
        let at = i.pointer.interact_pos();
        let away = i.pointer.any_pressed() && at.is_some_and(|p| !r.rect.contains(p));
        (i.key_pressed(egui::Key::Escape), away)
    });
    if escape {
        Some(false)
    } else {
        (r.lost_focus() || away).then_some(true)
    }
}

fn rename_after(rename: &mut Option<RenameTarget>, done: Option<bool>) {
    if done.is_some() {
        *rename = None;
    }
}

/// Whether Ctrl (or Cmd) and Shift were down for the click of this frame.
fn click_keys(ui: &Ui) -> (bool, bool) {
    ui.input(|i| {
        let from_event = i.events.iter().find_map(|e| match e {
            egui::Event::PointerButton { modifiers, .. } => Some(*modifiers),
            _ => None,
        });
        let m = from_event.unwrap_or(i.modifiers);
        (m.ctrl || m.command, m.shift)
    })
}
