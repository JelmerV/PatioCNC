//! The host of the registered shape tools (`patiocnc_core::tools::REGISTRY`): the common lifecycle of whichever tool is open.
//! The host keeps each tool's values between openings and the last plan. The open tool is a task in the inspector's place
//! ([`panel`]): it shows the plan's notes, the ghost on the canvas is its preview, and Apply commits that same plan when it is
//! still current (otherwise it plans again first: a stale plan is never written). A [`Finish::Repeat`] tool stays open after
//! Apply; a [`Finish::Once`] tool ends once it changed something. Close and Esc (the canvas's Esc handler) end it, and so do
//! another step, another project and an undo of what it worked on.
//!
//! A tool added to the registry needs no field on `App` and no branch here. Two small adapters cover what a form cannot say:
//! [`extras`] adds a tool's own lines under its form (Clean up's loose ends), and [`face`] gives a tool another face than the
//! panel (Align's row of buttons under the palette, which commits a plan per button). A third, [`reopen`], lets a tool edit
//! what it made: the Box tool opened on a selected box shows the settings it was made with, and its Apply makes that box again
//! (`commands::regen::edit_box`) instead of adding one; the person's own values come back once the box is no longer selected.
//! Fit joints uses all three of its own kind: [`lead`] puts what it found after the first line, [`extras`] lists the
//! joints one by one, and [`reopen`] edits a fitted set (`commands::fit_joints::edit_fit_set`). A fourth, [`fresh`], starts
//! its choices for single joints again when the tool meets another selection. [`above`] puts lines over the form (which
//! sheets Nest fills).
//!
//! The tools that are not registered (`app::tool_windows::OWN_TOOLS`: Array, Tile Fill, Surface, Relief from shapes) have the same place
//! and the same lifecycle: [`Task`] is whichever of the two is open.
//!
//! A tool that finds a better plan the longer it looks (Nest) is planned in the background while it is open ([`search`]).
mod nest;
pub mod panel;
mod search;
use crate::app::tool_windows::{OwnTool, OWN_TOOLS};
use crate::app::{App, Level, ToolWin};
use eframe::egui;
use patiocnc_core::commands::{fit_joints::SetAt, Outcome};
use patiocnc_core::document::edit::EditError;
use patiocnc_core::document::Document;
use patiocnc_core::i18n::{n_, tr, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::tools::{
    self, Finish, Points, Scope, ShapeTool, ToolContext, ToolDescriptor, ToolId, ToolPlan,
    Unavailable,
};

/// The open tool, every tool's values, the last plan and the palette button that opened a tool.
#[derive(Default)]
pub struct ToolHost {
    pub open: Option<ToolId>,
    values: Vec<(ToolId, Values)>,
    plan: Option<ToolPlan>,
    /// The search for a better plan, and the round of an earlier one that has not ended yet.
    search: Option<search::Running>,
    leaving: Option<crate::jobs::Job<search::Round>>,
    /// Where the palette button of the open tool is: Align's buttons hang under it.
    pub anchor: Option<egui::Rect>,
    /// What the open tool is editing ([`reopen`]).
    editing: Option<Editing>,
    /// The selection a tool's own values were last made ready for ([`fresh`]).
    readied: std::collections::HashMap<ToolId, Selection>,
    /// The open tool's stay in the inspector's place.
    stay: panel::Stay,
}

/// A set the open tool makes again.
struct Editing {
    at: SetAt,
    /// The values the set had when they went into the form.
    made: Values,
    /// The person's own values, to give back afterwards.
    own: Values,
}

impl ToolHost {
    /// The values of tool `t` (its defaults the first time).
    pub fn values(&mut self, t: &dyn ShapeTool) -> &mut Values {
        let id = t.descriptor().id;
        let i = match self.values.iter().position(|(k, _)| *k == id) {
            Some(i) => i,
            None => {
                self.values
                    .push((id, Values::defaults(t.descriptor().fields)));
                self.values.len() - 1
            }
        };
        &mut self.values[i].1
    }

    /// The values of the registered tool `id` (its defaults when it was never opened).
    pub fn values_of(&self, id: ToolId) -> Option<Values> {
        let t = tools::find(id)?;
        Some(self.values.iter().find(|(k, _)| *k == id).map_or_else(
            || Values::defaults(t.descriptor().fields),
            |(_, v)| v.clone(),
        ))
    }

    /// Sets field `key` of tool `id`; false when the tool or the value is refused.
    pub fn set(&mut self, id: ToolId, key: &str, v: FieldValue, ctx: &FieldContext) -> bool {
        match tools::find(id) {
            Some(t) => self.values(t).set(key, v, ctx).is_ok(),
            None => false,
        }
    }

    pub fn is_open(&self, id: ToolId) -> bool {
        self.open == Some(id)
    }

    pub fn close(&mut self) {
        if let Some(id) = self.open {
            self.stop_editing(id);
        }
        self.open = None;
        // On reopen, restore the applied radius even if the last preview was cancelled.
        self.readied.remove(&tools::corners::ID);
        self.forget_plan();
    }

    /// Another project: nothing chosen for the shapes of the one before is for its shapes, which can have the same ids.
    pub fn leave_project(&mut self) {
        self.close();
        self.readied.clear();
    }

    /// Tool `id` no longer edits what it made: the person's own values come back.
    fn stop_editing(&mut self, id: ToolId) {
        if let (Some(edit), Some(t)) = (self.editing.take(), tools::find(id)) {
            *self.values(t) = edit.own;
        }
    }

    /// The set tool `id` is editing, if any.
    pub fn editing_at(&self) -> Option<SetAt> {
        self.editing.as_ref().map(|e| e.at)
    }

    /// The key of that set.
    #[cfg(test)]
    pub fn editing(&self) -> Option<i64> {
        self.editing_at().map(|at| at.key)
    }

    /// Drops the kept plan: the document it was made on is no longer the one on screen.
    pub fn forget_plan(&mut self) {
        self.end_search();
        self.plan = None;
    }
}

/// The registered tool that is open, if any.
fn open_tool(app: &App) -> Option<&'static dyn ShapeTool> {
    app.tools.host.open.and_then(tools::find)
}

/// A tool's own lines under its form: what a settings form cannot show.
fn extras(id: ToolId) -> Option<fn(&mut egui::Ui, &mut App)> {
    match id {
        tools::clean::ID => Some(crate::cleanup::extras),
        tools::fit_joints::ID => Some(|ui, app| app.fit_joints_list(ui)),
        _ => None,
    }
}

/// A tool's own lines over its form.
fn above(id: ToolId) -> Option<fn(&mut egui::Ui, &mut App)> {
    match id {
        tools::nest::ID => Some(|ui, app| app.nest_above(ui)),
        _ => None,
    }
}

/// A tool's own first line, instead of what is selected: what it found (Fit joints' summary).
fn lead(id: ToolId) -> Option<fn(&mut App, &egui::Ui) -> Option<String>> {
    match id {
        tools::fit_joints::ID => Some(|app, ui| app.fit_joints_found(ui)),
        _ => None,
    }
}

/// What a tool does to its own values when it meets a selection it was not open on before: Fit joints' choices
/// for single joints belong to the shapes they were made on, so they start again from what those shapes bring.
fn fresh(id: ToolId) -> Option<fn(&mut App)> {
    match id {
        tools::corners::ID => Some(|app| {
            let selection = app.doc.selection();
            if selection.len() != 1 {
                return;
            }
            let Some(radius) = app
                .doc
                .data()
                .loops
                .iter()
                .find(|l| selection.contains(&l.id))
                .and_then(patiocnc_core::shapes::fillet_radius)
            else {
                return;
            };
            let ctx = FieldContext::default();
            let host = &mut app.tools.host;
            host.set(
                tools::corners::ID,
                tools::corners::CORNER,
                FieldValue::Choice(tools::corners::FILLET),
                &ctx,
            );
            host.set(
                tools::corners::ID,
                tools::corners::RADIUS,
                FieldValue::Length(radius),
                &ctx,
            );
        }),
        tools::fit_joints::ID => Some(|app| app.fit_joints_fresh()),
        tools::nest::ID => Some(|app| app.nest_fresh()),
        _ => None,
    }
}

/// A command that makes set `key` again with new values, as one step; it returns its note.
type Remake = fn(&mut Document, SetAt, &Values) -> Result<Outcome<Option<String>>, EditError>;

/// How a tool edits what it made: the set the selection is, with the values it was made with; the command its Apply runs then;
/// the first line while it does.
struct Reopen {
    find: fn(&ToolContext) -> Option<(SetAt, Values)>,
    commit: Remake,
    line: &'static str,
    /// Why there is no ghost preview while it edits (the Preview switch gives way to these words' tip).
    no_preview: &'static str,
}

/// A tool that edits what it made when that is selected.
fn reopen(id: ToolId) -> Option<Reopen> {
    use patiocnc_core::commands::regen;
    match id {
        tools::boxes::ID => Some(Reopen {
            find: regen::selected_box_at,
            commit: |doc, at, v| regen::edit_box(doc, at, v),
            line: n_("Editing the selected box: Apply makes it again with these settings, where its plates stand."),
            no_preview: n_("The selected box is made again where its plates stand when you press Apply: nothing is shown before."),
        }),
        tools::fit_joints::ID => Some(Reopen {
            find: patiocnc_core::commands::fit_joints::selected_fit_values_at,
            commit: |doc, at, v| patiocnc_core::commands::fit_joints::edit_fit_set(doc, at, v),
            line: n_("Editing the selected fitted shapes: Apply fits their joints again with these settings, from the design as drawn."),
            no_preview: n_("While you change fitted shapes, the joints drawn on them say what each becomes: hover one (View > Joints of fitted shapes)."),
        }),
        _ => None,
    }
}

/// A tool whose face is not the panel.
fn face(id: ToolId) -> Option<fn(&egui::Context, &mut App)> {
    match id {
        tools::align::ID => Some(crate::align::popover),
        _ => None,
    }
}

impl App {
    /// The shape whose points are being edited and its picked points, for a tool that works on picked points.
    fn tool_points(&self, d: &ToolDescriptor) -> Option<ObjectId> {
        if !d.points {
            return None;
        }
        // with no node of a curve picked such a tool works on the whole shape
        self.canvas
            .node_edit
            .filter(|id| self.doc.data().loops.iter().any(|l| l.id == *id))
            .filter(|_| !self.canvas.node_sel.is_empty() || self.edited_curve().is_none())
    }

    /// The active sheet, by id: the first when the one that was active is gone.
    pub fn active_sheet(&self) -> ObjectId {
        patiocnc_core::sheets::or_first(self.doc.data(), self.canvas.sheet).id
    }

    /// What tool `d` reads: the document, the active sheet, and the picked points when it works on them.
    pub fn tool_ctx(&self, d: &ToolDescriptor) -> ToolContext<'_> {
        let ctx = ToolContext::of(&self.doc)
            .with_sheet(self.active_sheet())
            .within_group(self.part_editing());
        match self.tool_points(d) {
            Some(shape) => ctx.with_points(Some(Points {
                shape,
                picked: &self.canvas.node_sel,
            })),
            None => ctx,
        }
    }

    /// Why the action of tool `d` cannot start now: an empty selection or one without what the tool works on (a locked or
    /// linked selection is explained once it is open).
    pub fn shape_tool_why(&self, d: &ToolDescriptor) -> Option<String> {
        let t = tools::find(d.id)?;
        match t.available(&self.tool_ctx(d)) {
            Err(why @ (Unavailable::NoSelection | Unavailable::Needs(_))) => {
                Some(why.message().into())
            }
            _ => None,
        }
    }

    /// The values of tool `t`, first put right for this project: a cutter the project does not have goes back to the field's
    /// default (the values outlive the project they were set in).
    fn tool_values(&mut self, t: &'static dyn ShapeTool) -> Values {
        let fctx = FieldContext {
            tools: &self.doc.data().tools,
        };
        let v = self.tools.host.values(t);
        v.refresh(&fctx);
        v.clone()
    }

    /// The plan of tool `t` with its current values: the cached one while it is current, else a new one.
    fn shape_tool_plan(&mut self, t: &'static dyn ShapeTool) -> Option<ToolPlan> {
        let values = self.tool_values(t);
        let ctx = self.tool_ctx(t.descriptor());
        let key = ctx.key(t.descriptor().id, &values);
        if let Some(p) = self.tools.host.plan.as_ref().filter(|p| p.key == key) {
            return Some(p.clone());
        }
        let p = t.plan(&ctx, &values).ok()?;
        self.tools.host.plan = Some(p.clone());
        Some(p)
    }

    /// Apply: commits the current plan as one step. A note about what was done goes to the banner; one that comes with no
    /// change stays with the tool. A [`Finish::Once`] tool ends once something changed, and picked points are let go (their numbers changed). True when the drawing changed.
    pub fn apply_shape_tool(&mut self, id: ToolId) -> bool {
        let Some(t) = tools::find(id) else {
            return false;
        };
        let d = t.descriptor();
        let owner = d.id.0;
        self.tools.note = None;
        match t.available(&self.tool_ctx(d)) {
            Ok(()) => {}
            Err(Unavailable::NoSelection | Unavailable::Needs(_)) => return false,
            Err(why @ Unavailable::Refused(_)) => {
                self.tools.note = Some((owner, why.message().into()));
                return false;
            }
        }
        let Some(plan) = self.shape_tool_plan(t) else {
            return false;
        };
        let ver = self.doc.edit_ver();
        let sheets = patiocnc_core::sheets::all(self.doc.data()).len();
        let shape = self.tool_points(d);
        let segs = |a: &App| a.edited_curve().map(|(_, c)| c.segs.len());
        let curve = segs(self);
        let points = shape.map(|shape| Points {
            shape,
            picked: &self.canvas.node_sel,
        });
        // planned from the current document just above, so never stale; a refused edit changes nothing, as `App::command` does
        match patiocnc_core::commands::tools::commit_at(&mut self.doc, &plan, points) {
            Ok(o) => {
                self.command(Ok(o));
            }
            Err(_) => return false,
        }
        let changed = self.doc.edit_ver() != ver;
        if changed && self.tools.host.searching().is_some() {
            self.tools.host.end_search();
            let values = self.tool_values(t);
            let key = self.tool_ctx(d).key(d.id, &values);
            self.tools.host.search = Some(search::Running::applied(key));
        }
        // a curve that became a polyline has points in place of its nodes, and one that was recognised has others
        if changed && (shape.is_some() || curve != segs(self)) {
            self.canvas.node_sel.clear();
        }
        if changed && patiocnc_core::sheets::all(self.doc.data()).len() > sheets {
            // the new ones are drawn beside the others
            self.canvas.fit_pending = true;
        }
        if let Some(m) = plan.message() {
            if changed {
                self.say(Level::Info, m);
            } else {
                self.tools.note = Some((owner, m));
            }
        }
        if changed && d.finish == Finish::Once {
            self.tools.host.close();
        }
        changed
    }

    /// Follows the selection for a tool that edits what it made ([`reopen`]): the selected set's values go into the form
    /// when it becomes selected or an undo changes it, and the person's own come back when it no longer is. What the tool edits now, if anything.
    fn follow_reopen(&mut self, t: &'static dyn ShapeTool) -> Option<Reopen> {
        let id = t.descriptor().id;
        let r = reopen(id)?;
        match (r.find)(&ToolContext::of(&self.doc)) {
            Some((at, made)) => {
                let same = |e: &Editing| e.at == at && e.made == made;
                if !self.tools.host.editing.as_ref().is_some_and(same) {
                    self.tools.host.stop_editing(id);
                    let own = std::mem::replace(self.tools.host.values(t), made.clone());
                    self.tools.host.editing = Some(Editing { at, made, own });
                    self.tools.host.plan = None;
                }
                Some(r)
            }
            None => {
                self.tools.host.stop_editing(id);
                None
            }
        }
    }

    /// Apply while tool `t` edits what it made: its command with the form's values, as one step. Its note goes to the banner;
    /// the tool ends once something changed. True when the drawing changed.
    fn apply_reopen(&mut self, t: &'static dyn ShapeTool, r: &Reopen) -> bool {
        let Some(key) = self.tools.host.editing_at() else {
            return false;
        };
        let owner = t.descriptor().id.0;
        self.tools.note = None;
        let values = self.tool_values(t);
        let ver = self.doc.edit_ver();
        let done = (r.commit)(&mut self.doc, key, &values);
        let note = self.command(done).flatten();
        let changed = self.doc.edit_ver() != ver;
        match (note, changed) {
            (Some(m), true) => self.say(Level::Warning, m),
            (Some(m), false) => self.tools.note = Some((owner, m)),
            (None, _) => {}
        }
        if changed {
            self.tools.host.close();
        }
        changed
    }

    /// Commits tool `id` with field `key` set to `v` first (Align's buttons). True when the drawing changed.
    pub fn apply_shape_tool_with(&mut self, id: ToolId, set: &[(&str, FieldValue)]) -> bool {
        let fctx = FieldContext {
            tools: &self.doc.data().tools,
        };
        for (k, v) in set {
            if !self.tools.host.set(id, k, v.clone(), &fctx) {
                return false;
            }
        }
        self.apply_shape_tool(id)
    }

    /// The ghost of the open tool's plan.
    pub(crate) fn shape_tool_preview(&mut self, t: &'static dyn ShapeTool) {
        let owner = t.descriptor().id.0;
        if !self.canvas.preview_on || t.available(&self.tool_ctx(t.descriptor())).is_err() {
            self.canvas.ghost.clear_if(owner);
            return;
        }
        if self.ghost_waits() {
            return;
        }
        let key = {
            use std::hash::{Hash, Hasher};
            let values = self.tool_values(t);
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.tool_ctx(t.descriptor())
                .key(t.descriptor().id, &values)
                .hash(&mut h);
            h.finish()
        };
        self.ghost_for(owner, key, |a| {
            let p = a.shown_plan(t)?;
            let (after, _) = p.preview(a.doc.data());
            Some((after, p.message()))
        });
    }
}

#[cfg(test)]
impl App {
    /// For tests: commits tool `id` with the fields `set` changed first, and returns what it said: why it could not run, or its
    /// plan's notes.
    pub fn try_tool(&mut self, id: ToolId, set: &[(&str, FieldValue)]) -> Option<String> {
        let t = tools::find(id)?;
        let fctx = FieldContext {
            tools: &self.doc.data().tools,
        };
        for (k, v) in set {
            assert!(self.tools.host.set(id, k, v.clone(), &fctx), "{k}");
        }
        if let Err(why) = t.available(&self.tool_ctx(t.descriptor())) {
            return Some(why.message().into());
        }
        let msg = self.shape_tool_plan(t)?.message();
        self.apply_shape_tool(id);
        msg
    }
}

/// The first line: what the tool will work on, or what it needs.
fn status(app: &App, d: &ToolDescriptor, avail: &Result<(), Unavailable>) -> String {
    if app.tool_points(d).is_some() {
        let k = app.canvas.node_sel.len();
        return if k == 0 {
            tr("Select points first: click one, Shift-click or drag a box for several.").into()
        } else {
            tr_n(k as u64, "{n} point selected.", "{n} points selected.")
        };
    }
    let n = app.tool_ctx(d).shape_count();
    match (avail, d.scope) {
        (_, Scope::Adds) => tr("Adds new shapes to the drawing.").into(),
        (Err(Unavailable::Needs(why)), _) if n > 0 => tr(why).into(),
        (_, Scope::SelectionOrAll) if n == 0 => {
            tr("Working on the whole drawing (select shapes to limit it).").into()
        }
        (_, Scope::SelectionOrAll) => tr_n(
            n as u64,
            "Working on the {n} selected shape.",
            "Working on the {n} selected shapes.",
        ),
        _ if n == 0 => tr("Select one or more shapes first.").into(),
        _ => tr_n(n as u64, "{n} shape selected.", "{n} shapes selected."),
    }
}

/// A tool whose plan is too much work to make again for every value typed once many shapes are selected (Fit joints
/// detects the joints of all of them).
fn heavy(id: ToolId) -> bool {
    id == tools::fit_joints::ID
}

/// Whether the tool's plan is left to Apply: a whole-drawing tool on more shapes than a preview takes, or a
/// [`heavy`] tool on a selection that large.
pub(crate) fn plans_on_apply_only(app: &App, d: &ToolDescriptor) -> bool {
    let n = match d.scope {
        Scope::SelectionOrAll => {
            let d = app.doc.data();
            d.loops.len() + d.parts.iter().map(|p| p.loops.len()).sum::<usize>()
        }
        Scope::Selection if heavy(d.id) => app.tool_ctx(d).shape_count(),
        _ => 0,
    };
    n > crate::preview::MAX_SHAPES
}

/// An open tool that has the inspector's place: a registered shape tool, or one of [`OWN_TOOLS`].
#[derive(Clone, Copy)]
pub enum Task {
    Shape(&'static dyn ShapeTool),
    Own(&'static OwnTool),
}

impl Task {
    pub fn id(self) -> ToolWin {
        match self {
            Task::Shape(t) => ToolWin::Shape(t.descriptor().id),
            Task::Own(t) => t.id,
        }
    }

    /// The name its note, its preview and its panel go by.
    pub fn key(self) -> &'static str {
        match self {
            Task::Shape(t) => t.descriptor().id.0,
            Task::Own(t) => t.key,
        }
    }
}

/// The open tool that is a task in the inspector's place, not one with a face of its own.
pub fn task(app: &App) -> Option<Task> {
    if let Some(t) = open_tool(app) {
        return face(t.descriptor().id).is_none().then_some(Task::Shape(t));
    }
    let own = OWN_TOOLS.iter().find(|t| (t.is_open)(&app.tools));
    own.map(Task::Own)
}

/// What the open task has to work on: `None` when it lacks the shapes it needs, else the set it edits, if it edits one.
pub fn works_on(app: &App) -> Option<Option<SetAt>> {
    let d = match task(app)? {
        Task::Shape(t) => t.descriptor(),
        Task::Own(t) => return (t.why)(app).is_none().then_some(None),
    };
    if app.shape_tool_why(d).is_some() {
        return None;
    }
    let set = reopen(d.id).and_then(|r| (r.find)(&ToolContext::of(&app.doc)));
    Some(set.map(|(at, _)| at))
}

/// Once a frame: the open tool follows the document and its values, whether its panel is on screen or put away, and tools that
/// are not open leave nothing on the drawing.
pub fn follow(ctx: &egui::Context, app: &mut App) {
    for t in OWN_TOOLS {
        (t.follow)(ctx, app);
    }
    let open = open_tool(app);
    for other in tools::REGISTRY {
        let id = other.descriptor().id;
        if open.is_none_or(|t| t.descriptor().id != id) {
            app.canvas.ghost.clear_if(id.0);
            app.tools.clear_note(id.0);
        }
    }
    let Some(t) = open else { return };
    match face(t.descriptor().id) {
        Some(f) => f(ctx, app),
        None => {
            app.follow_tool(t);
        }
    }
}

impl App {
    /// Puts the values, the search and the preview of tool `t` right for the document and the selection as they are now. What the
    /// tool edits, if it edits what it made.
    fn follow_tool(&mut self, t: &'static dyn ShapeTool) -> Option<Reopen> {
        let d = t.descriptor();
        let edit = self.follow_reopen(t);
        if let Some(f) = fresh(d.id).filter(|_| edit.is_none()) {
            if self.tools.host.readied.get(&d.id) != Some(self.doc.selection()) {
                f(self);
                let met = self.doc.selection().clone();
                self.tools.host.readied.insert(d.id, met);
            }
        }
        self.tool_values(t);
        if edit.is_some() {
            // the ghost would be a new box beside the drawing: Apply makes the selected one again instead
            self.canvas.ghost.clear_if(d.id.0);
        } else {
            let ready = t.available(&self.tool_ctx(d)).is_ok();
            self.follow_search(t, ready);
            self.shape_tool_preview(t);
        }
        edit
    }

    /// Why Apply would change nothing: the plan on screen has nothing in it. `ready`: the tool has what it needs and makes something
    /// new. A plan that is left to Apply is not known before.
    fn nothing_to_do(&mut self, t: &'static dyn ShapeTool, ready: bool) -> Option<String> {
        if !ready || plans_on_apply_only(self, t.descriptor()) {
            return None;
        }
        let plan = self.shown_plan(t)?;
        plan.edits.is_empty().then(|| plan.message()).flatten()
    }

    /// What the open tool has to say: a warning of its plan, or why the last Apply changed nothing.
    fn tool_says(
        &mut self,
        t: &'static dyn ShapeTool,
        avail: &Result<(), Unavailable>,
        editing: bool,
    ) -> Option<(Level, String)> {
        let d = t.descriptor();
        let now = match avail {
            Err(why @ Unavailable::Refused(_)) => Some((Level::Warning, why.message().into())),
            Err(_) => None,
            // a tool that takes the whole drawing plans it only on Apply once the drawing is large: the plan would otherwise
            // run again on every value typed
            Ok(()) if heavy(d.id) && plans_on_apply_only(self, d) => {
                Some((Level::Info, tr("Too many shapes for a preview.").into()))
            }
            Ok(()) if plans_on_apply_only(self, d) || editing => None,
            // only what the plan warns of: a note that tells what the tool did is true after Apply, and goes to the banner then
            Ok(()) => self
                .shown_plan(t)
                .and_then(|p| p.warning().map(|m| (Level::Warning, m))),
        };
        now.or_else(|| {
            let note = self.tools.note_for(d.id.0)?;
            Some((Level::Warning, note.clone()))
        })
    }
}

#[cfg(test)]
mod tests;
