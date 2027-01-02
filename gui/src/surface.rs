//! Surface: flatten the top of the stock, or the spoilboard, with a wide cutter.
use crate::app::App;
use crate::fields::{self, row::Section};
use crate::theme::space;
use eframe::egui::Ui;
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::settings::FieldKind;
use patiocnc_core::surface::{self, SurfaceSpec};

pub struct SurfaceTool {
    pub open: bool,
    /// False = the stock's top, true = the spoilboard.
    pub spoil: bool,
    pub spec: Option<SurfaceSpec>,
    /// Make the stock as big as the machine's work area (spoilboard).
    pub fill_area: bool,
}

impl Default for SurfaceTool {
    fn default() -> Self {
        SurfaceTool {
            open: false,
            spoil: false,
            spec: None,
            fill_area: true,
        }
    }
}

impl App {
    /// Adds the surfacing operation over the active sheet, as the form set it. With `fill_area` that sheet becomes the size of the
    /// machine's work area first.
    pub fn add_surface(&mut self, spec: &SurfaceSpec, fill_area: bool) -> Option<String> {
        let spec = &SurfaceSpec {
            sheet: self.active_sheet(),
            ..spec.clone()
        };
        let r = patiocnc_core::commands::generate::add_surfacing(&mut self.doc, spec, fill_area);
        match self.command(r) {
            Some(Ok(takes)) => {
                let added = match spec.first {
                    true => tr("Surfacing added: it runs first."),
                    false => tr("Surfacing added: it runs last."),
                };
                Some(match takes {
                    Some(takes) => format!("{added} {takes}"),
                    None => added.into(),
                })
            }
            Some(Err(e)) => Some(e),
            None => None,
        }
    }
}

pub const HELP: &[&str] = &[
    n_("Takes a thin layer off the whole stock with a wide flat end mill, so the top is flat and level with the work zero. Use it on a new stock, or on the spoilboard to level the bed."),
    n_("It adds an ordinary Pocket operation over a rectangle as big as the stock, so you can still change it in Operations."),
];

/// Why Apply cannot surface anything: there is no cutter to do it with.
pub fn why(app: &App) -> Option<String> {
    let none = app.tools.surface.spec.is_none();
    none.then(|| tr("Add a flat end mill in the tool library first.").into())
}

impl App {
    /// A first cutter is chosen once the library has one.
    pub fn follow_surface(&mut self) {
        if !self.tools.surface.open {
            self.tools.clear_note("surface");
            return;
        }
        if self.tools.surface.spec.is_none() {
            let tool = surface::suggest_tool(&self.doc.data().tools);
            self.tools.surface.spec = tool.map(|t| surface::defaults(t, false));
        }
    }

    /// Surfaces with the first of `ids` that is a flat cutter; `false` when there is none.
    pub fn surface_tool(&mut self, ids: &[String]) -> bool {
        let tools = &self.doc.data().tools;
        let mut made = ids.iter().filter_map(|i| tools.iter().find(|t| t.id == *i));
        let Some(tool) = made.find(|t| t.shape == "flat") else {
            return false;
        };
        let t = &mut self.tools.surface;
        match t.spec.as_mut() {
            Some(s) => with_tool(s, tool, t.spoil),
            None => t.spec = Some(surface::defaults(tool, t.spoil)),
        }
        true
    }

    pub fn apply_surface(&mut self) {
        let t = &self.tools.surface;
        let Some(spec) = t.spec.clone() else {
            return;
        };
        let fill = t.spoil && t.fill_area;
        if self.run_tool("surface", |a| a.add_surface(&spec, fill)) {
            self.close_tool_windows();
        }
    }
}

/// Another cutter for `s`, with its own stepover and passes; what was set for the surface stays.
fn with_tool(s: &mut SurfaceSpec, tool: &patiocnc_core::model::Tool, spoil: bool) {
    let (depth, first, air) = (s.depth, s.first, s.air);
    *s = surface::defaults(tool, spoil);
    (s.depth, s.first, s.air) = (depth, first, air);
    s.pass = s.pass.min(depth);
}

const DEPTH: FieldKind = FieldKind::Length {
    min: 0.05,
    max: 20.0,
    speed: 0.05,
    decimals: 2,
};
const STEPOVER: FieldKind = FieldKind::Percent {
    min: 5.0,
    max: 100.0,
};

impl App {
    pub fn surface_form(&mut self, ui: &mut Ui) {
        let app = self;
        let sheet = app.active_sheet();
        let d = app.doc.data();
        let t = &mut app.tools.surface;
        let (chosen, _) = fields::choice(
            ui,
            "surface_what",
            ui.available_width(),
            &[tr("Stock top"), tr("Spoilboard")],
            &[
                tr("Flatten the top of the material"),
                tr("Level the bed the material sits on"),
            ],
            t.spoil as usize,
        );
        if let Some(i) = chosen {
            t.spoil = i == 1;
            if let Some(s) = t.spec.as_mut() {
                s.depth = if t.spoil { 1.0 } else { 0.5 };
                s.pass = s.pass.min(s.depth);
            }
        }
        ui.add_space(space::S);
        let Some(s) = t.spec.as_mut() else {
            ui.label(tr("Add a flat end mill in the tool library first."));
            ui.add_space(space::S);
            if ui.button(tr("Tool library…")).clicked() {
                app.open_tool_library(crate::toolmgr::Wanted::Surface);
            }
            return;
        };
        // the tools in the machine's tool rack (with their slot): offered first in the cutter picker
        let rack: Vec<(String, u16)> = (d.machine.iter())
            .flat_map(|m| m.tool_table.iter().map(|s| (s.tool_id.clone(), s.number)))
            .collect();
        let name = (d.tools.iter().find(|t| t.id == s.tool))
            .map_or_else(|| tr("none").to_string(), |t| t.name.replace('″', "\""));
        let now = s.tool.clone();
        let mut picked = None;
        let flat = |t: &patiocnc_core::model::Tool| t.shape == "flat";
        let names: Vec<&str> = (d.tools.iter().filter(|t| flat(t)))
            .map(|t| t.name.as_str())
            .collect();
        let wide = fields::row::tool_width(ui, &names);
        let mut section = Section::new("surface_form")
            .custom("cutter", tr("Tool"), wide, |ui, w| {
                let shown = crate::widgets::combo_elide(ui, &name, w);
                let cut = shown != name;
                let (r, p) = crate::toolpick::picker(
                    ui,
                    "surface_tool",
                    w,
                    shown,
                    Some(now.as_str()),
                    &rack,
                    &[],
                    &d.tools,
                    flat,
                );
                picked = p;
                match cut {
                    true => fields::full_text(ui, r, &name),
                    false => r,
                }
            })
            .narrows()
            .number("depth", tr("Depth"), DEPTH, &mut s.depth)
            .tip(tr("How much material to take off in total"))
            .number("pass", tr("Pass depth"), DEPTH, &mut s.pass)
            .tip(tr(
                "Depth of each pass: a surfacing bit is happiest with light cuts",
            ))
            .number("stepover", tr("Stepover"), STEPOVER, &mut s.stepover)
            .tip(tr(
                "Distance between passes, as a percentage of the tool's diameter",
            ))
            .check("first", tr("Run before the other operations"), &mut s.first)
            .tip(tr("The later operations then start from a flat top"))
            .check("air", tr("Air cut"), &mut s.air)
            .tip(tr("Run it above the material, to check the path"));
        if t.spoil && d.machine.is_some() {
            section = section
                .check(
                    "fill",
                    tr("Make the stock the size of the work area"),
                    &mut t.fill_area,
                )
                .tip(tr("The whole bed is surfaced"));
        }
        section.show(ui);
        if t.spoil && !t.fill_area {
            let stock = patiocnc_core::sheets::or_first(d, sheet).stock;
            let len = |v| crate::widgets::fmt_len(ui, v);
            let note = tr_f(
                "The stock is {w} × {h}: change it in Stock if the bed is bigger.",
                &[("w", &len(stock.w)), ("h", &len(stock.h))],
            );
            ui.add_space(space::S);
            ui.weak(note);
        }
        match picked {
            Some(crate::toolpick::Picked::Tool(id)) => {
                if let Some(tool) = d.tools.iter().find(|t| t.id == id) {
                    with_tool(s, tool, t.spoil);
                }
            }
            Some(crate::toolpick::Picked::Manage) => {
                app.open_tool_library(crate::toolmgr::Wanted::Surface)
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfacing_is_added_and_undone() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.tools = patiocnc_core::setup::starter_tools(patiocnc_core::setup::ToolChoice {
                surfacing: true,
                ..Default::default()
            });
        });
        let t = surface::suggest_tool(&a.doc.data().tools).unwrap().clone();
        let spec = surface::defaults(&t, false);
        let (n, o) = (a.doc.data().loops.len(), a.doc.data().ops.len());
        assert!(a.run_tool("surface", |a| a.add_surface(&spec, false)));
        assert_eq!(
            (a.doc.data().loops.len(), a.doc.data().ops.len()),
            (n + 1, o + 1)
        );
        a.do_undo();
        assert_eq!((a.doc.data().loops.len(), a.doc.data().ops.len()), (n, o));
    }

    #[test]
    fn a_missing_cutter_changes_nothing() {
        let mut a = App::new(None);
        let spec = SurfaceSpec {
            tool: "nope".into(),
            depth: 0.5,
            pass: 0.5,
            stepover: 60.0,
            first: true,
            air: false,
            sheet: patiocnc_core::ids::ObjectId::NONE,
        };
        let n = a.doc.data().loops.len();
        assert!(!a.run_tool("surface", |a| a.add_surface(&spec, false)));
        assert_eq!(a.doc.data().loops.len(), n);
        assert!(a.tools.note.is_some());
    }
}
