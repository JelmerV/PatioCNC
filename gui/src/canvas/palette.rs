//! The tool palette, the options bar under it, and the overlays (zoom card, hint line).
use super::*;
use patiocnc_core::i18n::tr;

pub(super) fn tool_options_bar(ctx: &egui::Context, app: &mut App, rect: Rect) {
    if !matches!(
        app.canvas.mode,
        Mode::Point | Mode::Polygon | Mode::Rect | Mode::Ellipse | Mode::Trim
    ) || app.canvas.tab_edit.is_some()
        || app.canvas.node_edit.is_some()
    {
        return;
    }
    let _bar = egui::Area::new(egui::Id::unique("tool_options"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min + Vec2::new(10.0, 62.0 + app.canvas.palette_extra))
        .show(ctx, |ui| {
            crate::theme::components::floating_bar(ui)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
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
                            ui.label(tr("Corner radius"));
                            ui.add_space(6.0);
                            crate::widgets::len(
                                ui,
                                [56.0, 24.0],
                                &mut app.canvas.shapes.rect_radius,
                                0.0,
                                500.0,
                                0.1,
                                2,
                                "",
                            );
                            ui.add_space(2.0);
                            ui.weak(crate::widgets::len_unit(ui));
                        }
                    });
                });
        });
    app.canvas.bars_bottom = app.canvas.bars_bottom.max(_bar.response.rect.bottom());
}

// ------------------------------------------------------------------- overlays

/// A thin vertical divider as tall as the buttons (a Separator would stretch the whole area).
pub(super) fn palette_divider(ui: &mut Ui) {
    let (sep, _) = ui.allocate_exact_size(Vec2::new(8.0, 36.0), egui::Sense::hover());
    ui.painter().line_segment(
        [
            sep.center_top() + Vec2::new(0.0, 6.0),
            sep.center_bottom() - Vec2::new(0.0, 6.0),
        ],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

/// One group of palette buttons: 0 Select and Edit points, 1 the drawing tools, 2 modify the selection, 3 undo and redo.
pub(super) fn palette_group(ui: &mut Ui, app: &mut App, g: usize, fillet: bool) {
    let tools: &[(Mode, Icon, &str)] = match g {
        0 => &[(Mode::Select, Icon::Select, tr("Select / move (V)")), (Mode::Node, Icon::Node, tr("Edit points (N)"))],
        1 => &[(Mode::Line, Icon::Line, tr("Line / polyline (L)")), (Mode::Rect, Icon::Rect, tr("Rectangle (R, Shift = square, Alt = from centre)")), (Mode::Ellipse, Icon::Ellipse, tr("Ellipse / circle (E, Shift = circle, Alt = from centre)")), (Mode::Polygon, Icon::Polygon, tr("Polygon or star (P)")), (Mode::Point, Icon::Point, tr("Drill point (D): click to place, use with a Drill operation")), (Mode::Text, Icon::Text, tr("Text (T)")), (Mode::Measure, Icon::Measure, tr("Measure (M): click two points to see the distance and angle")), (Mode::Trim, Icon::Trim, tr("Trim and extend (X): click the part of a line to remove, or switch to Extend to run a line out to the next shape"))],
        _ => &[],
    };
    for &(m, icon, tip) in tools {
        if icon_button(ui, icon, app.canvas.mode == m, true, tip).clicked() {
            set_mode(app, m);
        }
    }
    if g == 2 {
        if crate::icons::icon_button_why(
            ui,
            Icon::Combine,
            app.tools.combine.open,
            patiocnc_core::why::combine(app.doc.data(), app.doc.selection()).map(tr),
            tr("Combine the selected shapes: union, subtract, intersect, exclude"),
        )
        .clicked()
        {
            app.toggle_tool_window(crate::app::ToolWin::Combine);
        }
        if crate::align::button(ui, &app.doc, &mut app.tools.align) {
            app.open_tool_window(crate::app::ToolWin::Align);
        }
        // only offered when the selection has a corner to round (not for circles and ellipses)
        if crate::icons::icon_button_why(ui, Icon::Fillet, app.tools.corners.open, patiocnc_core::why::corners(app.doc.data(), app.doc.selection(), fillet).map(tr), tr("Round or bevel the corners of the selected shapes: fillet and chamfer (select a shape with corners)")).clicked() { app.toggle_tool_window(crate::app::ToolWin::Corners); }
        if crate::icons::icon_button_why(
            ui,
            Icon::Offset,
            app.tools.offset.open,
            patiocnc_core::why::offset(app.doc.data(), app.doc.selection()).map(tr),
            tr("Offset: a copy of the selection grown or shrunk by a distance"),
        )
        .clicked()
        {
            app.toggle_tool_window(crate::app::ToolWin::Offset);
        }
        if crate::icons::icon_button_why(
            ui,
            Icon::Array,
            app.tools.array.open,
            patiocnc_core::why::selection(app.doc.data(), app.doc.selection()).map(tr),
            tr("Array and copy: rows and columns, a circle of copies, or a spacing along a line"),
        )
        .clicked()
        {
            app.toggle_tool_window(crate::app::ToolWin::Array);
        }
    }
    if g == 3 {
        let undo_tip =
            match app
                .doc
                .history()
                .next_label(app.doc.data(), crate::app::Scope::Drawing, true)
            {
                Some(l) => patiocnc_core::i18n::tr_f(
                    "Undo drawing change: {step} (Edit menu: undo anything)",
                    &[("step", &l)],
                ),
                None => tr("Undo drawing change (Edit menu: undo anything)").to_string(),
            };
        let redo_tip =
            match app
                .doc
                .history()
                .next_label(app.doc.data(), crate::app::Scope::Drawing, false)
            {
                Some(l) => patiocnc_core::i18n::tr_f(
                    "Redo drawing change: {step} (Edit menu: redo anything)",
                    &[("step", &l)],
                ),
                None => tr("Redo drawing change (Edit menu: redo anything)").to_string(),
            };
        if crate::icons::icon_button_why(
            ui,
            Icon::Undo,
            false,
            patiocnc_core::why::drawing_step(app.doc.history(), true).map(tr),
            &undo_tip,
        )
        .clicked()
        {
            app.do_undo_drawing();
        }
        if crate::icons::icon_button_why(
            ui,
            Icon::Redo,
            false,
            patiocnc_core::why::drawing_step(app.doc.history(), false).map(tr),
            &redo_tip,
        )
        .clicked()
        {
            app.do_redo_drawing();
        }
    }
}

pub(super) fn overlays(ctx: &egui::Context, app: &mut App, rect: Rect, zoom_frac: f32) {
    app.canvas.canvas_right = rect.right();
    app.canvas.canvas_left = rect.left();
    // tool palette
    let pal = egui::Area::new(egui::Id::unique("palette"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min + Vec2::new(10.0, 10.0))
        .show(ctx, |ui| {
            // a narrow canvas wraps the palette onto a second row instead of running under the side panel
            ui.set_max_width((rect.width() - 28.0 - crate::zoomcard::CARD_W - 12.0).max(240.0));
            crate::theme::components::floating_bar(ui)
                .inner_margin(4.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                    // groups: Select and Edit points | the drawing tools | modify the selection | undo and redo. A row breaks only between groups.
                    let avail = ui.available_width();
                    let fillet = app.selection_has_corners();
                    let n_mod = 5.0;
                    let widths = [
                        2.0 * 36.0 + 2.0,
                        7.0 * 36.0 + 12.0,
                        n_mod * 36.0 + (n_mod - 1.0) * 2.0,
                        2.0 * 30.0 + 2.0,
                    ];
                    let mut rows: Vec<Vec<usize>> = vec![vec![]];
                    let mut used = 0.0_f32;
                    for (g, w) in widths.iter().enumerate() {
                        let first = rows.last().is_some_and(|r| r.is_empty());
                        let need = *w + if first { 0.0 } else { 12.0 };
                        if !first && used + need > avail {
                            rows.push(vec![]);
                            used = 0.0;
                        }
                        used += if rows.last().is_some_and(|r| r.is_empty()) {
                            *w
                        } else {
                            need
                        };
                        if let Some(r) = rows.last_mut() {
                            r.push(g);
                        }
                    }
                    for row in rows {
                        ui.horizontal(|ui| {
                            for (i, g) in row.into_iter().enumerate() {
                                if i > 0 {
                                    palette_divider(ui);
                                }
                                palette_group(ui, app, g, fillet);
                            }
                        });
                    }
                });
        });
    // the bars under the palette move down when it wraps (46 px is one row)
    crate::tour::note(ctx, "tools", pal.response.rect);
    app.canvas.palette_extra = (pal.response.rect.height() - 46.0).max(0.0);
    // where the tool dialogs open: under the palette and whatever option bar is showing, at the same left edge
    app.canvas.bars_bottom = pal.response.rect.bottom();
    // the zoom card never moves: top right, level with the first palette row (the palette leaves room for it)
    let card_y = rect.top() + 10.0;
    let (zact, _) = crate::zoomcard::show(
        ctx,
        "zoomcard2d",
        egui::Order::Middle,
        Pos2::new(rect.right() - 10.0, card_y),
        zoom_frac,
    );
    if zact.is_some() {
        app.canvas.zoom_act = zact;
    }
    tool_options_bar(ctx, app, rect);
    if app.canvas.tab_edit.is_some() {
        tab_bar(ctx, app, rect);
    } else if app.canvas.node_edit.is_some() { /* the Edit points window */
    } else {
        selection_bar(ctx, app, rect);
    }
    // hint line
    let hint = if app.canvas.node_edit.is_some() {
        tr("Drag a point \u{b7} click an edge to add one \u{b7} Del removes")
    } else if app.canvas.tab_edit.is_some() {
        tr("Click an outline to add a tab \u{b7} right-click removes one")
    } else {
        match app.canvas.mode {
        Mode::Select if app.selected_text().is_some() => tr("Double-click: edit the text \u{b7} drag to move \u{b7} Right-drag: pan"),
        Mode::Select => tr("Box →: enclosed · Box ←: touched · Shift-click: add/remove · Right-drag: pan"),
        Mode::Node => tr("Click a shape to edit its points"),
        Mode::Line => tr("Click points \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} Enter ends \u{b7} C closes \u{b7} Esc cancels"),
        Mode::Rect | Mode::Ellipse | Mode::Point | Mode::Polygon => draw_hint(app),
        Mode::Text => tr("Type the text, then click where it starts \u{b7} Alt or Ctrl: no snapping"),
        Mode::Measure => tr("Click two points \u{b7} Shift locks to X or Y \u{b7} Alt or Ctrl: no snapping \u{b7} Esc clears"),
        Mode::Trim => if app.canvas.shapes.trim_extend { tr("Click near an open end to run it on to the next shape") } else { tr("Click the part to remove, up to the nearest crossings") },
    }
    };
    // while something is dragged, the keys that change the drag
    let dragging = match app.canvas.drag {
        Drag::Move { .. } => Some(tr(
            "Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping",
        )),
        Drag::Rotate { .. } => Some(tr("Shift: turn in steps of 15°")),
        Drag::Resize { .. } => Some(tr(
            "Shift: keep proportions \u{b7} Alt: from the centre \u{b7} Ctrl: no snapping",
        )),
        Drag::Pivot { .. } | Drag::Clamp { .. } | Drag::Relief { .. } | Drag::Backdrop { .. } => {
            Some(tr(
                "Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping",
            ))
        }
        Drag::BackdropSize { .. } => Some(tr(
            "The picture keeps its proportions \u{b7} Alt or Ctrl: no snapping",
        )),
        Drag::Draw { .. } => Some(draw_hint(app)),
        _ => None,
    };
    let dragging = dragging.or_else(|| {
        matches!(app.canvas.node_drag, NodeDrag::Move { .. })
            .then(|| tr("Shift: only horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping"))
    });
    let hint = dragging.unwrap_or(hint);
    if app.tools.trace.open || app.tools.clean.open {
        return;
    } // a dialog covers that part of the canvas
    let hint = if app.tools.array.open && app.tools.array.picking {
        tr("Click the line or curve the copies should follow")
    } else {
        hint
    };
    let hint = if app.canvas.dyn_in.is_some() {
        tr("Typing values: Enter confirms \u{b7} Tab next field \u{b7} Esc cancels")
    } else {
        hint
    };
    // the navigation hint (selecting, moving, panning) can be hidden in Preferences; a tool's instructions always show
    let nav = matches!(app.canvas.mode, Mode::Select)
        && app.canvas.node_edit.is_none()
        && app.canvas.tab_edit.is_none()
        && !(app.tools.array.open && app.tools.array.picking)
        && app.canvas.dyn_in.is_none();
    if nav && dragging.is_none() && !app.ui.show_hints {
        return;
    }
    egui::Area::new(egui::Id::unique("hint"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(rect.left_bottom() + Vec2::new(12.0, -28.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_max_width((rect.width() - 24.0).max(120.0));
            // wrapped onto more lines in a narrow window, as in the 3D view (it grows upwards from the bottom of the drawing)
            ui.add(egui::Label::new(egui::RichText::new(hint).weak()).wrap());
        });
}

/// The hint of a tool that draws by dragging (and of the single drill point): the drag and what each key does to it. Rectangles and
/// ellipses use Alt to draw from the centre, so only Ctrl suspends snapping there.
fn draw_hint(app: &App) -> &'static str {
    let s = &app.canvas.shapes;
    match app.canvas.mode {
        Mode::Rect => tr("Drag to draw \u{b7} Shift: square \u{b7} Alt: from centre \u{b7} Ctrl: no snapping"),
        Mode::Ellipse if s.circle_mode => tr("Drag from the centre \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} or type centre X, Y and size"),
        Mode::Ellipse => tr("Drag a bounding box \u{b7} Shift: circle \u{b7} Alt: from centre \u{b7} Ctrl: no snapping"),
        Mode::Point if s.point_grid => tr("Drag from corner to corner \u{b7} Shift: square \u{b7} Alt or Ctrl: no snapping"),
        Mode::Point if s.point_ring => tr("Drag from the centre to the first hole \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping"),
        Mode::Point => tr("Click to place a drill point \u{b7} Alt or Ctrl: no snapping \u{b7} Grid and Bolt circle above"),
        _ => tr("Drag from the centre to a corner \u{b7} Shift: horizontal, vertical or 45° \u{b7} Alt or Ctrl: no snapping \u{b7} sides above"),
    }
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
fn submenu(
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
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        for (i, t) in items.iter().enumerate() {
                            if ui.button(*t).clicked() {
                                chosen = Some(i);
                            }
                        }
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
                        A::Delete,
                        A::Rename,
                        A::Group,
                        A::Ungroup,
                        A::MakePart,
                        A::EditPart,
                        A::MakeUnique,
                        A::BreakShapes,
                        A::SkipCut,
                    ] {
                        if fits(app, id) && app.menu_item(ui, id) {
                            close = true;
                        }
                    }
                    ui.separator();
                    if !locked {
                        let short = |id| tr(action(id).short.unwrap_or(action(id).label));
                        let mirrors = [A::MirrorX, A::MirrorY, A::MirrorCopyX, A::MirrorCopyY];
                        if let Some(k) =
                            submenu(ctx, ui, "mirror", tr("Mirror"), &mirrors.map(short))
                        {
                            app.run_action(ctx, mirrors[k]);
                            close = true;
                        }
                        // with more than one layer: move the selection to one of them
                        let data = app.doc.data();
                        let layers = data.all_layers();
                        let selected: Vec<_> = app.doc.selection().iter().copied().collect();
                        if layers.len() > 1 {
                            if let Some(unit) =
                                patiocnc_core::objects::layer_move_sources(data, &selected)
                            {
                                let current = data
                                    .loops
                                    .iter()
                                    .filter(|l| unit.contains(&l.id.get()))
                                    .map(|l| data.layer_of(l));
                                let mut current = current.peekable();
                                let first = current.peek().copied();
                                let single = first.filter(|id| current.all(|other| other == *id));
                                let choices: Vec<_> = layers
                                    .iter()
                                    .filter(|l| {
                                        Some(l.id) != single
                                            && patiocnc_core::objects::layer_accepts_objects(
                                                data, l.id,
                                            )
                                    })
                                    .collect();
                                let names: Vec<_> =
                                    choices.iter().map(|l| l.name.as_str()).collect();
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
                        if app.menu_item(ui, A::Align) {
                            close = true;
                        }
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
                    if app.selection_has_corners() && app.menu_item(ui, A::Corners) {
                        close = true;
                    }
                    if app.doc.selection().len() >= 2 && app.menu_item(ui, A::Combine) {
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
    let sub_rect = ["mirror", "layer"]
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
