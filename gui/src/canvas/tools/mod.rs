//! Canvas tools (editing plan step 4c): what a click, a drag, a key or the hovering pointer does on the drawing, one registered
//! entry per tool of the palette.
//!
//! [`TOOLS`] lists every tool in palette order with its stable id, the step rule that allows it, whether picking it starts
//! from an empty selection and its [`Hooks`]: the frame's typed [`CanvasEvent`]s and [`CanvasKey`]s, its hover target, cursor,
//! pending input that Esc drops, its preview and paint and its hint line. The canvas, `set_mode` and the Esc chain read it.
//!
//! Precedence: tab placement and point editing are sessions that take the pointer and the keys before any tool
//! ([`SESSIONS`]), then the Array window's path pick, then the active tool. Hooks only read the view and the pointer; edits go
//! through the document's commands.
use super::draw::DrawEval;
use super::snap::{Keys, Resolved, Sample};
use crate::app::actions::{ActionId, ACTIONS};
use crate::app::{App, Mode, View};
use crate::icons::Icon;
use eframe::egui::{self, Color32, Key, PointerButton, Response};
use patiocnc_core::i18n::n_;
use patiocnc_core::workflow::CanvasPolicy;

mod curve_nodes;
mod line;
mod measure;
mod node;
mod path;
mod select;
mod shape;
mod tabs;
mod text;
mod trim;

pub(crate) use curve_nodes::{Marks as CurveMarks, MarksKey as CurveMarksKey};
pub(crate) use path::on_screen;
pub(super) use select::clamp_hot;
pub(super) use shape::draw_hint;

/// One frame's pointer input on the drawing, typed. [`events`] reads them from egui once per frame, in this order.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CanvasEvent {
    /// The primary button went down and the pointer moved far enough to be a drag (`FrameInput::drag_origin` has where).
    DragStart,
    /// The primary drag moved; sent once more on the frame it ends, where the button came up.
    Drag,
    /// The primary drag ended.
    DragEnd,
    /// A primary click (each click of a double click is one); `double` on the second click of a double click.
    Click { double: bool },
    /// A secondary click (a secondary drag pans the view and is no event).
    SecondaryClick,
}

/// Reads the frame's events from the canvas response, in [`CanvasEvent`] order.
pub(super) fn events(resp: &Response) -> Vec<CanvasEvent> {
    let prim = PointerButton::Primary;
    let mut out = Vec::new();
    if resp.drag_started_by(prim) {
        out.push(CanvasEvent::DragStart);
    }
    if resp.dragged_by(prim) || resp.drag_stopped_by(prim) {
        out.push(CanvasEvent::Drag);
    }
    if resp.drag_stopped_by(prim) {
        out.push(CanvasEvent::DragEnd);
    }
    if resp.clicked_by(prim) {
        out.push(CanvasEvent::Click {
            double: resp.double_clicked(),
        });
    }
    if resp.clicked_by(PointerButton::Secondary) {
        out.push(CanvasEvent::SecondaryClick);
    }
    out
}

/// A key the canvas hands to the active tool, once the action list's shortcuts have had their turn and no text field has the
/// keyboard. Esc is not one: it is the cancel chain ([`Hooks::cancel`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CanvasKey {
    Enter,
    /// The C key without Ctrl (Cmd) or Alt.
    C,
    /// The O key without Ctrl (Cmd) or Alt: the Path tool's arc for the next segment (A is Arrange's).
    O,
    /// A tool's own key (its action's plain shortcut), without Ctrl (Cmd) or Alt. The action list takes these first, except
    /// while a session runs.
    Tool(Mode),
    /// Delete or Backspace, without Ctrl (Cmd) or Alt.
    Delete,
    /// The arrow keys: the steps right and up (-1, 0 or 1), and whether Shift is held (ten times as far).
    Arrows {
        x: i8,
        y: i8,
        shift: bool,
    },
}

/// Makes a shape of the path or line that is being drawn, as Enter does, before something closes the project.
pub(crate) fn finish_line(app: &mut App) {
    if !app.canvas.pen.is_empty() {
        path::finish(app, false);
    }
    if !app.canvas.poly.is_empty() {
        line::finish(app, false);
    }
}

/// The plain key of a tool's action (V for Select, N for Edit points, ...).
pub(crate) fn tool_key(t: &CanvasTool) -> Option<Key> {
    ACTIONS
        .iter()
        .find(|a| a.id == t.action)
        .and_then(|a| a.shortcuts().find(|k| k.mods.is_none()))
        .map(|k| k.key)
}

/// Reads the frame's [`CanvasKey`]s, in declaration order (tools in registry order).
pub(super) fn keys(ctx: &egui::Context) -> Vec<CanvasKey> {
    ctx.input(|i| {
        let free = !i.modifiers.command && !i.modifiers.alt;
        let mut out = Vec::new();
        if i.key_pressed(Key::Enter) {
            out.push(CanvasKey::Enter);
        }
        if free && i.key_pressed(Key::C) {
            out.push(CanvasKey::C);
        }
        if free && i.key_pressed(Key::O) {
            out.push(CanvasKey::O);
        }
        for t in TOOLS {
            if free && tool_key(t).is_some_and(|k| i.key_pressed(k)) {
                out.push(CanvasKey::Tool(t.mode));
            }
        }
        if free && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            out.push(CanvasKey::Delete);
        }
        let (x, y) = (
            i.key_pressed(Key::ArrowRight) as i8 - i.key_pressed(Key::ArrowLeft) as i8,
            i.key_pressed(Key::ArrowUp) as i8 - i.key_pressed(Key::ArrowDown) as i8,
        );
        if x != 0 || y != 0 {
            out.push(CanvasKey::Arrows {
                x,
                y,
                shift: i.modifiers.shift,
            });
        }
        out
    })
}

/// What a tool reads in a frame: the view, the pointer and the keys. Nothing in it can be written.
pub(crate) struct ToolFrame<'a> {
    pub view: &'a View,
    /// The labels above the sheets, when there are several.
    pub labels: &'a [crate::canvas::sheets::Label],
    /// The pointer over the drawing, in mm (`None` when it is elsewhere).
    pub hover: Option<[f64; 2]>,
    /// Where the pointer is, or where the button came up on a release frame, in mm.
    pub pointer: Option<[f64; 2]>,
    /// The keys of the frame's button event, else the keys held now.
    pub keys: Keys,
    /// The same keys as egui reports them (Ctrl-click, on a Mac also Cmd-click, cycles overlapping shapes).
    pub mods: egui::Modifiers,
    /// What the step lets a press on the drawing do.
    pub policy: CanvasPolicy,
    /// Where a drag that starts this frame went down, with the keys held then (`FrameInput::drag_origin`).
    pub press: Option<Sample>,
    /// Where egui saw the primary button go down, on the screen (its press origin).
    pub press_at: Option<egui::Pos2>,
    /// Where the pointer pressed or released the drawing this frame, on the screen.
    pub interact_at: Option<egui::Pos2>,
    /// The pointer's last position, on the screen, wherever it is.
    pub latest_at: Option<egui::Pos2>,
    /// How far from a shape a click still picks it, in mm (6 pixels).
    pub tol: f64,
}

impl ToolFrame<'_> {
    /// The sheet whose label the pointer is on.
    pub fn label_hit(&self) -> Option<patiocnc_core::ids::ObjectId> {
        let at = self.view.w2s(self.hover?);
        (self.labels.iter().find(|l| l.rect.contains(at))).map(|l| l.id)
    }
}

/// What the canvas worked out for the active tool's preview this frame.
pub(crate) struct Preview<'a> {
    /// Where a click would put a point now ([`Hooks::hover`]).
    pub next: Option<[f64; 2]>,
    /// The drawing drag, read once for the preview and the commit (`draw::evaluate`).
    pub draw: Option<&'a DrawEval>,
    /// The preview colour: the active operation's, else the accent.
    pub colour: Color32,
}

/// What a tool does on the drawing.
pub(crate) struct Hooks {
    /// Answers one of the frame's events.
    pub event: fn(&mut App, &ToolFrame, CanvasEvent),
    /// Answers one of the frame's keys.
    pub key: fn(&mut App, CanvasKey),
    /// Where a click would put a point now (marker, coordinates, typed values), when the tool places points.
    pub hover: fn(&App, &View, [f64; 2], Keys) -> Option<Resolved>,
    /// The pointer's shape over the drawing.
    pub cursor: fn(&App, &ToolFrame) -> Option<egui::CursorIcon>,
    /// Drops the tool's pending input for Esc; `true` when there was some. Asked in registry order whichever tool is active,
    /// because a tool's input can outlive picking another tool.
    pub cancel: fn(&mut App) -> bool,
    /// Draws what the tool is making, under the snap marker and the overlays, and gives the readout beside the pointer.
    pub preview: fn(&App, &egui::Ui, &egui::Painter, &ToolFrame, &Preview) -> Option<String>,
    /// Draws the tool's marks over everything else on the drawing. `next` is [`Hooks::hover`]'s point this frame.
    pub paint: fn(&App, &egui::Painter, &ToolFrame, Option<[f64; 2]>),
    /// The hint shown in the left zone of the status bar (`panels::status`); every text it can return is listed in
    /// [`crate::canvas::HINTS`].
    pub hint: fn(&App) -> &'static str,
}

/// A tool of the palette.
pub(crate) struct CanvasTool {
    /// Stable id: never shown, never translated (the palette button's widget id).
    pub id: &'static str,
    pub mode: Mode,
    /// The palette button's icon and tooltip (translated where it is shown).
    pub icon: Icon,
    pub tip: &'static str,
    /// The palette group: 0 selecting and editing points, 1 drawing and measuring.
    pub group: usize,
    /// The action that picks the tool: menus, the palette search and its key.
    pub action: ActionId,
    /// Whether the step allows the tool; when it does not, the canvas goes back to Select.
    pub allowed: fn(&CanvasPolicy) -> bool,
    /// Picking the tool empties the selection, so nothing stays selected behind what it makes.
    pub clears_selection: bool,
    /// A right-click on the drawing is Esc while the tool is active. `false` for a tool that gives the right-click a meaning of
    /// its own and answers [`CanvasEvent::SecondaryClick`] itself (Line and Path: it ends or drops the line or path).
    pub right_click_is_esc: bool,
    pub hooks: Hooks,
}

fn always(_: &CanvasPolicy) -> bool {
    true
}
fn drawing(p: &CanvasPolicy) -> bool {
    p.draw
}

/// Every canvas tool, in palette order.
pub(crate) static TOOLS: &[CanvasTool] = &[
    CanvasTool {
        id: "select",
        mode: Mode::Select,
        icon: Icon::Select,
        tip: n_("Select / move (V)"),
        group: 0,
        action: ActionId::ToolSelect,
        allowed: always,
        clears_selection: false,
        right_click_is_esc: true,
        hooks: select::HOOKS,
    },
    CanvasTool {
        id: "node",
        mode: Mode::Node,
        icon: Icon::Node,
        tip: n_("Edit points (N)"),
        group: 0,
        action: ActionId::ToolNode,
        allowed: drawing,
        clears_selection: false,
        right_click_is_esc: true,
        hooks: node::TOOL,
    },
    CanvasTool {
        id: "line",
        mode: Mode::Line,
        icon: Icon::Line,
        tip: n_("Line / polyline (L)"),
        group: 1,
        action: ActionId::ToolLine,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: false,
        hooks: line::HOOKS,
    },
    CanvasTool {
        id: "path",
        mode: Mode::Path,
        icon: Icon::Path,
        tip: n_("Path / curve (B): click for corners, drag for curves"),
        group: 1,
        action: ActionId::ToolPath,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: false,
        hooks: path::HOOKS,
    },
    CanvasTool {
        id: "rect",
        mode: Mode::Rect,
        icon: Icon::Rect,
        tip: n_("Rectangle (R, Shift = square, Alt = from centre)"),
        group: 1,
        action: ActionId::ToolRect,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: shape::HOOKS,
    },
    CanvasTool {
        id: "ellipse",
        mode: Mode::Ellipse,
        icon: Icon::Ellipse,
        tip: n_("Ellipse / circle (E, Shift = circle, Alt = from centre)"),
        group: 1,
        action: ActionId::ToolEllipse,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: shape::HOOKS,
    },
    CanvasTool {
        id: "polygon",
        mode: Mode::Polygon,
        icon: Icon::Polygon,
        tip: n_("Polygon or star (P)"),
        group: 1,
        action: ActionId::ToolPolygon,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: shape::HOOKS,
    },
    CanvasTool {
        id: "point",
        mode: Mode::Point,
        icon: Icon::Point,
        tip: n_("Drill point (D): click to place, use with a Drill operation"),
        group: 1,
        action: ActionId::ToolPoint,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: shape::HOOKS,
    },
    CanvasTool {
        id: "text",
        mode: Mode::Text,
        icon: Icon::Text,
        tip: n_("Text (T)"),
        group: 1,
        action: ActionId::ToolText,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: text::HOOKS,
    },
    CanvasTool {
        id: "measure",
        mode: Mode::Measure,
        icon: Icon::Measure,
        tip: n_("Measure (M): click two points to see the distance and angle"),
        group: 1,
        action: ActionId::ToolMeasure,
        allowed: always,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: measure::HOOKS,
    },
    CanvasTool {
        id: "trim",
        mode: Mode::Trim,
        icon: Icon::Trim,
        tip: n_("Trim and extend (X): click the part of a line to remove, or switch to Extend to run a line out to the next shape. The pieces of a trimmed curve are polylines; an extended curve stays a curve"),
        group: 1,
        action: ActionId::ToolTrim,
        allowed: drawing,
        clears_selection: true,
        right_click_is_esc: true,
        hooks: trim::HOOKS,
    },
];

/// A session: while it runs it takes the pointer and the keys before any tool, the Array window's path pick and the action
/// list's plain keys. Its [`Hooks`] are those of a tool, with `cancel` as its Esc (one step back per press).
pub(crate) struct Session {
    /// Whether the session runs.
    pub active: fn(&App) -> bool,
    /// Once per frame, before the events, while it runs: ends it when what it edits is gone, and tidies its state.
    pub begin: fn(&mut App),
    /// Ends the session.
    pub end: fn(&mut App),
    /// Whether the step allows it; when it does not, the canvas ends it.
    pub allowed: fn(&CanvasPolicy) -> bool,
    /// A right-click on the drawing is Esc while it runs.
    pub right_click_is_esc: bool,
    pub hooks: Hooks,
}

/// Every session, in precedence order: when one runs, the ones after it do not (placing tabs ends point editing).
pub(crate) static SESSIONS: &[Session] = &[tabs::SESSION, node::SESSION];

/// The session that runs, if any.
pub(crate) fn session(app: &App) -> Option<&'static Session> {
    SESSIONS.iter().find(|s| (s.active)(app))
}

/// Ends the sessions the step does not allow.
pub(super) fn end_disallowed(app: &mut App, p: &CanvasPolicy) {
    for s in SESSIONS {
        if (s.active)(app) && !(s.allowed)(p) {
            (s.end)(app);
        }
    }
}

/// Starts the frame of the sessions: each that runs checks itself, and one that still runs ends the ones after it. The session
/// that runs now, if any.
pub(super) fn begin_sessions(app: &mut App) -> Option<&'static Session> {
    let mut running = None;
    for s in SESSIONS {
        if !(s.active)(app) {
            continue;
        }
        if running.is_some() {
            (s.end)(app);
            continue;
        }
        (s.begin)(app);
        if (s.active)(app) {
            running = Some(s);
        }
    }
    running
}

/// Answers the frame's events with a session, and sets its cursor.
pub(super) fn dispatch_session(
    ctx: &egui::Context,
    app: &mut App,
    s: &Session,
    f: &ToolFrame,
    events: &[CanvasEvent],
) {
    for &e in events {
        (s.hooks.event)(app, f, e);
    }
    if let Some(c) = (s.hooks.cursor)(app, f) {
        ctx.set_cursor_icon(c);
    }
}

/// Paints the marks of the session that runs (point editing: the points), where the canvas draws them.
pub(super) fn paint_session(app: &App, painter: &egui::Painter, f: &ToolFrame) {
    if let Some(s) = session(app) {
        (s.hooks.paint)(app, painter, f, None);
    }
}

/// The entry of `mode` (every mode has one: tested; Select otherwise).
pub(crate) fn of(mode: Mode) -> &'static CanvasTool {
    TOOLS.iter().find(|t| t.mode == mode).unwrap_or(&TOOLS[0])
}

/// The hooks of `mode`'s tool.
pub(crate) fn hooks(mode: Mode) -> &'static Hooks {
    &of(mode).hooks
}

/// Esc: drops the first pending input of a registered tool, in registry order; `true` when there was some.
pub(super) fn cancel_pending(app: &mut App) -> bool {
    TOOLS.iter().any(|t| (t.hooks.cancel)(app))
}

/// Answers the frame's events with `mode`'s tool, and sets its cursor.
///
/// `mode` is the tool the frame started with (`canvas::interact` takes it before the sessions and the selection menu run), not
/// `app.canvas.mode`: a tool picked during the frame gets the pointer from the next frame on, never the events of the frame
/// that picked it.
pub(super) fn dispatch(
    ctx: &egui::Context,
    app: &mut App,
    mode: Mode,
    f: &ToolFrame,
    events: &[CanvasEvent],
) {
    let h = hooks(mode);
    for &e in events {
        (h.event)(app, f, e);
    }
    if let Some(c) = (h.cursor)(app, f) {
        ctx.set_cursor_icon(c);
    }
}

/// Hands the frame's keys to the active tool.
pub(super) fn dispatch_keys(app: &mut App, keys: &[CanvasKey]) {
    let h = hooks(app.canvas.mode);
    for &k in keys {
        (h.key)(app, k);
    }
}

/// Draws what the active tool is making; the readout beside the pointer, if it gives one.
pub(super) fn preview(
    app: &App,
    ui: &egui::Ui,
    painter: &egui::Painter,
    f: &ToolFrame,
    p: &Preview,
) -> Option<String> {
    (hooks(app.canvas.mode).preview)(app, ui, painter, f, p)
}

/// Paints the active tool's marks over the drawing.
pub(super) fn paint(app: &App, painter: &egui::Painter, f: &ToolFrame, next: Option<[f64; 2]>) {
    (hooks(app.canvas.mode).paint)(app, painter, f, next);
}

#[cfg(test)]
mod tests;
