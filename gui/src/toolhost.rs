//! The host window of the registered shape tools (`patiocnc_core::tools::REGISTRY`, Ext 3): one window for whichever tool is
//! open, drawn from its descriptor and settings form. The host keeps each tool's values between openings and the last plan; the
//! ghost on the canvas is that plan's preview, and Apply commits that same plan when it is still current (otherwise it plans
//! again first: a stale plan is never written). A tool added to the registry needs no field on `App` and no branch here.
use crate::app::{App, Level};
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_n};
use patiocnc_core::settings::{FieldContext, Values};
use patiocnc_core::tools::{
    self, ShapeTool, ToolContext, ToolDescriptor, ToolId, ToolPlan, Unavailable,
};

/// The open tool, every tool's values and the last plan.
#[derive(Default)]
pub struct ToolHost {
    pub open: Option<ToolId>,
    values: Vec<(ToolId, Values)>,
    plan: Option<ToolPlan>,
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

    pub fn is_open(&self, id: ToolId) -> bool {
        self.open == Some(id)
    }

    pub fn close(&mut self) {
        self.open = None;
        self.plan = None;
    }
}

/// The registered tool that is open, if any.
fn open_tool(app: &App) -> Option<&'static dyn ShapeTool> {
    app.tools.host.open.and_then(tools::find)
}

impl App {
    /// Why the action of tool `d` cannot start now: only an empty selection keeps its window shut (a locked or linked selection
    /// is explained in the window).
    pub fn shape_tool_why(&self, d: &ToolDescriptor) -> Option<String> {
        let t = tools::find(d.id)?;
        match t.available(&ToolContext::of(&self.doc)) {
            Err(why @ (Unavailable::NoSelection | Unavailable::Needs(_))) => {
                Some(why.message().into())
            }
            _ => None,
        }
    }

    /// The plan of tool `t` with its current values: the cached one while it is current, else a new one.
    fn shape_tool_plan(&mut self, t: &'static dyn ShapeTool) -> Option<ToolPlan> {
        let ctx = ToolContext::of(&self.doc);
        let values = self.tools.host.values(t).clone();
        let key = ctx.key(t.descriptor().id, &values);
        if let Some(p) = self.tools.host.plan.as_ref().filter(|p| p.key == key) {
            return Some(p.clone());
        }
        let p = t.plan(&ctx, &values).ok()?;
        self.tools.host.plan = Some(p.clone());
        Some(p)
    }

    /// Apply in a tool's window: commits the current plan as one step. A note about what was done goes to the banner; one that
    /// comes with no change stays in the window. True when the drawing changed.
    pub fn apply_shape_tool(&mut self, id: ToolId) -> bool {
        let Some(t) = tools::find(id) else {
            return false;
        };
        let owner = t.descriptor().id.0;
        self.tools.note = None;
        match t.available(&ToolContext::of(&self.doc)) {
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
        // planned from the current document just above, so never stale; a refused edit changes nothing, as `App::command` does
        match patiocnc_core::commands::tools::commit(&mut self.doc, &plan) {
            Ok(o) => {
                self.command(Ok(o));
            }
            Err(_) => return false,
        }
        let changed = self.doc.edit_ver() != ver;
        if let Some(m) = plan.message() {
            if changed {
                self.say(Level::Info, m);
            } else {
                self.tools.note = Some((owner, m));
            }
        }
        changed
    }

    /// The ghost of the open tool's plan.
    fn shape_tool_preview(&mut self, t: &'static dyn ShapeTool) {
        let owner = t.descriptor().id.0;
        if !self.canvas.preview_on || t.available(&ToolContext::of(&self.doc)).is_err() {
            self.canvas.ghost.clear_if(owner);
            return;
        }
        let key = {
            use std::hash::{Hash, Hasher};
            let ctx = ToolContext::of(&self.doc);
            let values = self.tools.host.values(t).clone();
            let mut h = std::collections::hash_map::DefaultHasher::new();
            ctx.key(t.descriptor().id, &values).hash(&mut h);
            h.finish()
        };
        self.ghost_for(owner, key, |a| {
            let p = a.shape_tool_plan(t)?;
            let (after, _) = p.preview(a.doc.data());
            Some((after, p.message()))
        });
    }
}

/// The window of the open registered tool.
pub fn dialog(ctx: &egui::Context, app: &mut App) {
    let Some(t) = open_tool(app) else {
        for t in tools::REGISTRY {
            let owner = t.descriptor().id.0;
            app.canvas.ghost.clear_if(owner);
            app.tools.clear_note(owner);
        }
        return;
    };
    let d = t.descriptor();
    let owner = d.id.0;
    app.shape_tool_preview(t);
    let pnote = app
        .canvas
        .ghost
        .note_of(owner)
        .filter(|_| !app.doc.selection().is_empty())
        .map(String::from);
    let n = app.doc.selection().len();
    let mut apply = false;
    let mut close = false;
    egui::Window::new(d.title)
        .frame(crate::csd::dialog_frame(ctx))
        .constrain_to(crate::csd::dialog_bounds(ctx))
        .title_bar(false)
        .collapsible(false)
        .movable(false)
        .resizable(false)
        .current_pos(crate::csd::spot(ctx, d.title, crate::csd::anchor(app)))
        .show(
            ctx,
            crate::csd::trapped(|ui| {
                ui.set_width(crate::csd::dialog_w(376.0));
                if crate::csd::dialog_header_help(ui, tr(d.title), true, |ui| {
                    ui.label(tr(d.help));
                }) {
                    close = true;
                }
                crate::csd::scroll(ui, 96.0, |ui| {
                    ui.label(if n == 0 {
                        tr("Select one or more shapes first.").to_string()
                    } else {
                        tr_n(n as u64, "{n} shape selected.", "{n} shapes selected.")
                    });
                    ui.add_space(6.0);
                    let tools_list = app.doc.data().tools.clone();
                    let fctx = FieldContext { tools: &tools_list };
                    crate::fields::form(ui, owner, app.tools.host.values(t), &fctx);
                    if let Some(n) = pnote.as_ref().or(app.tools.note_for(owner)) {
                        crate::msg::line(ui, Level::Warning, n);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(n > 0, egui::Button::new(tr("Apply")))
                            .on_disabled_hover_text(tr(d.needs))
                            .on_hover_text(tr("Do it and keep the window open, to go again"))
                            .clicked()
                        {
                            apply = true;
                        }
                        if ui.button(tr("Close")).clicked() {
                            close = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            crate::widgets::check(ui, &mut app.canvas.preview_on, tr("Preview"))
                                .tip(tr(
                                    "Show the result in the drawing while you change the values",
                                ));
                        });
                    });
                });
            }),
        );
    if apply {
        app.canvas.ghost.clear();
        app.apply_shape_tool(d.id);
    }
    if close {
        app.tools.host.close();
    }
}

#[cfg(test)]
mod tests;
