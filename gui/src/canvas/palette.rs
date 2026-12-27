//! Docked drawing modes and context controls.
use super::*;
use crate::app::actions::action;
use patiocnc_core::i18n::tr;

pub(super) fn tool_options_bar(ui: &mut Ui, app: &mut App) {
    ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
    if app.canvas.mode == Mode::Point {
        if ui
            .selectable_label(
                !app.canvas.shapes.point_ring && !app.canvas.shapes.point_grid,
                tr("Point"),
            )
            .clicked()
        {
            app.canvas.shapes.point_ring = false;
            app.canvas.shapes.point_grid = false;
        }
        if ui
            .selectable_label(app.canvas.shapes.point_ring, tr("Bolt circle"))
            .clicked()
        {
            app.canvas.shapes.point_ring = true;
            app.canvas.shapes.point_grid = false;
        }
        if ui
            .selectable_label(app.canvas.shapes.point_grid, tr("Grid"))
            .clicked()
        {
            app.canvas.shapes.point_grid = true;
            app.canvas.shapes.point_ring = false;
        }
        if app.canvas.shapes.point_grid {
            ui.add_space(6.0);
            ui.label(tr("Columns"));
            ui.add_space(6.0);
            crate::widgets::num(
                ui,
                [44.0, 24.0],
                &mut app.canvas.shapes.grid_cols,
                1.0,
                100.0,
                0.2,
                0,
                "",
            );
            ui.add_space(8.0);
            ui.label(tr("Rows"));
            ui.add_space(6.0);
            crate::widgets::num(
                ui,
                [44.0, 24.0],
                &mut app.canvas.shapes.grid_rows,
                1.0,
                100.0,
                0.2,
                0,
                "",
            );
        }
        if app.canvas.shapes.point_ring {
            ui.add_space(6.0);
            ui.label(tr("Holes"));
            ui.add_space(6.0);
            crate::widgets::num(
                ui,
                [44.0, 24.0],
                &mut app.canvas.shapes.point_count,
                1.0,
                200.0,
                0.2,
                0,
                "",
            );
            ui.add_space(8.0);
            ui.label(tr("Sweep"));
            ui.add_space(6.0);
            crate::widgets::num_kind(
                ui,
                [56.0, 24.0],
                &mut app.canvas.shapes.point_sweep,
                -360.0,
                360.0,
                1.0,
                0,
                "",
                crate::widgets::NumberKind::Angle,
            );
            ui.add_space(2.0);
            ui.weak("°");
        }
    }
    if app.canvas.mode == Mode::Polygon {
        let (c, _) = crate::zoomcard::seg2(
            ui,
            [tr("Polygon"), tr("Star")],
            ["", ""],
            app.canvas.shapes.poly_star as usize,
        );
        if let Some(i) = c {
            if i == 0 {
                app.canvas.shapes.poly_star = false;
                if app.canvas.shapes.poly_sides == 5.0 {
                    app.canvas.shapes.poly_sides = 6.0;
                }
            } else {
                app.canvas.shapes.poly_star = true;
                if app.canvas.shapes.poly_sides == 6.0 {
                    app.canvas.shapes.poly_sides = 5.0;
                }
            }
        }
        ui.add_space(6.0);
        ui.label(if app.canvas.shapes.poly_star {
            tr("Points")
        } else {
            tr("Sides")
        });
        ui.add_space(6.0);
        crate::widgets::num(
            ui,
            [44.0, 24.0],
            &mut app.canvas.shapes.poly_sides,
            3.0,
            64.0,
            0.2,
            0,
            "",
        );
        if app.canvas.shapes.poly_star {
            ui.add_space(6.0);
            ui.label(tr("Inner"));
            ui.add_space(6.0);
            crate::widgets::num(
                ui,
                [48.0, 24.0],
                &mut app.canvas.shapes.poly_inner,
                5.0,
                95.0,
                0.5,
                0,
                "",
            );
            ui.add_space(2.0);
            ui.weak("%");
        }
    }
    if app.canvas.mode == Mode::Ellipse {
        let (c, _) = crate::zoomcard::seg2(
            ui,
            [tr("Ellipse"), tr("Circle")],
            [
                tr("Drag a bounding box"),
                tr("Drag from the centre, or type the centre and size"),
            ],
            app.canvas.shapes.circle_mode as usize,
        );
        if let Some(i) = c {
            app.canvas.shapes.circle_mode = i == 1;
            app.canvas.dyn_in = None;
        }
        if app.canvas.shapes.circle_mode {
            ui.add_space(8.0);
            let (c, _) = crate::zoomcard::seg2(
                ui,
                [tr("Radius"), tr("Diameter")],
                ["", ""],
                app.canvas.shapes.circle_diam as usize,
            );
            if let Some(i) = c {
                app.canvas.shapes.circle_diam = i == 1;
                app.canvas.dyn_in = None;
            }
        }
    }
    if app.canvas.mode == Mode::Trim {
        let (c, _) = crate::zoomcard::seg2(
            ui,
            [tr("Trim"), tr("Extend")],
            [
                tr("Remove the part of a shape between the nearest crossings"),
                tr("Run the end of an open line on to the next shape"),
            ],
            app.canvas.shapes.trim_extend as usize,
        );
        if let Some(i) = c {
            app.canvas.shapes.trim_extend = i == 1;
        }
    }
    if app.canvas.mode == Mode::Rect {
        crate::widgets::check(
            ui,
            &mut app.canvas.shapes.rounded_rectangles,
            tr("Rounded corners"),
        );
        if !app.canvas.shapes.rounded_rectangles {
            return;
        }
        ui.label(tr("Radius"));
        ui.add_space(6.0);
        crate::widgets::len(
            ui,
            [56.0, 24.0],
            &mut app.canvas.shapes.rect_radius,
            0.01,
            500.0,
            0.1,
            2,
            "",
        );
        ui.add_space(2.0);
        ui.weak(crate::widgets::len_unit(ui));
    }
}

impl App {
    /// Reserve the whole row before splitting the view. Neither a split nor a change
    /// of mode can squeeze the zoom controls out of the drawing.
    pub(crate) fn drawing_docks(&mut self, root: &mut Ui) -> (Rect, Rect) {
        let ctx = root.ctx().clone();
        self.operation_shortcuts(&ctx);
        let show = self.ui.overlay().is_none() && !self.ui.win.tools && !self.ui.win.machines;
        // The Align button sets this again while it is drawn; a rect from an earlier context row would misplace the popover.
        self.tools.host.anchor = None;
        if !show || self.canvas.node_edit.is_none() || self.canvas.tab_edit.is_some() {
            self.clear_simplify();
        }
        let frame = crate::bar_frame(&ctx, self.ui.theme.header());
        let h = crate::theme::button::LARGE.max(root.spacing().interact_size.y);
        let row = egui::Panel::top("drawing_context")
            .resizable(false)
            .exact_size(h + 4.)
            .frame(frame.inner_margin(egui::Margin::symmetric(5, 1)))
            .show(root, |ui| {
                if show {
                    ui.horizontal_centered(|ui| self.context_row(ui));
                }
            });
        let rail = egui::Panel::left("drawing_modes")
            .resizable(false)
            .exact_size(40.)
            .frame(frame.inner_margin(1.))
            .show(root, |ui| {
                if !show {
                    return;
                }
                let large = ui.available_height()
                    >= tools::TOOLS.len() as f32 * crate::theme::button::LARGE + 6.;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.vertical_centered(|ui| {
                        let mut group = 0;
                        for t in tools::TOOLS {
                            if t.group != group {
                                group = t.group;
                                ui.add_space(6.);
                            }
                            let selected = self.canvas.mode == t.mode;
                            let r = ui
                                .push_id(t.id, |ui| {
                                    if large {
                                        icon_button(ui, t.icon, selected, true, tr(t.tip))
                                    } else {
                                        crate::icons::small_toggle_button(
                                            ui,
                                            t.icon,
                                            selected,
                                            tr(t.tip),
                                        )
                                    }
                                })
                                .inner;
                            if r.clicked() {
                                if t.mode == Mode::Select {
                                    self.choose_tool(Mode::Select);
                                } else {
                                    self.run_action(&ctx, t.action);
                                }
                            }
                        }
                    });
                });
            });
        crate::tour::note(&ctx, "tools", rail.response.rect);
        (row.response.rect, rail.response.rect)
    }

    fn context_row(&mut self, ui: &mut Ui) {
        let frac = self.canvas.scale
            / crate::zoomcard::actual_scale(
                crate::zoomcard::display_dpi(ui.ctx(), self.ui.prefs.display_dpi),
                ui.ctx().pixels_per_point(),
            );
        let btn = crate::theme::button::MEDIUM;
        let pct = (54. * crate::theme::text_scale(ui.ctx())).round();
        let available = ui.available_size();
        let w = (available.x - 3. * btn - pct - 3. * 3. - ui.spacing().item_spacing.x).max(0.);
        ui.allocate_ui_with_layout(
            Vec2::new(w, available.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                ui.set_min_width(w);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.spacing_mut().item_spacing.x = 4.;
                if self.canvas.tab_edit.is_some() {
                    tab_bar(ui, self);
                } else if self.canvas.node_edit.is_some() {
                    crate::editpoints::context(ui, self);
                } else if self.canvas.rotate_mode
                    && self.ui.canvas_policy().move_shapes
                    && self.canvas.mode == Mode::Select
                    && !self.doc.selection().is_empty()
                    && self.sel_info().fixed.is_none()
                {
                    rotate_field(ui, self);
                    // Turning a shape inside a group must not hide the way out of the group.
                    if self.part_edit_title().is_some() {
                        ui.separator();
                        self.part_done(ui);
                    }
                } else {
                    if let Some(title) = self.part_edit_title() {
                        self.path_to_group(ui, &title);
                        self.part_done(ui);
                    } else {
                        let info = self.sel_info();
                        let title = if self.canvas.mode == Mode::Select && info.obj_count > 0 {
                            info.counted()
                        } else {
                            tr(action(tools::of(self.canvas.mode).action).label).to_owned()
                        };
                        caption(ui, &title, (w * 0.35).min(200.));
                    }
                    match self.canvas.mode {
                        Mode::Point | Mode::Polygon | Mode::Rect | Mode::Ellipse | Mode::Trim => {
                            let needed = match self.canvas.mode {
                                Mode::Point => 570.,
                                Mode::Polygon => 440.,
                                Mode::Ellipse => 380.,
                                _ => 240.,
                            } * crate::theme::text_scale(ui.ctx());
                            // the width these options had when they were last drawn in the row: longer in some languages, and
                            // wider in inches
                            let s = &self.canvas.shapes;
                            let id = egui::Id::unique((
                                "tool_options_width",
                                std::mem::discriminant(&self.canvas.mode),
                                (s.poly_star, s.point_grid, s.point_ring),
                                (s.rounded_rectangles, s.circle_mode),
                                (self.ui.disp_in, self.ui.frac_in),
                                (self.ui.mm_dec, self.ui.inch_dec),
                                patiocnc_core::i18n::language(),
                                crate::theme::text_scale(ui.ctx()).to_bits(),
                            ));
                            let drawn = ui.data(|d| d.get_temp(id)).unwrap_or(0.0_f32);
                            let room = ui.available_width();
                            if room >= needed.max(drawn) {
                                let left = ui.cursor().left();
                                tool_options_bar(ui, self);
                                // (not `min_rect`: that was set to the whole row)
                                let drawn = ui.cursor().left() - ui.spacing().item_spacing.x - left;
                                ui.data_mut(|d| d.insert_temp(id, drawn));
                                if drawn > room {
                                    ui.ctx().request_repaint();
                                }
                            } else {
                                crate::csd::overflow(ui, |ui| {
                                    ui.set_max_width(580.);
                                    ui.horizontal_wrapped(|ui| tool_options_bar(ui, self));
                                });
                            }
                        }
                        Mode::Select
                            if self.ui.step == patiocnc_core::workflow::Step::Operations =>
                        {
                            self.operation_actions(ui)
                        }
                        Mode::Select | Mode::Node => self.modify_actions(ui),
                        _ => {}
                    }
                }
            },
        );
        self.canvas.zoom_act =
            crate::zoomcard::row(ui, "zoomcard2d", frac, true, Vec2::splat(btn), pct, 3.);
    }

    fn modify_actions(&mut self, ui: &mut Ui) {
        use crate::app::actions::ActionId::{Align, Array, Combine, Corners, Offset};
        use crate::app::ToolWin;

        let ids = [Combine, Align, Corners, Offset, Array];
        let labels = ids.map(|id| match action(id).tool {
            Some(_) if id == Corners => tr("Fillet"),
            Some(d) => tr(d.title),
            None => tr("Array and copy"),
        });
        let (slots, spare) = visible_actions(ui, &labels);
        // Keep familiar icons when they fit without costing an action its place.
        let icon_size = crate::theme::button::SMALL;
        let gap = ui.spacing().item_spacing.x;
        let icons = slots == ids.len() && spare >= (icon_size + gap) * slots as f32;
        for (&id, label) in ids[..slots].iter().zip(labels) {
            let a = action(id);
            let (win, icon, tip) = match a.tool {
                Some(d) => (ToolWin::Shape(d.id), crate::icons::of_tool(d.id), tr(d.button.unwrap_or(d.title))),
                None => (ToolWin::Array, Some(Icon::Array), tr("Array and copy: rows and columns, a circle of copies, or a spacing along a line")),
            };
            let open = self.tool_window_open(win);
            let why = (a.why)(self);
            let button = if let Some(icon) = icon.filter(|_| icons) {
                let symbol = egui::Atom::paint(Vec2::splat(icon_size), move |ui, args| {
                    crate::icons::paint_icon(
                        ui.painter(),
                        icon,
                        args.rect.center(),
                        args.fallback_text_color,
                        crate::theme::icon::SMALL,
                    );
                });
                egui::Button::new((symbol, label)).gap(gap)
            } else {
                egui::Button::new(label)
            };
            let r = ui
                .add_enabled(why.is_none(), button.selected(open))
                .on_disabled_hover_text(why.unwrap_or_default())
                .on_hover_text(tip);
            if crate::app::blocked::tried(&r) {
                self.run_action(ui.ctx(), id); // says why not
            }
            if r.clicked() {
                if open {
                    self.toggle_tool_window(win);
                } else {
                    self.run_action(ui.ctx(), id);
                }
            }
            if id == Align && self.tool_window_open(win) {
                self.tools.host.anchor = Some(r.rect);
            }
        }
        let hidden = &ids[slots..];
        if !hidden.is_empty() {
            let more = crate::csd::overflow(ui, |ui| {
                for &id in hidden {
                    self.menu_item(ui, id);
                }
            });
            // A menu item vanishes on click. Anchor Align to the persistent button instead.
            if hidden.contains(&Align) && self.tools.host.is_open(patiocnc_core::tools::align::ID) {
                self.tools.host.anchor = Some(more);
            }
        }
    }

    /// The way to the opened group, *Drawing › Outer › Inner*: a click on one above it goes back there, as Done would. A name is cut
    /// only when the row has no room for all of them beside Done and the button for the actions that do not fit.
    fn path_to_group(&mut self, ui: &mut Ui, title: &str) {
        let mut above: Vec<String> = (self.open_groups().iter()).map(|n| n.to_string()).collect();
        above.pop();
        above.insert(0, tr("Drawing").into());
        let gap = ui.spacing().item_spacing.x;
        let done = crate::csd::text_w(ui, tr("Done")).ceil() + 2. * ui.spacing().button_padding.x;
        let kept = done + 2. * gap + crate::theme::button::LARGE;
        let marks = above.len() as f32 * (crate::csd::text_w(ui, "\u{203a}").ceil() + 2. * gap);
        let room = (ui.available_width() - kept - marks).max(0.);
        let wanted = crate::csd::text_w(ui, title).ceil() + 2.;
        let widths: Vec<f32> = (above.iter())
            .map(|n| crate::csd::text_w(ui, n).ceil())
            .collect();
        let most = longest(&widths, (room - wanted).max(room * 0.4));
        let mut to = None;
        for (depth, name) in above.iter().enumerate() {
            let shown = crate::widgets::elide_text(ui, name, most);
            let tip = tr("Close the groups inside this one and keep their changes");
            if ui.link(shown).on_hover_text(tip).clicked() {
                to = Some(depth);
            }
            ui.weak("\u{203a}");
        }
        let left = (ui.available_width() - kept).max(0.);
        caption(ui, title, wanted.min(left));
        if let Some(depth) = to {
            let _ = self.close_groups_to(depth);
        }
    }

    /// Done for the group being edited: closes it and keeps its changes, like Esc.
    fn part_done(&mut self, ui: &mut Ui) {
        if ui
            .button(tr("Done"))
            .on_hover_text(tr("Close the group and keep its changes (Esc)"))
            .clicked()
        {
            let _ = self.finish_part_edit();
        }
    }

    fn operation_actions(&mut self, ui: &mut Ui) {
        let d = self.doc.data();
        let tabs = d
            .ops
            .iter()
            .find(|o| Some(o.id) == d.act && o.p.tabs && o.p.tab_pts.is_some())
            .map(|o| o.id);
        let start = crate::startpt::target_with_reason(self);
        let labels = [tr("Place tabs"), tr("Start point")];
        let (slots, _) = visible_actions(ui, &labels);
        let mut draw = |ui: &mut Ui, index: usize| {
            let button = egui::Button::new(labels[index]);
            if index == 0 {
                if ui.add_enabled(tabs.is_some(),button)
                    .on_disabled_hover_text(tr("Automatic spaces the tabs evenly; manual lets you put each one where you want it"))
                    .on_hover_text(tr("Click on the outline in the drawing to add tabs; drag to move them, right-click to remove")).clicked(){
                    if let Some(id) = tabs {
                        // Keep Done accessible on narrow windows. Revealing the inspector
                        // here would cover the context row with an overlay.
                        self.ui.op_sel.clear();
                        self.ui.op_sel.insert(id);
                        self.ui.inspector = None;
                        self.canvas.tab_edit = Some(id);
                    }
                    return true;
                }
            } else if ui
                .add_enabled(start.is_ok(), button)
                .on_disabled_hover_text(start.err().map(tr).unwrap_or_default())
                .on_hover_text(tr(
                    "Start point: drag along the outline to move it, double-click for automatic",
                ))
                .clicked()
            {
                if let Some([x, y]) = start.ok().and_then(|id| crate::startpt::position(self, id)) {
                    let c = central_rect(ui.ctx()).size() * 0.5;
                    self.canvas.offset = c - Vec2::new(x as f32, -(y as f32)) * self.canvas.scale;
                    self.canvas.view_touched = true;
                }
                return true;
            }
            false
        };
        for index in 0..slots {
            draw(ui, index);
        }
        if slots < labels.len() {
            crate::csd::overflow(ui, |ui| {
                for k in slots..labels.len() {
                    if draw(ui, k) {
                        ui.close();
                    }
                }
            });
        }
    }
}

fn caption(ui: &mut Ui, title: &str, width: f32) {
    ui.add_sized(
        [width, ui.spacing().interact_size.y],
        egui::Label::new(title).truncate(),
    )
    .on_hover_text(title);
}

/// The width that names may have at most, so that together they take no more than `room`: the short ones keep theirs.
fn longest(widths: &[f32], room: f32) -> f32 {
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut room = room;
    for (i, w) in sorted.iter().enumerate() {
        let share = room / (sorted.len() - i) as f32;
        if *w > share {
            return share;
        }
        room -= w;
    }
    f32::INFINITY
}

/// Keep the longest prefix that fits, reserving room for overflow only if needed.
fn visible_actions(ui: &Ui, labels: &[&str]) -> (usize, f32) {
    let mut remaining = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    for (i, label) in labels.iter().enumerate() {
        let width = crate::csd::text_w(ui, label).ceil() + 2. * ui.spacing().button_padding.x;
        let reserve = if i + 1 == labels.len() {
            0.
        } else {
            gap + crate::theme::button::LARGE
        };
        if width + reserve > remaining {
            return (i, remaining);
        }
        remaining -= width + gap;
    }
    (labels.len(), remaining + gap)
}

/// The right-click menu of the selection: the commands used most while shapes are selected, the same names as in the menus.
/// Commands that do not apply are left out, not greyed.
/// Where a menu opened at `at` goes so that all of it stays inside the drawing area (the room the side panels and the bars leave, where
/// egui keeps such menus): up from `at` when there is no room under it, to the left of `left_x` when there is none on the right (a submenu
/// flips to the other side of its row), and never past the area's top or left edge. The menu's size is the one it had in the last frame
/// (it does not change while it is open); before that, egui keeps it inside.
fn menu_pos(ctx: &egui::Context, id: egui::Id, at: Pos2, left_x: f32, up_y: f32) -> Pos2 {
    let Some(size) = ctx.memory(|m| m.area_rect(id)).map(|r| r.size()) else {
        return at;
    };
    let screen = super::central_rect(ctx);
    let x = if at.x + size.x > screen.right() {
        left_x - size.x
    } else {
        at.x
    };
    let y = if at.y + size.y > screen.bottom() {
        up_y - size.y
    } else {
        at.y
    };
    Pos2::new(x.max(screen.left()), y.max(screen.top()))
}

/// A row that opens a small menu of choices at its right (a drawn arrow marks it: the glyph is not in the font); returns the choice clicked.
pub(super) fn submenu(
    ctx: &egui::Context,
    ui: &mut Ui,
    key: &str,
    label: &str,
    items: &[&str],
) -> Option<usize> {
    let m = ui.add(egui::Button::new(label));
    let (r, c) = (m.rect, ui.visuals().widgets.inactive.fg_stroke.color);
    let (x, y) = (r.right() - 10.0, r.center().y);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(x - 3.0, y - 4.0),
            Pos2::new(x - 3.0, y + 4.0),
            Pos2::new(x + 2.5, y),
        ],
        c,
        Stroke::NONE,
    ));
    let sub_id = egui::Id::unique(("sub_open", key));
    let mut open =
        ctx.data(|d| d.get_temp::<bool>(sub_id)).unwrap_or(false) || m.hovered() || m.clicked();
    if std::env::var("PATIOCNC_SUBMENU").is_ok_and(|v| v == key) {
        open = true;
    } // for screenshots
    let mut chosen = None;
    if open {
        let w = items
            .iter()
            .map(|s| crate::panels::tw(ui, s))
            .fold(0.0_f32, f32::max)
            + 28.0;
        let sub_area = egui::Id::unique(("sub_area", key));
        // on the right of its row, or on the left when the window has no room there; its last row level with this one when it would run
        // off the bottom
        let at = menu_pos(
            ctx,
            sub_area,
            Pos2::new(r.right() - 2.0, r.top() - 6.0),
            r.left() + 2.0,
            r.bottom() + 6.0,
        );
        let sub = egui::Area::new(sub_area)
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    {
                        let w = &mut ui.style_mut().visuals.widgets;
                        w.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                        w.inactive.bg_stroke = egui::Stroke::NONE;
                    }
                    // a justified column takes all the width it is offered: give it just enough
                    ui.set_width(w.max(100.0));
                    let high = super::central_rect(ctx).height() * 0.7;
                    egui::ScrollArea::vertical()
                        .max_height(high)
                        .show(ui, |ui| {
                            ui.with_layout(
                                egui::Layout::top_down_justified(egui::Align::LEFT),
                                |ui| {
                                    for (i, t) in items.iter().enumerate() {
                                        if ui.button(*t).clicked() {
                                            chosen = Some(i);
                                        }
                                    }
                                },
                            );
                        });
                });
            });
        let at = ctx.input(|i| i.pointer.hover_pos());
        open = at.is_some_and(|p| {
            r.expand(1.0).contains(p) || sub.response.rect.expand(2.0).contains(p)
        });
    }
    ctx.data_mut(|d| d.insert_temp(sub_id, open));
    chosen
}

pub(super) fn selection_menu(ctx: &egui::Context, app: &mut App) {
    let Some(pos) = app.canvas.ctx_menu else {
        return;
    };
    // the menu rows below are right-click rows for the usage recorder
    let _surface = crate::usage::MenuSurface::enter(patiocnc_core::usage::Surface::RightClick);
    if app.doc.selection().is_empty() || app.canvas.mode != Mode::Select {
        app.canvas.ctx_menu = None;
        return;
    }
    use crate::app::ToolWin;
    let locked = app.sel_locked();
    let mut close = false;
    // opened at the pointer, down and to the right; up and to the left of it where the window has no room
    let menu_id = egui::Id::unique("selection_menu");
    let at = menu_pos(ctx, menu_id, pos, pos.x, pos.y);
    let area = egui::Area::new(menu_id)
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.set_min_width(190.0);
                // plain rows like the menu bar's menus: no frame, the whole row is the button
                {
                    let w = &mut ui.style_mut().visuals.widgets;
                    w.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                    w.inactive.bg_stroke = egui::Stroke::NONE;
                }
                ui.set_width(ui.min_rect().width().max(190.0));
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    // the rows that are actions of the action list (`app::actions`); a row that does not apply is left out
                    use crate::app::actions::{action, ActionId as A};
                    let row = |ui: &mut Ui, label: &str, key: &str| {
                        ui.add(egui::Button::new(label).shortcut_text(key))
                            .clicked()
                    };
                    let fits = |app: &App, id| (action(id).why)(app).is_none();
                    for id in [
                        A::Duplicate,
                        A::DuplicateLinked,
                        A::Delete,
                        A::Rename,
                        A::Group,
                        A::Ungroup,
                        A::Unlink,
                        A::EditGroup,
                        A::SkipCut,
                    ] {
                        if fits(app, id) && app.menu_item(ui, id) {
                            close = true;
                        }
                    }
                    ui.separator();
                    let whole = !locked && fits(app, A::MirrorX);
                    if whole {
                        let short = |id| tr(action(id).short.unwrap_or(action(id).label));
                        let mirrors = [A::MirrorX, A::MirrorY, A::MirrorCopyX, A::MirrorCopyY];
                        if let Some(k) =
                            submenu(ctx, ui, "mirror", tr("Mirror"), &mirrors.map(short))
                        {
                            app.run_action_from(
                                ctx,
                                mirrors[k],
                                patiocnc_core::usage::Surface::RightClick,
                            );
                            close = true;
                        }
                    }
                    // with more than one layer: move the selection to one of them, shapes in groups too
                    let data = app.doc.data();
                    let layers = data.all_layers();
                    let selected: Vec<_> = app.doc.selection().iter().copied().collect();
                    if layers.len() > 1 {
                        let unit = patiocnc_core::objects::layer_move_sources(data, &selected);
                        if let Err(why) = unit {
                            app.blocked_entry(ui, tr("Move to layer"), tr(why));
                        } else if let Ok(unit) = unit {
                            let current = (data.loops.iter())
                                .chain(data.parts.iter().flat_map(|p| &p.loops))
                                .filter(|l| unit.contains(&l.id))
                                .map(|l| data.layer_of(l));
                            let mut current = current.peekable();
                            let first = current.peek().copied();
                            let single = first.filter(|id| current.all(|other| other == *id));
                            let choices: Vec<_> = layers
                                .iter()
                                .filter(|l| {
                                    Some(l.id) != single
                                        && patiocnc_core::objects::layer_accepts_objects(data, l.id)
                                })
                                .collect();
                            let names: Vec<_> = choices.iter().map(|l| l.name.as_str()).collect();
                            if !names.is_empty() {
                                if let Some(k) =
                                    submenu(ctx, ui, "layer", tr("Move to layer"), &names)
                                {
                                    app.move_selection_to_layer(choices[k].id);
                                    close = true;
                                }
                            }
                        }
                    }
                    if patiocnc_core::sheets::several(app.doc.data()) {
                        close |= super::sheets::move_to(ctx, ui, app);
                    }
                    if whole && app.menu_item(ui, A::Align) {
                        close = true;
                    }
                    if let Some(arr_id) =
                        patiocnc_core::arrays::array_of(app.doc.data(), app.doc.selection())
                            .map(|g| g.id)
                    {
                        if row(ui, tr("Edit grid array\u{2026}"), "") {
                            app.open_tool_window(ToolWin::Array);
                            close = true;
                        }
                        if row(ui, tr("Flatten grid array"), "") {
                            app.flatten_array(arr_id);
                            close = true;
                        }
                        if row(ui, tr("Remove grid array"), "") {
                            app.remove_array(arr_id);
                            close = true;
                        }
                    } else if app.menu_item(ui, A::Array) {
                        close = true;
                    }
                    ui.separator();
                    if app.menu_item(ui, A::Offset) {
                        close = true;
                    }
                    if (crate::app::actions::action(A::Corners).why)(app).is_none()
                        && app.menu_item(ui, A::Corners)
                    {
                        close = true;
                    }
                    if (crate::app::actions::action(A::Combine).why)(app).is_none()
                        && app.menu_item(ui, A::Combine)
                    {
                        close = true;
                    }
                    if app.doc.selection().len() == 1 || app.closed_selection() > 0 {
                        ui.separator();
                    }
                    if app.doc.selection().len() == 1 && app.menu_item(ui, A::ToolNode) {
                        close = true;
                    }
                    if app.closed_selection() > 0 && app.menu_item(ui, A::GenRelief) {
                        close = true;
                    }
                });
            });
        });
    // a click anywhere else, or Esc, closes it
    let sub_rect = ["mirror", "layer", "sheet"]
        .iter()
        .filter_map(|k| ctx.memory(|m| m.area_rect(egui::Id::unique(("sub_area", *k)))))
        .reduce(|a, b| a.union(b));
    let outside = ctx.input(|i| i.pointer.any_pressed())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
            !area.response.rect.contains(p) && !sub_rect.is_some_and(|r| r.contains(p)) && p != pos
        });
    if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.canvas.ctx_menu = None;
    }
}
