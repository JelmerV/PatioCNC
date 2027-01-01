//! The tool library opened from a tool list ("Manage tools…"): a tool added there is chosen for that list when the library closes.
use crate::app::{App, Level};
use patiocnc_core::i18n::tr_f;
use patiocnc_core::ids::OperationId;
use patiocnc_core::opkind::{edit, Setting};
use patiocnc_core::settings::{FieldContext, FieldValue};

/// The tool list that opened the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Operation(OperationId, Setting),
    Surface,
}

impl App {
    /// Opens the tool library for a tool list, on the tool chosen there now.
    pub fn open_tool_library(&mut self, wanted: Wanted) {
        let now = match wanted {
            Wanted::Operation(id, s) => {
                (self.doc.data().ops.iter().find(|o| o.id == id)).map(|o| {
                    match edit::get(&o.p, s, &FieldContext::default()) {
                        Some(FieldValue::Tool(Some(tool))) => tool,
                        _ => o.p.tool.clone(),
                    }
                })
            }
            Wanted::Surface => self.tools.surface.spec.as_ref().map(|s| s.tool.clone()),
        };
        if let Some(id) = now {
            self.libs.tool_sel = id;
        }
        if self.libs.tool_for != Some(wanted) {
            self.libs.tools_added.clear();
        }
        self.libs.tool_for = Some(wanted);
        self.ui.win.tools = true;
    }

    /// Chooses a tool added in the library for the list that opened it: the one selected there, else the last one made.
    /// When that list can use none of them its tool stays, and that is said.
    pub(super) fn choose_added_tool(&mut self) {
        let added = std::mem::take(&mut self.libs.tools_added);
        let Some(wanted) = self.libs.tool_for.take() else {
            return;
        };
        let tools = &self.doc.data().tools;
        let mut made: Vec<String> = (added.into_iter().rev())
            .filter(|id| tools.iter().any(|t| t.id == *id))
            .collect();
        made.sort_by_key(|id| *id != self.libs.tool_sel);
        let Some(name) = (made.first())
            .and_then(|id| tools.iter().find(|t| t.id == *id))
            .map(|t| t.name.clone())
        else {
            return;
        };
        let chosen = match wanted {
            Wanted::Operation(id, s) => {
                let r = patiocnc_core::commands::project::choose_tool(&mut self.doc, id, s, &made);
                self.command(r).unwrap_or(false)
            }
            Wanted::Surface => self.surface_tool(&made),
        };
        if !chosen {
            let said = tr_f(
                "\"{name}\" is in the library now, but it does not fit here: the tool stays as it was.",
                &[("name", &name)],
            );
            self.say(Level::Info, said);
        }
    }
}

#[cfg(test)]
mod tests;
