//! The unified Objects panel of the left sidebar: layers as expandable containers holding every shape,
//! placed text, and user group.
//!
//! - Layer headers show a subtle active-drawing-layer indicator (left accent bar + small pen icon) that
//!   is visually distinct from object selection (blue row fill).
//! - Double-click renames both layers and objects; right-click opens context menus; dragging an object
//!   (or multi-selection) onto any layer header or child row moves it in one undo step.
//! - Search auto-expands matching layers across the drawing and restores the previous collapse state
//!   when cleared.
//! - Large drawings stay fast via memoized flattened `objects::Tree` + `ScrollArea::show_rows`.
use crate::icons::{paint_icon, row_kind_icon, row_toggle_button, small_icon_button, Icon};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::LayerId;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::objects::{
    self, LayerRef, Row, RowKind, Tree, TreeItem, MIXED_LAYER_ID, PARTS_SECTION_ID,
};
use patiocnc_core::selection::{self, Selection};
use patiocnc_core::why;
use std::collections::HashSet;
use std::sync::Arc;

const ROW_H: f32 = 25.0;

fn query_id() -> egui::Id {
    egui::Id::unique("objects_query")
}
fn collapsed_id() -> egui::Id {
    egui::Id::unique("objects_collapsed_layers")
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

/// Actions requested from the Objects panel that require App-level handling (e.g. cross-layer group prompt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    Group,
    Ungroup,
    Move(Vec<ObjectId>, LayerId),
    DeleteLayer(LayerId),
}

#[derive(Clone)]
struct CollapsedState {
    ver: u64,
    set: HashSet<LayerId>,
}

#[derive(Clone)]
struct ObjTreeMemo {
    edit_ver: u64,
    query: String,
    collapsed_ver: u64,
    tree: Tree,
}

#[derive(Clone)]
enum RenameTarget {
    Layer(LayerId, String),
    Part(ObjectId, String),
    Object(ObjectId, Option<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowIdentity {
    Shape(ObjectId),
    Part(ObjectId),
}

impl RowIdentity {
    fn of(row: &Row) -> Self {
        match row.part {
            Some(part) => Self::Part(part),
            None => Self::Shape(row.shapes[0]),
        }
    }

    fn matches(self, row: &Row) -> bool {
        match self {
            Self::Part(id) => row.part == Some(id),
            Self::Shape(id) => row.part.is_none() && row.shapes.contains(&id),
        }
    }
}

fn object_item(tree: &Tree, matches: impl Fn(&Row) -> bool) -> Option<usize> {
    tree.items.iter().position(|item| match item {
        TreeItem::Object { row_index } => matches(&tree.rows[*row_index]),
        _ => false,
    })
}

/// Asks for a change to layer `id`: `f` edits the layer as this frame has asked for it so far, so two controls of one
/// row used in the same frame both count.
fn ask_layer(
    d: &ProjectData,
    out: &mut Vec<Intent>,
    id: LayerId,
    f: impl FnOnce(&mut patiocnc_core::model::Layer),
) {
    let asked = out.iter_mut().rev().find_map(|i| match i {
        Intent::Layer(l) if l.id == id => Some(l),
        _ => None,
    });
    if let Some(l) = asked {
        return f(l);
    }
    if let Some(mut layer) = d.all_layers().into_iter().find(|l| l.id == id) {
        f(&mut layer);
        out.push(Intent::Layer(layer));
    }
}

/// Asks for layer `id` to be hidden or shown; what hiding it hides leaves the selection.
fn set_layer_hidden(
    d: &ProjectData,
    sel: &mut Selection,
    out: &mut Vec<Intent>,
    id: LayerId,
    hidden: bool,
) {
    ask_layer(d, out, id, |l| l.hidden = hidden);
    if hidden {
        let on_layer: Vec<_> = d
            .loops
            .iter()
            .filter(|l| d.layer_of(l) == id)
            .map(|l| l.id)
            .collect();
        for member in selection::unit_of(d, &on_layer) {
            sel.remove(&member);
        }
    }
}

#[derive(Clone)]
struct DragPayload {
    shapes: Vec<ObjectId>,
    label: String,
    source_layer: Option<LayerId>,
}

/// Sets the search query programmatically (used by screenshot scenes and tests).
pub fn set_query(ctx: &egui::Context, query: String) {
    ctx.data_mut(|d| {
        if query.is_empty() {
            d.remove::<String>(query_id());
        } else {
            d.insert_temp(query_id(), query);
        }
        d.remove::<Arc<ObjTreeMemo>>(memo_id());
    });
}

/// Asks the Objects section to start renaming the row of this shape (`Rename…` in the selection menu).
pub fn start_rename(ctx: &egui::Context, shape: ObjectId) {
    ctx.data_mut(|d| {
        d.insert_temp(rename_id(), RenameTarget::Object(shape, None));
        d.insert_temp(reveal_id(), shape);
        d.remove::<Arc<ObjTreeMemo>>(memo_id());
    });
    let mut folded = crate::widgets::sidebar_collapsed(ctx);
    folded.retain(|s| s != "objects");
    crate::widgets::set_sidebar_collapsed(ctx, folded);
}

fn build_memo(
    index: &objects::ObjectIndex,
    edit_ver: u64,
    query: &str,
    collapsed: &CollapsedState,
) -> Arc<ObjTreeMemo> {
    Arc::new(ObjTreeMemo {
        edit_ver,
        query: query.to_string(),
        collapsed_ver: collapsed.ver,
        tree: index.tree(query, &collapsed.set),
    })
}

pub(crate) fn object_index(ui: &Ui, d: &ProjectData, edit_ver: u64) -> Arc<objects::ObjectIndex> {
    if let Some((version, index)) =
        ui.data(|x| x.get_temp::<(u64, Arc<objects::ObjectIndex>)>(index_id()))
    {
        if version == edit_ver {
            return index;
        }
    }
    let index = Arc::new(objects::ObjectIndex::new(d));
    ui.data_mut(|x| x.insert_temp(index_id(), (edit_ver, Arc::clone(&index))));
    index
}

fn invalidate_index(ui: &Ui) {
    ui.data_mut(|x| {
        x.remove::<(u64, Arc<objects::ObjectIndex>)>(index_id());
        x.remove::<Arc<ObjTreeMemo>>(memo_id());
    });
}

/// The unified Objects (and Parts) section: layers as expandable containers + objects + linked Parts.
/// Edits to layers and objects are asked for in `out` (the list draws from `d` as it is); clicks update `sel`.
pub fn section(
    ui: &mut Ui,
    d: &ProjectData,
    sel: &mut Selection,
    edit_ver: u64,
    out: &mut Vec<Intent>,
) -> Option<PanelAction> {
    let asked = out.len();
    ui.separator();
    let mut query: String = ui.data(|x| x.get_temp(query_id())).unwrap_or_default();
    let mut collapsed: CollapsedState =
        ui.data(|x| x.get_temp(collapsed_id()))
            .unwrap_or(CollapsedState {
                ver: 0,
                set: HashSet::new(),
            });
    let mut rename: Option<RenameTarget> = ui.data(|x| x.get_temp(rename_id()));

    let index = object_index(ui, d, edit_ver);
    let previous_count = collapsed.set.len();
    collapsed.set.retain(|id| {
        matches!(*id, MIXED_LAYER_ID | PARTS_SECTION_ID) || index.layer_names.contains_key(id)
    });
    if collapsed.set.len() != previous_count {
        collapsed.ver = collapsed.ver.wrapping_add(1);
        ui.data_mut(|x| x.insert_temp(collapsed_id(), collapsed.clone()));
    }
    let reveal: Option<ObjectId> = ui.data_mut(|x| {
        let target = x.get_temp(reveal_id());
        x.remove::<ObjectId>(reveal_id());
        target
    });
    if let Some(id) = reveal {
        let target = index
            .rows
            .iter()
            .find(|row| row.part.is_none() && row.shapes.contains(&id));
        if let Some(row) = target {
            let section = if row.instance {
                PARTS_SECTION_ID
            } else {
                row.layer.single().unwrap_or(objects::MIXED_LAYER_ID)
            };
            if collapsed.set.remove(&section) {
                collapsed.ver = collapsed.ver.wrapping_add(1);
                ui.data_mut(|x| x.insert_temp(collapsed_id(), collapsed.clone()));
            }
            if !objects::row_matches(d, row, &query) {
                query.clear();
                ui.data_mut(|x| x.remove::<String>(query_id()));
            }
        } else {
            rename = None;
        }
    }

    let cached: Option<Arc<ObjTreeMemo>> = ui.data(|x| x.get_temp(memo_id()));
    let mut memo = match cached {
        Some(m)
            if m.edit_ver == edit_ver && m.query == query && m.collapsed_ver == collapsed.ver =>
        {
            m
        }
        _ => {
            let next = build_memo(&index, edit_ver, &query, &collapsed);
            ui.data_mut(|x| x.insert_temp(memo_id(), Arc::clone(&next)));
            next
        }
    };

    let collapsed_changed = false;
    let action: Option<PanelAction> = None;

    // --- Section header: Objects (N) / Objects & Parts (N) + Add layer button -------------------
    let mut open = true;
    ui.horizontal(|ui| {
        let count = index.object_count;
        let title = if d.parts.is_empty() {
            tr_f("Objects ({n})", &[("n", &count)])
        } else {
            tr_f("Objects & Parts ({n})", &[("n", &count)])
        };
        open = crate::widgets::sidebar_header(ui, "objects", &title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if small_icon_button(
                ui,
                Icon::Add,
                true,
                tr("Add a layer; new shapes go on the active layer"),
            )
            .clicked()
            {
                out.push(Intent::AddLayer);
            }
        });
    });
    if !open {
        if out.len() != asked {
            invalidate_index(ui);
        }
        return None;
    }

    // --- Search bar (auto-expands matching layers; clearing restores previous collapse state) ----
    if !d.loops.is_empty() || !d.instances.is_empty() || d.layers.len() > 1 {
        let mut clear_search = false;
        let search_resp = ui
            .horizontal(|ui| {
                let clear_w = if query.is_empty() { 0.0 } else { 26.0 };
                let w = (ui.available_width() - clear_w).max(60.0);
                let r = crate::theme::components::field(
                    ui,
                    egui::TextEdit::singleline(&mut query)
                        .hint_text(tr("Find by name, kind, operation or layer"))
                        .desired_width(w),
                );
                if !query.is_empty()
                    && row_toggle_button(ui, Icon::Close, false, false, tr("Clear search"))
                        .clicked()
                {
                    clear_search = true;
                }
                r
            })
            .inner;
        if clear_search {
            query.clear();
            ui.data_mut(|x| x.remove::<String>(query_id()));
            memo = build_memo(&index, edit_ver, &query, &collapsed);
            ui.data_mut(|x| x.insert_temp(memo_id(), Arc::clone(&memo)));
        } else if search_resp.changed() {
            ui.data_mut(|x| x.insert_temp(query_id(), query.clone()));
            memo = build_memo(&index, edit_ver, &query, &collapsed);
            ui.data_mut(|x| x.insert_temp(memo_id(), Arc::clone(&memo)));
        }
        // Enter in the search box selects every visible match
        if search_resp.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && !query.trim().is_empty()
        {
            *sel = memo
                .tree
                .matched_rows
                .iter()
                .map(|&idx| &memo.tree.rows[idx])
                .filter(|r| !r.hidden && !r.layer_hidden)
                .flat_map(|r| r.shapes.iter().copied())
                .collect();
        }
    }

    let searching = !query.trim().is_empty();
    if searching && memo.tree.items.is_empty() {
        ui.add_space(2.0);
        ui.weak(tr("No object matches the search."));
        if out.len() != asked {
            invalidate_index(ui);
        }
        return None;
    }

    // --- Drag state -----------------------------------------------------------------------------
    let mut drag: Option<DragPayload> = ui.data(|x| x.get_temp(drag_id()));
    if drag.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        drag = None;
        ui.data_mut(|x| x.remove::<DragPayload>(drag_id()));
    }
    let pointer_pos = ui.input(|i| i.pointer.interact_pos());

    // --- Deferred actions collected during the row loop -----------------------------------------
    let anchor: Option<RowIdentity> = ui.data(|x| x.get_temp(anchor_id()));
    let all_layers_snapshot = d.all_layers();
    let multi_layers = all_layers_snapshot.len() > 1;
    let has_mixed = memo
        .tree
        .items
        .iter()
        .any(|i| matches!(i, TreeItem::MixedHeader { .. }));

    let mut rows = TreeRows {
        index: &index,
        tree: &memo.tree,
        d,
        sel,
        searching,
        collapsed,
        rename,
        out,
        collapsed_changed,
        action,
        drag,
        pointer_pos,
        drop_target_layer: None,
        hovered_shapes: Vec::new(),
        delete_layer_id: None,
        select_layer_id: None,
        move_request: None,
        anchor,
        all_layers_snapshot,
        multi_layers,
        has_mixed,
    };
    rows.show(ui, reveal);
    let TreeRows {
        sel,
        out,
        collapsed_changed,
        mut action,
        mut collapsed,
        rename,
        drag,
        drop_target_layer,
        hovered_shapes,
        delete_layer_id,
        select_layer_id,
        mut move_request,
        anchor,
        ..
    } = rows;

    // --- Finish drag-and-drop on release (one undo step) ----------------------------------------
    if let Some(payload) = &drag {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(p) = pointer_pos {
            let target_name = drop_target_layer.and_then(|id| index.layer_names.get(&id).cloned());
            let pill_text = match target_name {
                Some(name) => tr_f(
                    "Move {what} → {layer}",
                    &[("what", &payload.label), ("layer", &name)],
                ),
                None => tr_f("Move {what}", &[("what", &payload.label)]),
            };
            egui::Area::new(egui::Id::unique("objects_drag_pill"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .fixed_pos(p + Vec2::new(14.0, 12.0))
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.label(pill_text);
                        });
                });
        }
        if ui.input(|i| i.pointer.any_released()) {
            if let Some(target) = drop_target_layer {
                if payload.source_layer != Some(target) {
                    move_request = Some((payload.shapes.clone(), target));
                }
            }
            ui.data_mut(|x| x.remove::<DragPayload>(drag_id()));
        } else if !ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|x| x.remove::<DragPayload>(drag_id()));
        }
    }

    // --- Apply deferred actions -----------------------------------------------------------------
    if let Some((shapes, target)) = move_request {
        action = Some(PanelAction::Move(shapes, target));
    }
    if let Some(id) = select_layer_id {
        *sel = objects::select_layer(d, id);
    }
    if let Some(id) = delete_layer_id {
        action = Some(PanelAction::DeleteLayer(id));
    }

    ui.data_mut(|x| match rename {
        Some(r) => {
            x.insert_temp(rename_id(), r);
        }
        None => {
            x.remove::<RenameTarget>(rename_id());
        }
    });
    if let Some(a) = anchor {
        ui.data_mut(|x| x.insert_temp(anchor_id(), a));
    }
    if collapsed_changed {
        collapsed.ver = collapsed.ver.wrapping_add(1);
        ui.data_mut(|x| x.insert_temp(collapsed_id(), collapsed));
        ui.data_mut(|x| x.remove::<Arc<ObjTreeMemo>>(memo_id()));
    }

    crate::hoverlink::loops(
        ui.ctx(),
        patiocnc_core::ids::positions(d, &hovered_shapes.into_iter().collect()),
    );

    // --- Conditional footer notices (no permanent chrome when nothing is hidden) -----------------
    if memo.tree.hidden_objects > 0 {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.weak(tr_n(
                memo.tree.hidden_objects as u64,
                "{n} hidden object",
                "{n} hidden objects",
            ));
            if ui
                .small_button(tr("Show all"))
                .on_hover_text(tr(
                    "Show every object the object list hid (hidden layers stay hidden)",
                ))
                .clicked()
            {
                let all: Vec<ObjectId> = d
                    .loops
                    .iter()
                    .map(|l| l.id)
                    .chain(d.instances.iter().map(|i| i.id))
                    .collect();
                out.push(Intent::Hidden(all, false));
            }
        });
    }
    if memo.tree.any_layer_hidden || memo.tree.hidden_objects > 0 {
        ui.add(
            egui::Label::new(
                egui::RichText::new(tr(
                    "Hidden layers and objects are still cut by the operations that use them.",
                ))
                .weak()
                .small(),
            )
            .wrap(),
        );
    }

    if out.len() != asked {
        invalidate_index(ui);
    }
    action
}

struct TreeRows<'a> {
    index: &'a objects::ObjectIndex,
    tree: &'a Tree,
    d: &'a ProjectData,
    sel: &'a mut Selection,
    searching: bool,
    collapsed: CollapsedState,
    rename: Option<RenameTarget>,
    out: &'a mut Vec<Intent>,
    collapsed_changed: bool,
    action: Option<PanelAction>,
    drag: Option<DragPayload>,
    pointer_pos: Option<Pos2>,
    drop_target_layer: Option<LayerId>,
    hovered_shapes: Vec<ObjectId>,
    delete_layer_id: Option<LayerId>,
    select_layer_id: Option<LayerId>,
    move_request: Option<(Vec<ObjectId>, LayerId)>,
    anchor: Option<RowIdentity>,
    all_layers_snapshot: Vec<patiocnc_core::model::Layer>,
    multi_layers: bool,
    has_mixed: bool,
}

impl TreeRows<'_> {
    fn show(&mut self, ui: &mut Ui, reveal: Option<ObjectId>) {
        let max_h = (ROW_H * 14.0).min(400.0);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("objects_scroll")
            .max_height(max_h)
            .auto_shrink([false, true]);
        if let Some(item_index) =
            reveal.and_then(|id| object_item(self.tree, |row| RowIdentity::Shape(id).matches(row)))
        {
            scroll =
                scroll.vertical_scroll_offset((item_index as f32 * ROW_H - max_h / 2.0).max(0.0));
        }
        let scroll_rect = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                scroll
                    .show_rows(ui, ROW_H, self.tree.items.len(), |ui, range| {
                        self.auto_scroll(ui);
                        for item_idx in range {
                            match &self.tree.items[item_idx] {
                                item @ TreeItem::Layer { .. } => self.layer(ui, item),
                                TreeItem::MixedHeader { count, expanded } => {
                                    self.mixed_header(ui, *count, *expanded)
                                }
                                TreeItem::PartsHeader { count, expanded } => {
                                    self.parts_header(ui, *count, *expanded)
                                }
                                TreeItem::Object { row_index } => {
                                    self.object(ui, *row_index, item_idx)
                                }
                            }
                        }
                    })
                    .inner_rect
            })
            .inner;
        if reveal.is_some() {
            ui.scroll_to_rect(scroll_rect, None);
        }
    }

    fn auto_scroll(&self, ui: &mut Ui) {
        let (Some(_), Some(p)) = (&self.drag, self.pointer_pos) else {
            return;
        };
        let clip = ui.clip_rect();
        if p.x < clip.left() - 10.0 || p.x > clip.right() + 10.0 {
            return;
        }
        let speed = if p.y < clip.top() + 28.0 {
            6.0
        } else if p.y > clip.bottom() - 28.0 {
            -6.0
        } else {
            return;
        };
        ui.scroll_with_delta(Vec2::new(0.0, speed));
        ui.ctx().request_repaint();
    }

    fn layer(&mut self, ui: &mut Ui, item: &TreeItem) {
        let TreeItem::Layer {
            layer,
            total_count,
            shown_count,
            layer_ops,
            expanded,
            active,
        } = item
        else {
            return;
        };
        let sel = &mut *self.sel;
        let d = self.d;
        let layer_id = layer.id;
        let total_count = *total_count;
        let shown_count = *shown_count;
        let expanded = *expanded;
        let active = *active;
        let layer_ops_str: String = layer_ops
            .iter()
            .filter_map(|id| self.index.op_names.get(id).map(String::as_str))
            .collect::<Vec<_>>()
            .join(", ");
        ui.push_id(("obj_layer", layer_id), |ui| {
            let row_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
            let drag_over = self.pointer_pos.is_some_and(|p| row_rect.contains(p))
                && self.drag.as_ref().is_some_and(|drag| drag.source_layer != Some(layer_id)
                    && objects::layer_accepts_objects(d, layer_id));
            if drag_over { self.drop_target_layer = Some(layer_id); }

            // Subtle neutral header background (distinct from blue object selection!)
            let bg = if drag_over {
                ui.visuals().selection.bg_fill.gamma_multiply(0.18)
            } else if self.multi_layers || self.has_mixed || !d.parts.is_empty() {
                ui.visuals().faint_bg_color
            } else {
                Color32::TRANSPARENT
            };
            if bg != Color32::TRANSPARENT {
                ui.painter().rect_filled(row_rect.shrink2(Vec2::new(0.0, 1.0)), crate::theme::radius::M, bg);
            }
            if drag_over {
                ui.painter().rect_stroke(row_rect.shrink(1.0), crate::theme::radius::M, Stroke::new(1.5_f32, ui.visuals().selection.bg_fill), egui::StrokeKind::Middle);
            }
            // Distinct active drawing layer indicator: crisp left accent bar (not blue row fill)
            if active {
                let bar = Rect::from_min_size(
                    Pos2::new(row_rect.min.x + 1.0, row_rect.min.y + 4.0),
                    Vec2::new(3.0, ROW_H - 8.0),
                );
                ui.painter().rect_filled(bar, 1.5, ui.visuals().selection.bg_fill);
            }

            let row_hovered = self.pointer_pos.is_some_and(|p| row_rect.contains(p));

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(5.0);

                    // Expand / collapse chevron
                    let (chev_rect, chev_resp) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), Sense::click());
                    let chev_col = if total_count == 0 {
                        ui.visuals().weak_text_color().gamma_multiply(0.45)
                    } else if chev_resp.hovered() {
                        ui.visuals().text_color()
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    paint_icon(ui.painter(), if expanded { Icon::ChevD } else { Icon::ChevR }, chev_rect.center(), chev_col, crate::theme::icon::INLINE);
                    if chev_resp.on_hover_text(if expanded { tr("Collapse layer") } else { tr("Expand layer") }).clicked() && !self.searching {
                        if expanded { self.collapsed.set.insert(layer_id); } else { self.collapsed.set.remove(&layer_id); }
                        self.collapsed_changed = true;
                    }

                    // Compact layer colour dot
                    let mut rgb = layer.rgb().unwrap_or([0x80, 0x80, 0x80]);
                    if crate::colorpick::swatch(ui, layer_id, &mut rgb, tr("The colour of this layer's shapes while they are not in an operation")).changed() {
                        ask_layer(d, self.out, layer_id, |l| l.color = patiocnc_core::model::hex_rgb(rgb));
                    }

                    // Right-aligned controls: Lock, Eye, subtle count, active pen indicator
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_space(4.0);
                        if row_toggle_button(
                            ui,
                            Icon::Lock,
                            layer.locked,
                            false,
                            if layer.locked { tr("Unlock this layer") } else { tr("Lock this layer: its shapes cannot be moved or changed") },
                        ).clicked() {
                            ask_layer(d, self.out, layer_id, |l| l.locked = !layer.locked);
                        }
                        if row_toggle_button(
                            ui,
                            if layer.hidden { Icon::EyeOff } else { Icon::Eye },
                            layer.hidden,
                            false,
                            if layer.hidden { tr("Show this layer") } else { tr(crate::layers::HIDDEN_TIP) },
                        ).clicked() {
                            set_layer_hidden(d, sel, self.out, layer_id, !layer.hidden);
                        }

                        // Subtle muted count (no ambiguous button framing)
                        let count_str = if self.searching && shown_count != total_count {
                            format!("{shown_count}/{total_count}")
                        } else {
                            total_count.to_string()
                        };
                        ui.add_space(3.0);
                        ui.label(egui::RichText::new(count_str).weak().small());

                        // Subtle active drawing layer pen indicator (always visible when active, faint on hover when inactive)
                        if active || (row_hovered && self.multi_layers) {
                            ui.add_space(2.0);
                            let (pen_rect, pen_resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
                            let pen_col = if active {
                                ui.visuals().selection.bg_fill
                            } else if pen_resp.hovered() {
                                ui.visuals().text_color()
                            } else {
                                ui.visuals().weak_text_color().gamma_multiply(0.55)
                            };
                            paint_icon(ui.painter(), Icon::Pen, pen_rect.center(), pen_col, crate::theme::icon::INLINE);
                            let pen_tip = if active {
                                tr("Active drawing layer: new shapes go on this layer")
                            } else {
                                tr("Click to draw new shapes on this layer")
                            };
                            if pen_resp.on_hover_text(pen_tip).clicked() && !active {
                                self.out.push(Intent::ActivateLayer(layer_id));
                            }
                        }

                        // Layer name (remaining width): click sets active drawing layer, double-click renames, right-click opens menu
                        let w = ui.available_width().max(40.0);
                        match &mut self.rename {
                            Some(RenameTarget::Layer(id, buf)) if *id == layer_id => {
                                let r = crate::theme::components::field(ui, egui::TextEdit::singleline(buf).desired_width(w));
                                if !r.has_focus() && !r.lost_focus() { r.request_focus(); }
                                let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                let away = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.rect.contains(p)));
                                if cancel {
                                    self.rename = None;
                                } else if r.lost_focus() || away {
                                    let trimmed = buf.trim();
                                    if !trimmed.is_empty() && layer.name != trimmed {
                                        ask_layer(d, self.out, layer_id, |l| l.name = trimmed.to_string());
                                    }
                                    self.rename = None;
                                }
                            }
                            _ => {
                                let r = ui.allocate_response(Vec2::new(w, ROW_H), Sense::click());
                                let col = if layer.hidden { ui.visuals().weak_text_color() } else { ui.visuals().strong_text_color() };
                                let font = egui::TextStyle::Body.resolve(ui.style());
                                let mut job = egui::text::LayoutJob::default();
                                job.append(&layer.name, 0.0, egui::TextFormat { font_id: font.clone(), color: col, ..Default::default() });
                                if !layer_ops_str.is_empty() {
                                    let cut_by = tr_f("Cut by {ops}", &[("ops", &layer_ops_str)]);
                                    job.append(&format!("  {cut_by}"), 0.0, egui::TextFormat {
                                        font_id: egui::FontId::new(font.size * 0.85, font.family.clone()),
                                        color: ui.visuals().weak_text_color(),
                                        ..Default::default()
                                    });
                                }
                                job.wrap = egui::text::TextWrapping { max_width: (w - 6.0).max(20.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                                let galley = ui.painter().layout_job(job);
                                ui.painter().with_clip_rect(r.rect).galley(
                                    Pos2::new(r.rect.left() + 3.0, r.rect.center().y - galley.size().y / 2.0),
                                    galley,
                                    col,
                                );
                                if r.clicked() && d.active_layer != layer_id {
                                    self.out.push(Intent::ActivateLayer(layer_id));
                                }
                                if r.double_clicked() {
                                    self.rename = Some(RenameTarget::Layer(layer_id, layer.name.clone()));
                                }
                                let base_tip = if active {
                                    tr("Active drawing layer: new shapes go here. Double-click to rename, right-click for actions.")
                                } else {
                                    tr("Click to put new shapes on this layer. Double-click to rename, right-click for actions.")
                                };
                                let tip = if layer_ops_str.is_empty() {
                                    base_tip.to_string()
                                } else {
                                    let cut_by = tr_f("Cut by {ops}", &[("ops", &layer_ops_str)]);
                                    let explain = tr("These operations cut every shape on this layer, also the ones drawn on it later");
                                    format!("{base_tip}\n{cut_by}\n{explain}")
                                };
                                let r = r.on_hover_text(tip);
                                crate::widgets::context_menu(&r, |ui| {
                                    if ui.add_enabled(!active, egui::Button::new(tr("Set as active drawing layer")))
                                        .on_disabled_hover_text(tr("New shapes already go on this layer"))
                                        .clicked()
                                    {
                                        self.out.push(Intent::ActivateLayer(layer_id));
                                        ui.close();
                                    }
                                    let can_select = total_count > 0 && !layer.hidden;
                                    let select_why = if layer.hidden { tr("Show this layer to select its objects") } else { tr("No objects on this layer") };
                                    if ui.add_enabled(can_select, egui::Button::new(tr("Select all objects on layer")))
                                        .on_disabled_hover_text(select_why)
                                        .clicked()
                                    {
                                        self.select_layer_id = Some(layer_id);
                                        ui.close();
                                    }
                                    if ui.button(tr("Rename")).clicked() {
                                        self.rename = Some(RenameTarget::Layer(layer_id, layer.name.clone()));
                                        ui.close();
                                    }
                                    if ui.button(if layer.hidden { tr("Show layer") } else { tr("Hide layer") }).clicked() {
                                        set_layer_hidden(d, sel, self.out, layer_id, !layer.hidden);
                                        ui.close();
                                    }
                                    if ui.button(if layer.locked { tr("Unlock layer") } else { tr("Lock layer") }).clicked() {
                                        ask_layer(d, self.out, layer_id, |l| l.locked = !layer.locked);
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.add_enabled(objects::can_delete_layer(d, layer_id), egui::Button::new(tr("Delete layer")))
                                        .on_disabled_hover_text(if layer_id == LayerId::FIRST { tr("The first layer cannot be deleted: every drawing has one") } else { tr("Unlock the layers and their objects before deleting this layer") })
                                        .clicked()
                                    {
                                        self.delete_layer_id = Some(layer_id);
                                        ui.close();
                                    }
                                });
                            }
                        }
                    });
                },
            );
        });
    }

    fn mixed_header(&mut self, ui: &mut Ui, count: usize, expanded: bool) {
        ui.push_id("obj_mixed_header", |ui| {
            let row_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
            let warn = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
            ui.painter().rect_filled(row_rect.shrink2(Vec2::new(0.0, 1.0)), crate::theme::radius::M, warn.gamma_multiply(0.12));
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(5.0);
                    let (chev_rect, chev_resp) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), Sense::click());
                    paint_icon(ui.painter(), if expanded { Icon::ChevD } else { Icon::ChevR }, chev_rect.center(), warn, crate::theme::icon::INLINE);
                    if chev_resp.clicked() && !self.searching {
                        if expanded { self.collapsed.set.insert(MIXED_LAYER_ID); } else { self.collapsed.set.remove(&MIXED_LAYER_ID); }
                        self.collapsed_changed = true;
                    }
                    let label = ui.add(egui::Label::new(egui::RichText::new(tr("Mixed layers")).color(warn).strong()).sense(Sense::click()))
                        .on_hover_text(tr("These groups contain shapes from more than one layer. Drag them onto a layer or right-click to move them onto one layer."));
                    crate::widgets::context_menu(&label, |ui| {
                        crate::widgets::menu_button(ui, tr("Move all to layer"), |ui| {
                            let shapes: Vec<ObjectId> = self.tree.rows.iter()
                                .filter(|r| matches!(r.layer, LayerRef::Mixed(_)))
                                .flat_map(|r| r.shapes.iter().copied())
                                .collect();
                            let movable = objects::layer_move_sources(self.d, &shapes).is_some();
                            for l in &self.all_layers_snapshot {
                                if ui.add_enabled(movable && objects::layer_accepts_objects(self.d, l.id), egui::Button::new(&l.name))
                                    .on_disabled_hover_text(tr(crate::layers::MOVE_UNAVAILABLE))
                                    .clicked()
                                {
                                    self.move_request = Some((shapes.clone(), l.id));
                                    ui.close();
                                }
                            }
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Reserve eye + lock column width so the count aligns vertically with layer counts
                        ui.add_space(55.0);
                        ui.label(egui::RichText::new(count.to_string()).color(warn).small());
                    });
                },
            );
        });
    }

    fn parts_header(&mut self, ui: &mut Ui, count: usize, expanded: bool) {
        ui.push_id("obj_parts_header", |ui| {
            let row_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
            ui.painter().rect_filled(row_rect.shrink2(Vec2::new(0.0, 1.0)), crate::theme::radius::M, ui.visuals().faint_bg_color);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(5.0);
                    let (chev_rect, chev_resp) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), Sense::click());
                    let chev_col = if chev_resp.hovered() { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
                    paint_icon(ui.painter(), if expanded { Icon::ChevD } else { Icon::ChevR }, chev_rect.center(), chev_col, crate::theme::icon::INLINE);
                    if chev_resp.on_hover_text(if expanded { tr("Collapse Parts") } else { tr("Expand Parts") }).clicked() && !self.searching {
                        if expanded { self.collapsed.set.insert(PARTS_SECTION_ID); } else { self.collapsed.set.remove(&PARTS_SECTION_ID); }
                        self.collapsed_changed = true;
                    }
                    ui.label(egui::RichText::new(tr("Parts")).strong())
                        .on_hover_text(tr("Linked Parts and their placed instances. Editing a Part updates all its instances."));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(55.0);
                        ui.label(egui::RichText::new(count.to_string()).weak().small());
                    });
                },
            );
        });
    }

    fn object(&mut self, ui: &mut Ui, row_index: usize, item_idx: usize) {
        let sel = &mut *self.sel;
        let d = self.d;
        let row = &self.tree.rows[row_index];
        let Some(&first) = row.shapes.first() else {
            return;
        };
        let is_part_row = row.part.is_some() || row.instance;
        let selected = row.shapes.iter().all(|i| sel.contains(i));
        ui.push_id(("obj_row", row.part, first), |ui| {
            let row_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ROW_H));
            let row_hovered = self.pointer_pos.is_some_and(|p| row_rect.contains(p));
            if row_hovered {
                self.hovered_shapes = row.shapes.clone();
                // Dragging over a child row targets its parent layer so large layers are easy drop targets
                if let (false, Some(drag), Some(lay)) = (is_part_row, &self.drag, row.layer.single()) {
                    if drag.source_layer != Some(lay) && objects::layer_accepts_objects(d, lay) {
                        self.drop_target_layer = Some(lay);
                    }
                }
            }

            let fill = if selected {
                ui.visuals().selection.bg_fill.gamma_multiply(0.45)
            } else if row_hovered {
                ui.visuals().widgets.hovered.weak_bg_fill
            } else {
                Color32::TRANSPARENT
            };
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(row_rect.shrink2(Vec2::new(0.0, 1.0)), crate::theme::radius::M, fill);
            }

            // Subtle vertical tree guide lines tying child rows to their header (and instances to their Part)
            let guide_col = ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.45);
            let gx = row_rect.left() + 12.0;
            ui.painter().line_segment([Pos2::new(gx, row_rect.top()), Pos2::new(gx, row_rect.bottom())], Stroke::new(1.0_f32, guide_col));
            if row.depth > 0 {
                let gx2 = row_rect.left() + 26.0;
                ui.painter().line_segment([Pos2::new(gx2, row_rect.top()), Pos2::new(gx2, row_rect.bottom())], Stroke::new(1.0_f32, guide_col));
            }

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(18.0 + row.depth as f32 * 14.0);

                    // Geometry / unit icon
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(16.0, ROW_H), Sense::hover());
                    let dimmed = row.hidden || row.layer_hidden || row.skipped;
                    let icon_col = if dimmed {
                        ui.visuals().weak_text_color().gamma_multiply(0.55)
                    } else if selected {
                        ui.visuals().text_color().gamma_multiply(0.85)
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    paint_icon(ui.painter(), row_kind_icon(row.row_kind), icon_rect.center(), icon_col, crate::theme::icon::INLINE);

                    // Right-aligned Lock, (Scissors for Parts), and Eye buttons (inherited states clearly muted)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_space(4.0);
                        let lock_inherited = row.layer_locked && !row.locked;
                        let lock_tip = if lock_inherited {
                            tr("Locked by its layer or its imported drawing; unlock it there")
                        } else if row.locked {
                            tr("Unlock this object")
                        } else {
                            tr("Lock this object: it cannot be moved or changed")
                        };
                        if row_toggle_button(ui, Icon::Lock, row.locked, lock_inherited, lock_tip).clicked() && !lock_inherited {
                            self.out.push(Intent::Locked(row.shapes.clone(), !row.locked));
                        }

                        if is_part_row {
                            let skip_tip = if row.skipped {
                                tr("Cut this instance again")
                            } else {
                                tr("Don't cut this instance: it stays in the drawing, greyed, and no operation cuts it")
                            };
                            if row_toggle_button(ui, Icon::Scissors, row.skipped, false, skip_tip).clicked() {
                                self.out.push(Intent::Skip(row.shapes.clone(), !row.skipped));
                            }
                        }

                        let hide_inherited = row.layer_hidden && !row.hidden;
                        let eye_tip = if hide_inherited {
                            tr("Hidden by its layer; show the layer to see it")
                        } else if row.hidden {
                            tr("Show this object")
                        } else {
                            tr("Hide this object from the drawing. Operations still cut it.")
                        };
                        let eye_icon = if row.hidden || row.layer_hidden { Icon::EyeOff } else { Icon::Eye };
                        if row_toggle_button(ui, eye_icon, row.hidden, hide_inherited, eye_tip).clicked() && !hide_inherited {
                            self.out.push(Intent::Hidden(row.shapes.clone(), !row.hidden));
                            if !row.hidden {
                                for id in &row.shapes { sel.remove(id); }
                            }
                        }

                        // Object label + compact operation/group detail
                        let w = ui.available_width().max(50.0);
                        let is_renaming_part = matches!(&self.rename, Some(RenameTarget::Part(id, _)) if row.part == Some(*id));
                        let is_renaming_obj = row.part.is_none() && matches!(&self.rename, Some(RenameTarget::Object(at, _)) if *at == first || row.shapes.contains(at));
                        if is_renaming_part {
                            if let Some(RenameTarget::Part(part_id, buf)) = &mut self.rename {
                                let part_id = *part_id;
                                let r = crate::theme::components::field(ui, egui::TextEdit::singleline(buf).desired_width(w));
                                if !r.has_focus() && !r.lost_focus() { r.request_focus(); }
                                let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                let away = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.rect.contains(p)));
                                if cancel {
                                    self.rename = None;
                                } else if r.lost_focus() || away {
                                    self.out.push(Intent::RenamePart(part_id, buf.trim().to_string()));
                                    self.rename = None;
                                }
                            }
                        } else if is_renaming_obj {
                            if let Some(RenameTarget::Object(_, buf)) = &mut self.rename {
                                let text = buf.get_or_insert_with(|| if row.named { row.label.clone() } else { String::new() });
                                let r = crate::theme::components::field(ui, egui::TextEdit::singleline(text).hint_text(row.label.as_str()).desired_width(w));
                                if !r.has_focus() && !r.lost_focus() { r.request_focus(); }
                                let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                let away = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.rect.contains(p)));
                                if cancel {
                                    self.rename = None;
                                } else if r.lost_focus() || away {
                                    self.out.push(Intent::Name(row.shapes.clone(), text.trim().to_string()));
                                    self.rename = None;
                                }
                            }
                        } else {
                            let r = ui.allocate_response(Vec2::new(w, ROW_H), Sense::click_and_drag());
                            let ops_text = format_ops(row, &self.index.op_names);
                            let detail = compact_detail(row, &ops_text);
                            let col = if dimmed {
                                ui.visuals().weak_text_color()
                            } else {
                                ui.visuals().text_color()
                            };
                            let detail_col = if selected {
                                ui.visuals().text_color().gamma_multiply(0.75)
                            } else {
                                ui.visuals().weak_text_color()
                            };
                            let font = egui::TextStyle::Body.resolve(ui.style());
                            let mut job = egui::text::LayoutJob::default();
                            job.append(&row.label, 0.0, egui::TextFormat {
                                font_id: font.clone(),
                                color: col,
                                italics: !row.named && row.row_kind != RowKind::Text && !is_part_row,
                                ..Default::default()
                            });
                            if !detail.is_empty() {
                                job.append(&format!("  {detail}"), 0.0, egui::TextFormat {
                                    font_id: egui::FontId::new(font.size * 0.85, font.family.clone()),
                                    color: detail_col,
                                    ..Default::default()
                                });
                            }
                            job.wrap = egui::text::TextWrapping {
                                max_width: (w - 4.0).max(20.0),
                                max_rows: 1,
                                break_anywhere: true,
                                overflow_character: Some('…'),
                            };
                            let galley = ui.painter().layout_job(job);
                            ui.painter().with_clip_rect(r.rect).galley(
                                Pos2::new(r.rect.left() + 2.0, r.rect.center().y - galley.size().y / 2.0),
                                galley,
                                col,
                            );

                            // Drag to move object (or multi-selection) between layers (not applicable to Linked Parts)
                            if !is_part_row && !dimmed && !row.locked && !row.layer_locked && r.drag_started() && (self.multi_layers || self.has_mixed) {
                                let payload = if selected && sel.len() > row.shapes.len() {
                                    let shapes: Vec<ObjectId> = sel.iter().copied().collect();
                                    let uc = selection::unit_count(d, sel);
                                    DragPayload {
                                        shapes,
                                        label: tr_n(uc as u64, "{n} object", "{n} objects"),
                                        source_layer: None,
                                    }
                                } else {
                                    DragPayload {
                                        shapes: row.shapes.clone(),
                                        label: row.label.clone(),
                                        source_layer: row.layer.single(),
                                    }
                                };
                                if objects::layer_move_sources(d, &payload.shapes).is_some() && self.all_layers_snapshot.iter().any(|layer| {
                                    payload.source_layer != Some(layer.id) && objects::layer_accepts_objects(d, layer.id)
                                }) {
                                    self.drag = Some(payload.clone());
                                    ui.data_mut(|x| x.insert_temp(drag_id(), payload));
                                }
                            }

                            // Click selection: plain, Ctrl/Cmd toggle, Shift range
                            if r.clicked() {
                                let (ctrl, shift) = ui.input(|i| {
                                    let from_ev = i.events.iter().find_map(|e| match e {
                                        egui::Event::PointerButton { modifiers, .. } => Some(*modifiers),
                                        _ => None,
                                    });
                                    let m = from_ev.unwrap_or(i.modifiers);
                                    (m.ctrl || m.command, m.shift)
                                });
                                let visible: Vec<ObjectId> = if row.hidden || row.layer_hidden { vec![] } else { row.shapes.clone() };
                                if shift {
                                    if let Some(from) = self.anchor.and_then(|id| object_item(self.tree, |row| id.matches(row))) {
                                        let (lo, hi) = if from <= item_idx { (from, item_idx) } else { (item_idx, from) };
                                        if !ctrl { sel.clear(); }
                                        for i in lo..=hi {
                                            if let Some(TreeItem::Object { row_index: ri }) = self.tree.items.get(i) {
                                                let target = &self.tree.rows[*ri];
                                                if !target.hidden && !target.layer_hidden {
                                                    sel.extend(target.shapes.iter().copied());
                                                }
                                            }
                                        }
                                    } else {
                                        if !ctrl { sel.clear(); }
                                        sel.extend(visible);
                                        self.anchor = Some(RowIdentity::of(row));
                                    }
                                } else if ctrl {
                                    if selected {
                                        for id in &row.shapes { sel.remove(id); }
                                    } else {
                                        sel.extend(visible);
                                    }
                                    self.anchor = Some(RowIdentity::of(row));
                                } else {
                                    *sel = visible.into_iter().collect();
                                    self.anchor = Some(RowIdentity::of(row));
                                }
                            }
                            if r.double_clicked() {
                                self.rename = Some(match row.part {
                                    Some(part_id) => RenameTarget::Part(part_id, row.label.clone()),
                                    None => RenameTarget::Object(first, None),
                                });
                            }

                            // Rich hover tooltip (kind, layer, operations, and tips)
                            let tooltip = object_tooltip(row, &ops_text, &self.index.layer_names);
                            let r = r.on_hover_text(tooltip);

                            // Context menu on object / Part row
                            crate::widgets::context_menu(&r, |ui| {
                                if !selected && !row.hidden && !row.layer_hidden {
                                    *sel = row.shapes.iter().copied().collect();
                                }
                                if ui.button(tr("Rename")).clicked() {
                                    self.rename = Some(match row.part {
                                        Some(part_id) => RenameTarget::Part(part_id, row.label.clone()),
                                        None => RenameTarget::Object(first, None),
                                    });
                                    ui.close();
                                }
                                if is_part_row {
                                    if ui.button(if row.skipped { tr("Cut this instance again") } else { tr("Skip cutting") }).clicked() {
                                        self.out.push(Intent::Skip(row.shapes.clone(), !row.skipped));
                                        ui.close();
                                    }
                                } else if self.multi_layers {
                                    let current_single = if selected && sel.len() > row.shapes.len() {
                                        None
                                    } else {
                                        row.layer.single()
                                    };
                                    let move_shapes: Vec<ObjectId> = if selected && !sel.is_empty() {
                                        sel.iter().copied().collect()
                                    } else {
                                        row.shapes.clone()
                                    };
                                    crate::widgets::menu_button(ui, tr("Move to layer"), |ui| {
                                        let movable = objects::layer_move_sources(d, &move_shapes).is_some();
                                        for l in &self.all_layers_snapshot {
                                            let here = current_single == Some(l.id);
                                            let can_move = movable && objects::layer_accepts_objects(d, l.id);
                                            let lbl = if here { tr_f("{name} (current layer)", &[("name", &l.name)]) } else { l.name.clone() };
                                            if ui.add_enabled(!here && can_move, egui::Button::new(lbl))
                                                .on_disabled_hover_text(if here { tr("Already on this layer") } else { tr(crate::layers::MOVE_UNAVAILABLE) })
                                                .clicked()
                                            {
                                                self.move_request = Some((move_shapes.clone(), l.id));
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                                if ui.add_enabled(!hide_inherited, egui::Button::new(if row.hidden { tr("Show") } else { tr("Hide") }))
                                    .on_disabled_hover_text(tr("Hidden by its layer; show the layer to see it"))
                                    .clicked()
                                {
                                    self.out.push(Intent::Hidden(row.shapes.clone(), !row.hidden));
                                    if !row.hidden { for id in &row.shapes { sel.remove(id); } }
                                    ui.close();
                                }
                                if ui.add_enabled(!lock_inherited, egui::Button::new(if row.locked { tr("Unlock") } else { tr("Lock") }))
                                    .on_disabled_hover_text(tr("Locked by its layer or its imported drawing; unlock it there"))
                                    .clicked()
                                {
                                    self.out.push(Intent::Locked(row.shapes.clone(), !row.locked));
                                    ui.close();
                                }
                                let can_grp = why::groups::group(d, sel).is_none();
                                let can_ungrp = why::groups::ungroup(d, sel).is_none();
                                if can_grp || can_ungrp {
                                    ui.separator();
                                    if can_grp && ui.button(tr("Group")).clicked() {
                                        self.action = Some(PanelAction::Group);
                                        ui.close();
                                    }
                                    if can_ungrp && ui.button(tr("Ungroup")).clicked() {
                                        self.action = Some(PanelAction::Ungroup);
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                },
            );
        });
    }
}

fn format_ops(
    row: &Row,
    op_names: &std::collections::HashMap<patiocnc_core::ids::OperationId, String>,
) -> String {
    let names: Vec<&str> = row
        .ops
        .iter()
        .filter_map(|id| op_names.get(id).map(String::as_str))
        .collect();
    names.join(", ")
}

/// Compact inline suffix: avoids repeating shape kind when the geometry icon already conveys it.
fn compact_detail(row: &Row, ops_text: &str) -> String {
    match row.row_kind {
        RowKind::Group | RowKind::Part => {
            if ops_text.is_empty() {
                row.kind.clone()
            } else {
                format!("{} · {ops_text}", row.kind)
            }
        }
        RowKind::PartInstance if row.skipped => {
            if ops_text.is_empty() {
                tr("Skipped").to_string()
            } else {
                format!("{} · {ops_text}", tr("Skipped"))
            }
        }
        _ => ops_text.to_string(),
    }
}

fn object_tooltip(
    row: &Row,
    ops_text: &str,
    layer_names: &std::collections::HashMap<LayerId, String>,
) -> String {
    let is_part_row = row.part.is_some() || row.instance;
    let mut meta = if is_part_row {
        row.kind.clone()
    } else {
        let layer_desc = match &row.layer {
            LayerRef::Single(id) => layer_names.get(id).cloned().unwrap_or_default(),
            LayerRef::Mixed(ids) => {
                let names: Vec<String> = ids
                    .iter()
                    .filter_map(|id| layer_names.get(id).cloned())
                    .collect();
                tr_f("Mixed layers ({layers})", &[("layers", &names.join(", "))])
            }
        };
        if layer_desc.is_empty() {
            row.kind.clone()
        } else {
            format!("{} · {layer_desc}", row.kind)
        }
    };
    if row.skipped {
        meta = format!("{meta} · {}", tr("Skipped"));
    }
    if !ops_text.is_empty() {
        meta = format!("{meta} · {ops_text}");
    }
    let tip = if row.hidden || row.layer_hidden {
        tr("Hidden: show it to select it. Double-click to rename.")
    } else if is_part_row {
        tr("Click to select, Ctrl+click to toggle, Shift+click for range, double-click to rename.")
    } else {
        tr("Click to select, Ctrl+click to toggle, Shift+click for range, drag to move between layers, double-click to rename.")
    };
    format!("{}\n{meta}\n{tip}", row.label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes;

    fn run(
        ctx: &egui::Context,
        d: &mut ProjectData,
        sel: &mut Selection,
        events: Vec<egui::Event>,
        time: f64,
    ) -> (bool, Vec<(String, Pos2)>) {
        let mut asked = Vec::new();
        let out = crate::headless::run_ui(
            ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 700.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let action = section(ui, d, sel, 0, &mut asked);
                    ctx.data_mut(|x| x.insert_temp(egui::Id::unique("test_panel_action"), action));
                });
            },
        );
        let mut text = Vec::new();
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                text.push((
                    t.galley.text().to_string(),
                    t.pos + Vec2::new(10.0, t.galley.size().y / 2.0),
                ));
            }
        }
        // what the list asked for, applied as the panel applies it
        let before = d.clone();
        for intent in &asked {
            intent.apply_to(d);
        }
        (*d != before, text)
    }

    fn click(
        ctx: &egui::Context,
        d: &mut ProjectData,
        sel: &mut Selection,
        starts: &str,
        t: &mut f64,
        mods: egui::Modifiers,
        double: bool,
    ) -> bool {
        let (_, text) = run(ctx, d, sel, vec![], *t);
        let pos = text
            .iter()
            .find(|(s, _)| s.starts_with(starts))
            .unwrap_or_else(|| panic!("{starts} in {text:?}"))
            .1;
        let mut changed = false;
        *t += 0.05;
        changed |= run(ctx, d, sel, vec![egui::Event::PointerMoved(pos)], *t).0;
        for _ in 0..if double { 2 } else { 1 } {
            for pressed in [true, false] {
                *t += 0.02;
                changed |= run(
                    ctx,
                    d,
                    sel,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: mods,
                    }],
                    *t,
                )
                .0;
            }
        }
        changed
    }

    #[test]
    fn two_controls_of_one_layer_row_in_a_frame_both_count() {
        let mut d = shapes::blank_project().data;
        let id = d.add_layer("Layer 2");
        let mut out = vec![Intent::AddLayer];
        ask_layer(&d, &mut out, id, |l| l.locked = true);
        ask_layer(&d, &mut out, LayerId::FIRST, |l| l.hidden = true);
        ask_layer(&d, &mut out, id, |l| l.name = "Holes".into());
        ask_layer(&d, &mut out, LayerId::from_wire(9), |l| l.hidden = true);
        assert_eq!(
            out.len(),
            3,
            "one intent a layer, none for a layer that is gone"
        );
        for intent in &out[1..] {
            intent.apply_to(&mut d);
        }
        let l = d.layers.iter().find(|l| l.id == id).unwrap();
        assert_eq!(
            (l.name.as_str(), l.locked, l.hidden),
            ("Holes", true, false)
        );
        assert!(d.layers[0].hidden);
    }

    #[test]
    fn hiding_a_layer_deselects_a_whole_text_with_a_letter_on_it() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_circle([10.0, 10.0], 2.0, None),
            shapes::new_circle([30.0, 10.0], 2.0, None),
        ];
        patiocnc_core::ids::normalize(&mut d);
        let id = d.add_layer("Guides");
        d.loops[0].lay = Some(id);
        let spec = r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#;
        d.groups.push(patiocnc_core::model::ShapeGroup {
            id: 7,
            name: "Text: ab".into(),
            locked: false,
            linked: None,
            generated: None,
            text: Some(serde_json::from_str(spec).unwrap()),
        });
        d.loops.iter_mut().for_each(|l| l.grp = Some(7));
        let ctx = egui::Context::default();
        let mut sel = d.loops.iter().map(|l| l.id).collect();
        run(&ctx, &mut d, &mut sel, vec![], 0.1);
        let (_, text) = run(&ctx, &mut d, &mut sel, vec![], 0.2);
        let row = text
            .iter()
            .find(|(t, _)| t.starts_with("Guides"))
            .unwrap()
            .1;
        // The eye sits just left of the rightmost lock button.
        let pos = Pos2::new(305.0, row.y);
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::PointerMoved(pos)],
            0.3,
        );
        for (t, pressed) in [(0.4, true), (0.5, false)] {
            run(
                &ctx,
                &mut d,
                &mut sel,
                vec![egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
                t,
            );
        }
        assert!(d.layer_hidden(id));
        assert!(sel.is_empty());
    }

    #[test]
    fn dragging_to_a_locked_layer_produces_no_move_request() {
        for locked in [true, false] {
            let mut d = shapes::blank_project().data;
            d.loops = vec![shapes::new_circle([10.0, 10.0], 2.0, None)];
            patiocnc_core::ids::normalize(&mut d);
            let target = d.add_layer("Guides");
            d.layer_mut(target).unwrap().locked = locked;
            let ctx = egui::Context::default();
            let mut sel = std::collections::BTreeSet::new();
            run(&ctx, &mut d, &mut sel, vec![], 0.1);
            let (_, text) = run(&ctx, &mut d, &mut sel, vec![], 0.2);
            let center = |label: &str| text.iter().find(|(t, _)| t.starts_with(label)).unwrap().1;
            let source = center("Circle 1");
            let destination = center("Guides");
            run(
                &ctx,
                &mut d,
                &mut sel,
                vec![egui::Event::PointerMoved(source)],
                0.3,
            );
            run(
                &ctx,
                &mut d,
                &mut sel,
                vec![egui::Event::PointerButton {
                    pos: source,
                    pressed: true,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
                0.4,
            );
            run(
                &ctx,
                &mut d,
                &mut sel,
                vec![egui::Event::PointerMoved(destination)],
                0.5,
            );
            run(
                &ctx,
                &mut d,
                &mut sel,
                vec![egui::Event::PointerButton {
                    pos: destination,
                    pressed: false,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
                0.6,
            );
            let action = ctx
                .data(|x| x.get_temp::<Option<PanelAction>>(egui::Id::unique("test_panel_action")))
                .unwrap();
            assert_eq!(
                action,
                (!locked).then(|| PanelAction::Move(vec![d.loops[0].id], target))
            );
        }
    }

    #[test]
    fn shift_range_tracks_the_clicked_object_after_filtering() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
            shapes::new_circle([10.0, 10.0], 2.0, None),
            shapes::new_circle([90.0, 10.0], 2.0, None),
        ];
        patiocnc_core::ids::normalize(&mut d);
        let ctx = egui::Context::default();
        let mut sel = std::collections::BTreeSet::new();
        let mut t = 0.2;
        run(&ctx, &mut d, &mut sel, vec![], 0.1);
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Circle 1",
            &mut t,
            egui::Modifiers::NONE,
            false,
        );
        set_query(&ctx, "circle".into());
        t += 1.0;
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Circle 2",
            &mut t,
            egui::Modifiers::SHIFT,
            false,
        );
        assert_eq!(sel, [d.loops[1].id, d.loops[2].id].into());
    }

    #[test]
    fn external_rename_reveals_a_filtered_offscreen_row() {
        let mut d = shapes::blank_project().data;
        d.loops = (0..60)
            .map(|i| shapes::new_circle([i as f64, 10.0], 2.0, None))
            .collect();
        patiocnc_core::ids::normalize(&mut d);
        let ctx = egui::Context::default();
        let mut sel = std::collections::BTreeSet::new();
        ctx.data_mut(|x| {
            x.insert_temp(
                collapsed_id(),
                CollapsedState {
                    ver: 1,
                    set: [LayerId::FIRST].into(),
                },
            )
        });
        set_query(&ctx, "unrelated search".into());
        run(&ctx, &mut d, &mut sel, vec![], 0.1);
        start_rename(&ctx, d.loops[49].id);
        run(&ctx, &mut d, &mut sel, vec![], 0.2);
        run(&ctx, &mut d, &mut sel, vec![], 0.3);
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::Text("Revealed".into())],
            0.4,
        );
        let (changed, _) = run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            0.5,
        );
        assert!(changed);
        assert_eq!(d.loops[49].name, "Revealed");
    }

    #[test]
    fn rows_select_and_rename_their_shapes() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
            shapes::new_circle([10.0, 10.0], 2.0, None),
            shapes::new_circle([90.0, 10.0], 2.0, None),
        ];
        patiocnc_core::ids::normalize(&mut d);
        let ctx = egui::Context::default();
        let mut sel = std::collections::BTreeSet::new();
        let mut t = 0.0;
        for _ in 0..2 {
            t += 0.1;
            run(&ctx, &mut d, &mut sel, vec![], t);
        }
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Circle 2",
            &mut t,
            egui::Modifiers::NONE,
            false,
        );
        assert_eq!(sel, [d.loops[2].id].into());
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Rectangle 1",
            &mut t,
            egui::Modifiers::CTRL,
            false,
        );
        assert_eq!(
            sel,
            [d.loops[0].id, d.loops[2].id].into(),
            "Ctrl+click adds"
        );
        // double click, type a name, Enter
        t += 1.0;
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Rectangle 1",
            &mut t,
            egui::Modifiers::NONE,
            true,
        );
        t += 0.05;
        run(&ctx, &mut d, &mut sel, vec![], t);
        t += 0.05;
        run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::Text("Outer edge".into())],
            t,
        );
        t += 0.05;
        let (changed, _) = run(
            &ctx,
            &mut d,
            &mut sel,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            t,
        );
        assert!(changed);
        assert_eq!(d.loops[0].name, "Outer edge");
    }

    #[test]
    fn the_search_box_narrows_the_rows_and_restores_collapse_state_when_cleared() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
            shapes::new_circle([10.0, 10.0], 2.0, None),
            shapes::new_circle([90.0, 10.0], 2.0, None),
        ];
        patiocnc_core::ids::normalize(&mut d);
        objects::set_name(&mut d, &[ObjectId::from_wire(1)], "Mounting hole A");
        objects::set_name(&mut d, &[ObjectId::from_wire(2)], "Mounting hole B");
        let ctx = egui::Context::default();
        // Collapse Layer 0 before searching
        ctx.data_mut(|x| {
            x.insert_temp(
                collapsed_id(),
                CollapsedState {
                    ver: 1,
                    set: [LayerId::FIRST].into_iter().collect(),
                },
            )
        });
        let mut sel = std::collections::BTreeSet::new();
        let (_, collapsed_text) = run(&ctx, &mut d, &mut sel, vec![], 0.1);
        assert!(
            !collapsed_text
                .iter()
                .any(|(s, _)| s.starts_with("Mounting hole A")),
            "collapsed layer hides children"
        );

        // Search auto-reveals matches across collapsed layers
        set_query(&ctx, "mounting".to_string());
        let (_, text) = run(&ctx, &mut d, &mut sel, vec![], 0.2);
        assert!(text.iter().any(|(s, _)| s.starts_with("Mounting hole A")));
        assert!(
            !text.iter().any(|(s, _)| s.starts_with("Rectangle 1")),
            "{text:?}"
        );

        // Clearing search restores prior collapsed state
        set_query(&ctx, String::new());
        let (_, restored_text) = run(&ctx, &mut d, &mut sel, vec![], 0.3);
        assert!(
            !restored_text
                .iter()
                .any(|(s, _)| s.starts_with("Mounting hole A")),
            "clearing search restores collapsed state"
        );
    }

    #[test]
    fn clicking_layer_changes_active_layer_without_changing_object_selection() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![shapes::new_circle([10.0, 10.0], 3.0, None)];
        patiocnc_core::ids::normalize(&mut d);
        let lay2 = d.add_layer("Guides");
        let ctx = egui::Context::default();
        let mut sel: Selection = [d.loops[0].id].into_iter().collect();
        let mut t = 0.0;
        for _ in 0..2 {
            t += 0.1;
            run(&ctx, &mut d, &mut sel, vec![], t);
        }
        let changed = click(
            &ctx,
            &mut d,
            &mut sel,
            "Guides",
            &mut t,
            egui::Modifiers::NONE,
            false,
        );
        assert!(changed);
        assert_eq!(d.active_layer, lay2);
        assert_eq!(
            sel,
            [d.loops[0].id].into(),
            "object selection stays untouched"
        );
    }

    #[test]
    fn parts_show_with_their_instances_and_the_scissors_skip_one() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
            shapes::new_circle([10.0, 10.0], 2.0, None),
        ];
        patiocnc_core::ids::normalize(&mut d);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        let a = patiocnc_core::parts::make_part(&mut d, &all, "Bracket").unwrap();
        let b = patiocnc_core::parts::duplicate_instance(&mut d, a, 120.0, 0.0).unwrap();
        let ctx = egui::Context::default();
        let mut sel = std::collections::BTreeSet::new();
        let mut t = 0.0;
        let mut text = vec![];
        for _ in 0..2 {
            t += 0.1;
            text = run(&ctx, &mut d, &mut sel, vec![], t).1;
        }
        assert!(
            text.iter().any(|(s, _)| s.contains("Objects & Parts (2)")),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|(s, _)| s.starts_with("Bracket  Part · 2 instances")),
            "{text:?}"
        );
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Bracket #2",
            &mut t,
            egui::Modifiers::NONE,
            false,
        );
        assert_eq!(sel, [b].into(), "an instance row selects the instance");
        click(
            &ctx,
            &mut d,
            &mut sel,
            "Bracket  Part",
            &mut t,
            egui::Modifiers::NONE,
            false,
        );
        assert_eq!(sel, [a, b].into(), "the Part row selects every instance");
    }
}
