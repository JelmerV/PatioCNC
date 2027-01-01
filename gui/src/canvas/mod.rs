//! The 2D drawing canvas: view control, drawing tools, selection and keyboard shortcuts.
use crate::app::{App, Drag, Mode, View};
use crate::icons::{icon_button, Icon};
use eframe::egui::{
    self, Color32, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
use patiocnc_core::shapes;
mod backdrop;
mod draw;
mod empty;
mod handles;
mod hint;
mod nodes;
mod palette;
pub(crate) mod placed;
mod press;
mod rulers;
mod shapes_mesh;
pub(crate) mod sheets;
mod snap;
#[cfg(test)]
mod snap_curve_tests;
#[cfg(test)]
mod snap_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) fn rulers_tick_step(scale: f32, k: f64) -> (f64, usize) {
    rulers::tick_step(scale, k)
}
mod interact;
pub(crate) mod overlays;
mod render;
mod tabs;
pub(crate) mod tools;
use self::handles::*;
pub use self::hint::{tool_hint, tool_running, view3d_hint, HINTS};
use self::interact::CanvasFrame;
use self::nodes::*;
pub(crate) use self::press::Held;
use self::render::{sync_textures, RenderPrep};
pub(crate) use self::rulers::RULER;
use self::snap::*;
use self::tabs::*;
pub(crate) use self::tools::{finish_line, on_screen, CurveMarks, CurveMarksKey};

/// Whether Esc belongs to the drawing this frame: a session (tabs, points), an open tool window, a drag, rotate handles or a
/// drawing tool. Those answer Esc before a docked inspector override is dismissed (a floating panel still closes first).
pub fn claims_escape(app: &App) -> bool {
    app.tools.any_open() || works_in_drawing(app)
}

/// [`claims_escape`] without the tool windows.
pub fn works_in_drawing(app: &App) -> bool {
    tools::session(app).is_some()
        || app.canvas.dragging()
        || app.canvas.rotate_mode
        || (app.canvas.mode != Mode::Select && app.ui.canvas_policy().draw)
}

/// Whether this frame's Esc ended the typing in a text field, the search box or a name: egui has let go of the field already. Called
/// every frame, as it remembers when a field had the keyboard.
pub(crate) fn left_text_field(ctx: &egui::Context) -> bool {
    let (id, frame) = (
        egui::Id::unique("text_field_frame"),
        ctx.cumulative_frame_nr(),
    );
    if ctx.text_edit_focused() {
        ctx.data_mut(|d| d.insert_temp(id, frame));
    }
    ctx.input(|i| i.key_pressed(Key::Escape))
        && (ctx.data(|d| d.get_temp::<u64>(id))).is_some_and(|f| frame.saturating_sub(f) <= 1)
}

pub fn handle_keys(ctx: &egui::Context, app: &mut App) {
    // a right-click on the drawing counts as Esc: it is fed in as the key, so every place that listens for Esc answers it
    let clicked = std::mem::take(&mut app.ui.esc_request);
    if clicked {
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: Key::Escape,
                physical_key: Some(Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
        });
    }
    // a drag on the drawing has Esc before anything else, and leaves nothing for the other keys to change
    let dragging = app.canvas.dragging();
    if dragging && ctx.input(|i| i.key_pressed(Key::Escape)) {
        return app.put_drag_back();
    }
    // egui releases focus at the start of Escape's frame. A menu still owns
    // that key until its contents are drawn, including a row's command menu.
    // A right-click is for the drawing, also when it took the keyboard from a field.
    let left_field = left_text_field(ctx) || crate::widgets::numeric_escape(ctx);
    if (left_field && !clicked)
        || ctx.egui_wants_keyboard_input()
        || (ctx.input(|i| i.key_pressed(Key::Escape)) && crate::widgets::any_popup_open(ctx))
    {
        return;
    }
    // the shortcuts of the action list (`app::actions`, run by `App::action_keyboard`) are taken before this; what is left here
    // are the keys that mean something only inside a mode or a drag: Esc, Enter and C while drawing a line, the arrows.
    // While a session runs the action list's plain keys are off, and the session has the keys to itself.
    let esc = ctx.input(|i| i.key_pressed(Key::Escape)) && !crate::objlist::dragging(ctx);
    let mut keys = tools::keys(ctx);
    if dragging {
        keys.retain(|k| {
            !matches!(
                k,
                tools::CanvasKey::Delete | tools::CanvasKey::Arrows { .. }
            )
        });
    }
    // a session (placing tabs, editing points) has the keys to itself: Esc goes one step back in it
    if let Some(s) = tools::session(app) {
        if esc {
            (s.hooks.cancel)(app);
        } else {
            for &k in &keys {
                (s.hooks.key)(app, k);
            }
        }
        return;
    }
    // the keys a tool gives a meaning (Enter and C end or close a line)
    tools::dispatch_keys(app, &keys);
    if esc {
        // an open tool window (a registered shape tool, or one of `WINDOWS`: tile fill, array, surface, relief) is closed
        // first; the selection stays for the next press
        if app.tools.any_open() {
            app.close_tool_windows();
        } else if tools::cancel_pending(app) {
            // a registered tool dropped its pending input (the line's points, the measured points)
        } else if app.canvas.rotate_mode {
            app.canvas.rotate_mode = false;
            app.canvas.rot_pivot = None;
        }
        // leaves rotate handles, keeps the selection; Preview's list of operations does not show it, so it is kept there too
        else if !app.lists_operations()
            && (!app.doc.selection().is_empty() || !app.ui.op_sel.is_empty())
        {
            app.doc.sel_mut().clear();
            app.ui.op_sel.clear();
        } else if app.part_editing() && app.canvas.mode == Mode::Select {
            let _ = app.finish_part_edit();
        }
        // Esc with nothing left to cancel: Done
        else {
            app.canvas.mode = Mode::Select;
        }
    }
    for &k in &keys {
        if let tools::CanvasKey::Arrows { x, y, shift } = k {
            if app.ui.canvas_policy().move_shapes {
                let [dx, dy] = arrow_step(app, x, y, shift);
                app.nudge(dx, dy);
            }
        }
    }
}

/// How far the arrow keys move the selection or the selected points: a grid step (1 mm without the grid), ten with Shift.
pub(super) fn arrow_step(app: &App, x: i8, y: i8, shift: bool) -> [f64; 2] {
    let step = if app.canvas.snap.snap_on {
        app.canvas.snap.snap_mm
    } else {
        1.0
    } * if shift { 10.0 } else { 1.0 };
    [x as f64 * step, y as f64 * step]
}

/// A clamp as it lies on a sheet.
pub(super) struct ClampAt {
    pub sheet: patiocnc_core::ids::ObjectId,
    /// Its place among the clamps the sheet uses.
    pub idx: usize,
    /// Its lower-left corner in the drawing.
    pub at: [f64; 2],
}

/// The clamp under `w`, unless a press there takes a shape or Part (their edge, or the inside of a selected one).
pub(super) fn clamp_at(app: &App, w: [f64; 2], tol: f64) -> Option<ClampAt> {
    if !app.canvas.overlays.clamps {
        return None;
    }
    let all = patiocnc_core::sheets::all(app.doc.data());
    let hit = all.iter().rev().find_map(|s| {
        let p = [w[0] - s.x, w[1] - s.y];
        let idx = (s.clamps.iter())
            .rposition(|c| p[0] >= c.x && p[0] <= c.x + c.w && p[1] >= c.y && p[1] <= c.y + c.h)?;
        Some(ClampAt {
            sheet: s.id,
            idx,
            at: [s.x + s.clamps[idx].x, s.y + s.clamps[idx].y],
        })
    });
    hit.filter(|_| app.pick_target(w, tol).is_none())
}

/// Whether the drawing shows the toolpath, so that it can be clicked.
pub(crate) fn toolpath_shown(app: &App) -> bool {
    overlays::TOOLPATH.shown(app)
}

/// The name of the canvas tool of `m` (its `TOOLS` id), for the usage recorder's sampler.
pub(crate) fn tool_name(m: Mode) -> &'static str {
    tools::of(m).id
}

/// What the side panels and bars leave for the canvas this frame (egui's `Context::available_rect` before 0.34); the whole window
/// until `main` has placed the panels.
pub(crate) fn central_rect(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp(egui::Id::unique("central_rect")))
        .unwrap_or_else(|| ctx.content_rect())
}

/// Called by `main` once the panels are placed, before the central panel.
pub(crate) fn set_central_rect(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("central_rect"), rect));
}

/// What *Fit to stock* frames: every sheet, those a tool would add, and the machine's work area on the active one when it is shown.
fn fit_box(app: &App) -> [f64; 4] {
    let d = app.doc.data();
    let mut all = app.sheet_rects();
    all.extend(&app.canvas.ghost.sheets);
    if let Some(m) = (d.machine.as_ref()).filter(|_| app.canvas.overlays.machine_area) {
        let on = app.sheet();
        all.push([on.x, on.y, on.x + m.x, on.y + m.y]);
    }
    let join = |a: [f64; 4], b: [f64; 4]| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    };
    all.into_iter().reduce(join).unwrap_or_default()
}

pub(super) fn fit_view(app: &App, rect: Rect) -> (f32, Vec2) {
    frame_box(fit_box(app), rect)
}

/// The scale and offset that show the box `b` of the drawing (mm) in `rect`, with room round it.
fn frame_box(b: [f64; 4], rect: Rect) -> (f32, Vec2) {
    let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
    // Clear the rulers and leave room for the bottom of the stock.
    let (top, bottom) = (RULER, 12.0);
    let avail = rect.height() - top - bottom;
    let (band, top) = if avail >= rect.height() * 0.4 {
        (avail, top)
    } else {
        (rect.height(), 0.0)
    };
    let sx = rect.width() / (bw as f32 * 1.12);
    let sy = band / (bh as f32 * 1.12);
    let scale = sx.min(sy).max(MIN_FIT);
    (
        scale,
        Vec2::new(
            rect.width() / 2.0 - (b[0] + b[2]) as f32 * scale / 2.0,
            top + band / 2.0 + (b[1] + b[3]) as f32 * scale / 2.0,
        ),
    )
}

/// The smallest scale the drawing is fitted at, and zoomed out to by hand. Many sheets are fitted smaller than that; from there it
/// goes only in.
const MIN_FIT: f32 = 0.01;
const MIN_SCALE: f32 = 0.05;

/// Zoom the drawing by `f` about the middle of the canvas (the buttons and keys; the wheel and pinch zoom about the pointer).
pub(super) fn zoom_centre(canvas: &mut crate::app::CanvasState, rect: Rect, f: f32) {
    let (s, o) = crate::zoomcard::zoom_about(
        canvas.scale,
        canvas.offset,
        rect.size() / 2.0,
        f,
        canvas.scale.min(MIN_SCALE),
        500.0,
    );
    canvas.scale = s;
    canvas.offset = o;
    canvas.view_touched = true;
}

impl App {
    /// Pick a drawing tool, as the palette buttons, the Draw menu, the command palette and the tool keys do (a drag in progress
    /// is dropped).
    pub fn choose_tool(&mut self, m: Mode) {
        self.canvas.drag = Drag::None;
        set_mode(self, m);
    }
}

pub use self::backdrop::scale_dialog;
pub fn canvas(ui: &mut Ui, app: &mut App) {
    let ctx = ui.ctx().clone();
    // the step's rules: Operations draws nothing and moves nothing unless Arrange is on; a tool the step does not allow is left
    let policy = app.ui.canvas_policy();
    if !(tools::of(app.canvas.mode).allowed)(&policy) {
        app.choose_tool(Mode::Select);
    }
    tools::end_disallowed(app, &policy);
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    press::note_widget(&ctx, &resp);
    let rect = resp.rect;
    let zoomed = app.canvas.zoom_sheet.take();
    let (sheet, zero) = (app.sheet().rect(), app.sheet().work_zero());

    app.canvas.canvas_right = rect.right();
    app.canvas.canvas_left = rect.left();
    app.canvas.bars_bottom = crate::notices::clear_of(&app.canvas, rect).top();

    // beside the 3D view, the keys go to whichever the pointer is over
    let mine = !app.pointer_in_3d(&ctx);
    let key_act = if mine {
        crate::zoomcard::keys(&ctx)
    } else {
        None
    };
    if std::mem::take(&mut app.canvas.ghost.sheets_unseen) {
        let view = View {
            origin: rect.min,
            offset: app.canvas.offset,
            scale: app.canvas.scale,
        };
        let at = |x: f64, y: f64| view.w2s([x, y]);
        let seen = |b: &[f64; 4]| rect.contains(at(b[0], b[1])) && rect.contains(at(b[2], b[3]));
        app.canvas.fit_pending |= !app.canvas.ghost.sheets.iter().all(seen);
    }
    // The footer can grow after its first layout pass, especially at large text sizes.
    // Follow the available area while fitted. Manual and restored views own their transform.
    if app.canvas.fit_pending
        || (!app.canvas.view_touched
            && matches!(app.canvas.drag, Drag::None)
            && app.canvas.fitted_size.is_some_and(|s| s != rect.size()))
        || key_act == Some(crate::zoomcard::Act::Fit)
        || (mine && !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::F)))
    {
        // a notice over the top of the drawing hides what is under it: the sheet goes below it
        let free = crate::notices::clear_of(&app.canvas, rect);
        let (scale, offset) = fit_view(app, free);
        let offset = offset + (free.min - rect.min);
        app.canvas.scale = scale;
        app.canvas.offset = offset;
        app.canvas.fit_pending = false;
        app.canvas.fitted_size = Some(rect.size());
        app.canvas.view_touched = false;
    }
    if let Some(id) = zoomed {
        let sheet = patiocnc_core::sheets::or_first(app.doc.data(), id).rect();
        (app.canvas.scale, app.canvas.offset) = frame_box(sheet, rect);
        app.canvas.view_touched = true;
    }
    if let Some(crate::zoomcard::Act::By(f)) = key_act {
        zoom_centre(&mut app.canvas, rect, f);
    }
    if resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Secondary) {
        app.canvas.offset += resp.drag_delta();
        app.canvas.view_touched = true;
    }
    // the closed hand from the moment the button goes down, so the pan is easy to find and to recognise
    if (resp.hovered() || resp.dragged())
        && ctx.input(|i| {
            i.pointer.button_down(PointerButton::Secondary)
                || i.pointer.button_down(PointerButton::Middle)
        })
    {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let nav = crate::navigation::read(
        &resp,
        app.ui.prefs.navigation,
        matches!(app.canvas.drag, Drag::None),
    );
    if nav.pan != egui::Vec2::ZERO {
        app.canvas.offset += nav.pan;
        app.canvas.view_touched = true;
    }
    if nav.zoom != 1.0 {
        if let Some(m) = resp.hover_pos() {
            (app.canvas.scale, app.canvas.offset) = crate::zoomcard::zoom_about(
                app.canvas.scale,
                app.canvas.offset,
                m - rect.min,
                nav.zoom,
                app.canvas.scale.min(MIN_SCALE),
                500.0,
            );
            app.canvas.view_touched = true;
        }
    }
    // the rotate handles belong to one selection; a different selection ends them (Esc is handled with the other keys)
    if app.doc.selection() != &app.canvas.rot_sel {
        app.canvas.rotate_mode = false;
        app.canvas.rot_pivot = None;
        app.canvas.rot_sel = app.doc.selection().clone();
    }
    if app.canvas.mode != Mode::Select {
        app.canvas.rotate_mode = false;
    }
    let view = View {
        scale: app.canvas.scale,
        offset: app.canvas.offset,
        origin: rect.min,
    };
    app.canvas.view_origin = rect.min;
    let hover_w = resp.hover_pos().map(|p| view.s2w(p));
    // one reading of the pointer and the keys for the whole frame: the press (anchors), the release (commits) and the live keys
    let input = FrameInput::read(&ctx, app, &view, rect);
    let tol = 6.0 / app.canvas.scale as f64;
    let hover_ids = if app.canvas.mode == Mode::Select && matches!(app.canvas.drag, Drag::None) {
        hover_w
            .and_then(|p| app.pick_target(p, tol))
            .map(|h| h.id(app.ui.canvas_policy().features))
            .and_then(|h| {
                let d = app.doc.data();
                d.loops
                    .iter()
                    .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
                    .find(|l| l.id == h)
            })
            .map(|l| l.ops.clone())
            .unwrap_or_default()
    } else {
        vec![]
    };
    crate::hoverlink::shape(&ctx, hover_ids);
    let hover_ops = crate::hoverlink::ids(&ctx);
    let hover_op = crate::hoverlink::hovered_operation(&ctx);
    // object snap: ten pixels of reach, never to the shapes that are being moved or edited
    app.canvas.snap.tol_mm = 10.0 / app.canvas.scale as f64;
    app.canvas.snap_hit.set(None);
    let moving_sel = matches!(
        app.canvas.drag,
        Drag::Move { .. } | Drag::Resize { .. } | Drag::Rotate { .. }
    );
    app.canvas.snap.skip = match (&app.canvas.drag, app.canvas.node_edit) {
        (Drag::Move { .. } | Drag::Resize { .. } | Drag::Rotate { .. }, _) => {
            patiocnc_core::ids::positions(app.doc.data(), app.doc.selection())
        }
        (_, Some(id)) => app
            .doc
            .data()
            .loops
            .iter()
            .position(|l| l.id == id)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    // the placed Parts are snap targets too (not the ones being moved)
    app.canvas.snap.extra = if app.canvas.snap.osnap_on && !app.doc.data().instances.is_empty() {
        let skip = if moving_sel {
            app.doc.selection().clone()
        } else {
            Default::default()
        };
        app.instance_snap_shapes(&skip)
    } else {
        Default::default()
    };

    let frame = CanvasFrame {
        policy,
        rect,
        sheet,
        zero,
        labels: sheets::labels(ui, app, &view, rect),
        view,
        hover_w,
        input,
        tol,
        hover_ops,
        hover_op,
        drag_origin: input.drag_origin(&ctx, &view),
        press_at: ctx.input(|i| i.pointer.press_origin()),
        interact_at: resp.interact_pointer_pos(),
        latest_at: ctx.input(|i| i.pointer.latest_pos()),
    };

    // the press of a pan takes the keyboard from the typed values: they get it back
    if let Some(d) = &mut app.canvas.dyn_in {
        let by = |b| resp.dragged_by(b) || resp.drag_stopped_by(b);
        d.focus |= nav.captured || by(PointerButton::Middle) || by(PointerButton::Secondary);
        // the Space of the pan went into the value before the button came down
        let before = &app.canvas.dyn_before_space;
        if nav.captured && before.len() == d.vals.len() {
            d.vals.clone_from(before);
        }
    }

    // ---------------------------------------------------------------- interaction
    let inter = if nav.captured {
        Default::default()
    } else {
        app.canvas_interact(&ctx, &resp, &frame)
    };
    match &app.canvas.dyn_in {
        None => app.canvas.dyn_before_space.clear(),
        Some(d) if !ctx.input(|i| i.key_down(Key::Space)) => {
            app.canvas.dyn_before_space.clone_from(&d.vals)
        }
        Some(_) => {}
    }

    // ---------------------------------------------------------------- render prep + pure paint
    sync_textures(&ctx, &app.doc, &mut app.canvas);
    let prep = RenderPrep {
        sel_info: app.sel_info(),
        placed: app.placed_shapes(),
        part_ghosts: app.part_edit_ghosts(),
        stale: app.stale(),
        open_job: app.open_job(),
        drawing_findings: overlays::CHECKS.shown(app).then(|| app.drawing_findings()),
        loose_ends: overlays::LOOSE_ENDS
            .shown(app)
            .then(|| app.loose_end_marks()),
        simplify_dots: overlays::SIMPLIFY_DOTS
            .shown(app)
            .then(|| app.simplify_marks()),
        joints: overlays::JOINTS.shown(app).then(|| app.joint_marks()),
        flute_paths: overlays::FLUTE.shown(app).then(|| app.flute_paths()),
        waiting: overlays::WAITING.shown(app).then(|| app.waiting_parts()),
    };
    render::paint(ui, &painter, &resp, app, &frame, &inter, &prep);

    if app.ui.overlay().is_none() && !app.ui.win.tools && !app.ui.win.machines {
        app.empty_actions(&ctx, rect);
        let frac = app.canvas.scale
            / crate::zoomcard::actual_scale(
                crate::zoomcard::display_dpi(&ctx, app.ui.prefs.display_dpi),
                ctx.pixels_per_point(),
            );
        // what the zoom card asked for takes effect on the next frame
        match app.canvas.zoom_act.take() {
            Some(crate::zoomcard::Act::By(f)) => {
                zoom_centre(&mut app.canvas, rect, f);
                ctx.request_repaint();
            }
            Some(crate::zoomcard::Act::To(t)) => {
                let f = t / frac.max(1e-6);
                zoom_centre(&mut app.canvas, rect, f);
                ctx.request_repaint();
            }
            Some(crate::zoomcard::Act::Fit) => {
                app.canvas.fit_pending = true;
                ctx.request_repaint();
            }
            None => {}
        }
    }
}
