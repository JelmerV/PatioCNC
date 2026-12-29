//! The active sheet in the 3D view: its data, also when nothing is cut from it, and its name.
use crate::app::App;
use eframe::egui;
use patiocnc_core::i18n::tr;
use std::sync::Arc;

impl App {
    /// The active sheet as a project of its own, when there are several. `None` with one: then it is the whole project.
    pub(super) fn sheet_data(&self) -> Option<&Arc<patiocnc_core::ProjectData>> {
        let (st, sheet) = (&self.tp.state, self.active_sheet());
        let several = (st.out_from.as_ref()).is_some_and(|d| patiocnc_core::sheets::several(d));
        let cut = st.of_sheet(sheet).filter(|_| several).map(|p| &p.data);
        let empty = self.ui.v3.empty.as_ref();
        let empty = empty.filter(|(of, _)| *of == (st.out_ver, sheet));
        cut.or(empty.map(|(_, d)| d))
    }

    /// Sees to it that [`App::sheet_data`] knows the active sheet also when nothing is cut from it.
    pub(super) fn note_empty_sheet(&mut self) {
        let (st, sheet) = (&self.tp.state, self.active_sheet());
        let key = (st.out_ver, sheet);
        let known = self.ui.v3.empty.as_ref().is_some_and(|(of, _)| *of == key);
        if known || st.of_sheet(sheet).is_some() {
            return;
        }
        let several = |d: &&patiocnc_core::ProjectData| patiocnc_core::sheets::several(d);
        let from = [st.out_from.as_deref(), Some(self.doc.data())];
        let bare = (from.into_iter().flatten().filter(several))
            .find_map(|d| patiocnc_core::sheets::bare(d, sheet));
        self.ui.v3.empty = bare.map(|d| (key, Arc::new(d)));
    }
}

/// Whether nothing is cut from the active sheet of several, as its label says. After a failed generation it is not known.
pub(super) fn uncut(app: &App) -> bool {
    let made = !app.gen_stale() && app.tp.state.output.is_some();
    let several = patiocnc_core::sheets::several(app.doc.data());
    several && made && app.tp.state.of_sheet(app.active_sheet()).is_none()
}

/// With several sheets, the name of the one the view shows at `at`, no wider than `room`. Under every window.
pub(super) fn sheet_label(ctx: &egui::Context, app: &App, at: egui::Pos2, room: f32) {
    let d = app.doc.data();
    let several = patiocnc_core::sheets::several(d);
    let Some(k) = patiocnc_core::sheets::index_of(d, app.active_sheet()).filter(|_| several) else {
        return;
    };
    let name = patiocnc_core::sheets::numbered(d, k);
    let none = uncut(app);
    egui::Area::new(egui::Id::unique("v3_sheet"))
        .order(crate::notices::layer().order)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(at)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width((room - 20.0).max(40.0));
                ui.strong(crate::panels::elide(ui, &name, ui.available_width()));
                if none {
                    ui.weak(tr("Nothing is cut from this sheet."));
                }
            });
        });
}
