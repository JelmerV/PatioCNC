//! Relief from shapes: closed shapes get a height and a profile (flat top, rounded edge, dome, slope) and become a height map, carved by
//! the 3D relief operation like an imported model. The relief keeps its recipe (Ext 5j): opened with no shapes selected, the
//! window edits it (its saved settings, and OK rebuilds it); when its shapes change it is out of date, and its card offers to
//! rebuild it or keep it as it is. A rebuild is worked out off the GUI thread and committed only if the project did not change
//! meanwhile; a newer one cancels it.
use crate::app::{App, Level};
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::reliefshapes::{self, Params, Profile};
use patiocnc_core::selection::Selection;
use patiocnc_core::sheets::Boards;
use patiocnc_core::tools::ToolContext;

/// A rebuild being worked out off the GUI thread, and the switch that cancels it.
type Rebuild = (
    crate::jobs::Job<Result<patiocnc_core::commands::regen::StagedPlan, String>>,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);

#[derive(Default)]
pub struct ReliefTool {
    pub open: bool,
    pub params: Params,
    /// The window edits the project's relief from shapes (its settings were loaded): OK rebuilds it.
    pub editing: bool,
    rebuild: Option<Rebuild>,
}

/// How thick the sheet under `shapes` is: the thinnest when they lie on several, the active one's when they lie on none. `boards`:
/// where the shapes lie, for a project with several sheets.
fn stock_under(
    d: &patiocnc_core::ProjectData,
    boards: Option<&Boards>,
    shapes: &Selection,
    active: ObjectId,
) -> f64 {
    use patiocnc_core::sheets::{or_first, Under};
    let under = boards.map(|b| b.under(&shapes.iter().copied().collect::<Vec<_>>()));
    match under.unwrap_or(Under::Nothing) {
        Under::One(t) => t,
        Under::Mixed(ts) => ts.into_iter().fold(f64::INFINITY, f64::min),
        Under::Nothing => or_first(d, active).stock.t,
    }
}

impl ReliefTool {
    /// A rebuild is being worked out.
    pub fn rebuilding(&self) -> bool {
        self.rebuild.is_some()
    }
}

impl App {
    /// How many closed shapes the selection holds, those of groups included.
    pub fn closed_selection(&self) -> usize {
        let lifted = ToolContext::of(&self.doc).lifted().and_then(Result::ok);
        let (d, sel) = match &lifted {
            Some(l) => (&l.data, &l.selection),
            None => (self.doc.data(), self.doc.selection()),
        };
        patiocnc_core::ids::positions(d, sel)
            .into_iter()
            .filter(|&i| {
                d.loops
                    .get(i)
                    .is_some_and(|l| l.closed() && l.pts.len() >= 6)
            })
            .count()
    }

    /// Builds the relief from the selected closed shapes and puts it on the stock where the shapes are (replacing a relief the project has).
    pub fn make_relief(&mut self, p: &Params) -> Result<String, String> {
        // the relief is made once, by the command: what the note says is read from the project afterwards
        let n = self.closed_selection() as u64;
        let replaced = self.doc.data().relief.is_some();
        let sel = self.doc.selection().clone();
        let r = patiocnc_core::commands::regen::build_relief(&mut self.doc, &sel, p);
        self.command(r)
            .unwrap_or_else(|| Err(tr("The relief could not be made.").to_string()))?;
        let d = self.doc.data();
        let Some(rel) = d.relief.as_ref() else {
            return Err(tr("The relief could not be made.").to_string());
        };
        let (w, h) = rel.size();
        let mut note = patiocnc_core::i18n::tr_nf(
            n,
            "Relief made from {n} shape: {w} × {h} mm, {z} mm high.",
            "Relief made from {n} shapes: {w} × {h} mm, {z} mm high.",
            &[
                ("w", &format!("{:.1}", w)),
                ("h", &format!("{:.1}", h)),
                ("z", &format!("{:.1}", rel.zmax)),
            ],
        );
        let thick = patiocnc_core::sheets::under_relief(d).unwrap_or(d.stock.t);
        if rel.zmax > thick + 1e-6 {
            note.push(' ');
            note += &tr_f(
                "It is taller than the stock ({t} mm): the carving depth is held to the stock.",
                &[("t", &format!("{thick:.1}"))],
            );
        }
        if replaced {
            note += tr(" It replaced the relief the project had.");
        }
        Ok(note)
    }

    /// Rebuilds the relief from shapes off the GUI thread, with its saved settings or `p`; a rebuild still running is cancelled.
    /// [`App::poll_relief_rebuild`] commits it.
    pub fn rebuild_relief(&mut self, p: Option<Params>) {
        if let Some((_, cancel)) = self.tools.reliefgen.rebuild.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let snapshot = self.doc.data().clone();
        let revision = self.doc.edit_ver();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        let job = crate::jobs::Job::spawn(&self.ctx, "relief-rebuild", move || {
            patiocnc_core::commands::regen::plan_relief_rebuild(
                &snapshot,
                revision,
                p.as_ref(),
                &stop,
            )
        });
        self.tools.reliefgen.rebuild = Some((job, cancel));
    }

    /// Commits a rebuild that is ready, when the project is still the one it was worked out on; says what happened.
    pub fn poll_relief_rebuild(&mut self) {
        let Some((job, _)) = &self.tools.reliefgen.rebuild else {
            return;
        };
        let staged = match job.poll() {
            crate::jobs::Poll::Running => return,
            crate::jobs::Poll::Lost => Err(tr("The relief could not be rebuilt.").to_string()),
            crate::jobs::Poll::Ready(r) => r,
        };
        self.tools.reliefgen.rebuild = None;
        let plan = match staged {
            Ok(plan) => plan,
            Err(e) => return self.say(Level::Warning, e),
        };
        let r = patiocnc_core::commands::regen::commit_plan(
            &mut self.doc,
            Some(tr("Rebuild relief")),
            plan,
        );
        match self.command(r) {
            Some(Ok(done)) => match done.note() {
                Some(n) => self.say(Level::Warning, n),
                None => self.say(
                    Level::Info,
                    tr("The relief was rebuilt from its shapes.").into(),
                ),
            },
            Some(Err(_)) => self.say(
                Level::Warning,
                tr("The drawing changed while the relief was being rebuilt: rebuild it again.")
                    .into(),
            ),
            None => {}
        }
    }
}

/// The settings a relief from shapes was built with and why it is out of date, as `commands::regen::shapes_relief` gives
/// them.
pub type Recipe = Option<(i64, Params, Option<String>)>;

/// [`patiocnc_core::commands::regen::shapes_relief`] of the project at edit version `edit_ver`, worked out once per
/// version: it fingerprints every point of the relief's shapes, too much for every frame of its card and window.
pub fn recipe(ctx: &egui::Context, edit_ver: u64, d: &patiocnc_core::model::ProjectData) -> Recipe {
    type Kept = std::sync::Arc<std::sync::Mutex<crate::memo::Memo<u64, Recipe>>>;
    let kept: Kept = ctx.data_mut(|m| {
        m.get_temp_mut_or_default::<Kept>(egui::Id::unique("relief_recipe"))
            .clone()
    });
    let mut memo = kept.lock().unwrap_or_else(|e| e.into_inner());
    memo.get(edit_ver, || {
        patiocnc_core::commands::regen::shapes_relief(d)
    })
    .clone()
}

/// [`patiocnc_core::why::relief_out_of_date`] of the project at edit version `edit_ver`, worked out once per version
/// (the export action asks every frame).
pub fn out_of_date(
    ctx: &egui::Context,
    edit_ver: u64,
    d: &patiocnc_core::model::ProjectData,
) -> Option<&'static str> {
    type Kept = std::sync::Arc<std::sync::Mutex<crate::memo::Memo<u64, Option<&'static str>>>>;
    let kept: Kept = ctx.data_mut(|m| {
        m.get_temp_mut_or_default::<Kept>(egui::Id::unique("relief_out_of_date"))
            .clone()
    });
    let mut memo = kept.lock().unwrap_or_else(|e| e.into_inner());
    *memo.get(edit_ver, || patiocnc_core::why::relief_out_of_date(d))
}

pub fn dialog(
    ctx: &egui::Context,
    tools: &mut crate::app::ToolWindows,
    doc: &crate::app::Document,
    (sheet, boards): (ObjectId, Option<&Boards>),
    anchor: egui::Pos2,
) -> Option<Params> {
    if !tools.reliefgen.open {
        tools.clear_note("relief");
        tools.reliefgen.editing = false;
        return None;
    }
    let d = doc.data();
    // nothing selected and a relief built from shapes: the window edits it, starting from the settings it was built with
    let saved = recipe(ctx, doc.edit_ver(), d);
    let n = patiocnc_core::ids::positions(d, doc.selection())
        .into_iter()
        .filter(|&i| {
            d.loops
                .get(i)
                .is_some_and(|l| l.closed() && l.pts.len() >= 6)
        })
        .count();
    let editing = n == 0 && saved.is_some();
    if editing && !tools.reliefgen.editing {
        if let Some((_, p, _)) = &saved {
            tools.reliefgen.params = *p;
        }
    }
    tools.reliefgen.editing = editing;
    let (mut apply, mut close) = (false, false);
    egui::Window::new("Relief from shapes").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Relief from shapes", anchor)).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Relief from shapes"), true, |ui| {
            ui.label(tr("Turns the selected closed shapes into a 3D relief: each one is raised to the height you set, with the profile you choose. A shape inside another one is a hole in it, as in a pocket. Where shapes overlap, the higher one wins."));
            ui.add_space(4.0);
            ui.label(tr("The relief is carved by a 3D relief operation, like an imported model. It remembers its shapes and settings: open this window with nothing selected (or Edit… in its card) to change the settings. When its shapes change, its card says it is out of date: Rebuild makes it again from the shapes as they are now, at their place and at full size."));
        }) { close = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
        ui.label(if editing { tr("Editing the relief built from shapes: OK builds it again from its shapes with these settings.").to_string() } else if n == 0 { tr("Select one or more closed shapes first.").to_string() } else { tr_n(n as u64, "{n} closed shape selected.", "{n} closed shapes selected.") });
        ui.add_space(6.0);
        let rounded = tools.reliefgen.params.profile == Profile::Rounded;
        let lw = [tr("Profile"), tr("Height"), tr("Background")].iter().copied().chain(rounded.then(|| tr("Edge width"))).map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        let t = &mut tools.reliefgen;
        egui::Grid::new("relief_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            crate::toolmgr::rlabel(ui, lw, tr("Profile"));
            ui.horizontal(|ui| {
                let tips = [tr("A flat top at the full height, with straight sides"), tr("A flat top with a rounded rim"), tr("Round over the whole shape, highest along the middle"), tr("A straight slope up to a ridge along the middle")];
                for ((pr, name), tip) in reliefshapes::PROFILES.iter().zip(tips) {
                    if ui.selectable_label(t.params.profile == *pr, tr(name)).tip(tip).clicked() { t.params.profile = *pr; }
                }
            });
            ui.end_row();
            crate::toolmgr::rlabel(ui, lw, tr("Height"));
            ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut t.params.height, 0.1, 200.0, 0.1, 2, "").tip(tr("How high the highest point stands above the lowest level")); ui.weak(crate::widgets::len_unit(ui)); });
            ui.end_row();
            if t.params.profile == Profile::Rounded {
                crate::toolmgr::rlabel(ui, lw, tr("Edge width"));
                ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut t.params.edge, 0.1, 200.0, 0.1, 2, "").tip(tr("How far in from the edge the rounding reaches")); ui.weak(crate::widgets::len_unit(ui)); });
                ui.end_row();
            }
            crate::toolmgr::rlabel(ui, lw, tr("Background"));
            ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut t.params.margin, 0.0, 200.0, 0.5, 2, "").tip(tr("Lowest-level material kept around the shapes, to be carved away")); ui.weak(crate::widgets::len_unit(ui)); });
            ui.end_row();
        });
        let stock_t = match patiocnc_core::sheets::under_relief(doc.data()).filter(|_| editing) {
            Some(t) => t,
            None => stock_under(doc.data(), boards, doc.selection(), sheet),
        };
        if tools.reliefgen.params.height > stock_t + 1e-6 { crate::msg::line(ui, Level::Warning, &tr_f("Taller than the stock ({t}): the carving depth is held to the stock.", &[("t", &crate::widgets::fmt_len(ui, stock_t))])); }
        if doc.data().relief.is_some() && !editing { ui.weak(tr("The project already has a relief: this replaces it.")); }
        if let Some(m) = tools.note_for("relief") { crate::msg::line(ui, Level::Warning, m); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(n > 0 || editing, egui::Button::new(tr("OK"))).on_disabled_hover_text(tr("Select the closed outlines to raise first")).on_hover_text(tr("Make the relief and close the window")).clicked() { apply = true; }
            if ui.button(tr("Cancel")).clicked() { close = true; }
        });
        });
    }));
    if close {
        tools.reliefgen.open = false;
    }
    apply.then_some(tools.reliefgen.params)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_shapes_become_a_relief_that_can_be_undone() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops
                .push(patiocnc_core::shapes::new_circle([50.0, 50.0], 20.0, None));
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection([id].into_iter().collect());
        assert_eq!(a.closed_selection(), 1);
        let note = a
            .make_relief(&Params {
                height: 6.0,
                ..Params::default()
            })
            .unwrap();
        assert!(
            note.contains("1 shape") && note.contains("6.0 mm high"),
            "{note}"
        );
        let r = a.doc.data().relief.as_ref().unwrap();
        assert!(
            (r.x - 30.0).abs() < 0.5 && (r.y - 30.0).abs() < 0.5 && (r.zmax - 6.0).abs() < 1e-9
        );
        // nothing selected: refused, project unchanged
        a.doc.sel_mut().clear();
        a.edit(None, |d| {
            d.relief = None;
        });
        assert!(a.make_relief(&Params::default()).is_err());
        assert!(a.doc.data().relief.is_none());
    }

    #[test]
    fn a_relief_from_shapes_is_rebuilt_off_the_thread_and_its_window_edits_it() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![patiocnc_core::shapes::new_circle([50.0, 50.0], 20.0, None)];
            patiocnc_core::ids::normalize(d);
        });
        let id = a.doc.data().loops[0].id;
        let one: patiocnc_core::selection::Selection = [id].into_iter().collect();
        a.doc.set_selection(one.clone());
        let p = Params {
            height: 6.0,
            profile: Profile::Rounded,
            ..Params::default()
        };
        a.make_relief(&p).unwrap();
        let built = a.doc.data().relief.clone();
        let r = patiocnc_core::commands::translate_selection(&mut a.doc, &one, 10.0, 0.0);
        a.command(r);
        let (_, _, stale) = patiocnc_core::commands::regen::shapes_relief(a.doc.data()).unwrap();
        assert!(stale.is_some(), "out of date once its shape moved");
        a.rebuild_relief(None);
        let t0 = std::time::Instant::now();
        while a.tools.reliefgen.rebuilding() {
            assert!(t0.elapsed().as_secs() < 30, "the rebuild finishes");
            std::thread::sleep(std::time::Duration::from_millis(5));
            a.poll_relief_rebuild();
        }
        let rel = a.doc.data().relief.clone().unwrap();
        assert_ne!(Some(&rel), built.as_ref());
        assert!(
            (rel.x - 40.0).abs() < 0.5,
            "it follows the moved shape: {}",
            rel.x
        );
        let (_, _, stale) = patiocnc_core::commands::regen::shapes_relief(a.doc.data()).unwrap();
        assert!(stale.is_none());
        // opened with nothing selected, the window edits it with the settings it was built with
        a.doc.set_selection(Default::default());
        a.tools.reliefgen.params = Params::default();
        a.tools.reliefgen.open = true;
        let ctx = egui::Context::default();
        let _ = crate::headless::run_pass(&ctx, egui::RawInput::default(), |ctx| {
            dialog(
                ctx,
                &mut a.tools,
                &a.doc,
                (ObjectId::NONE, None),
                egui::Pos2::ZERO,
            );
        });
        assert!(a.tools.reliefgen.editing);
        assert_eq!(a.tools.reliefgen.params.profile, Profile::Rounded);
        assert!((a.tools.reliefgen.params.height - 6.0).abs() < 1e-9);
    }

    #[test]
    fn the_window_measures_against_the_sheet_under_the_shapes() {
        use patiocnc_core::{ids, shapes};
        let mut d = shapes::blank_project().data;
        d.loops.clear();
        let mut thin = d.stock.clone();
        (thin.w, thin.h, thin.t) = (300.0, 300.0, 6.0);
        d.sheets.push(patiocnc_core::model::Sheet {
            id: ObjectId::NONE,
            x: d.stock.w + 50.0,
            y: 0.0,
            stock: thin,
            clamps: None,
        });
        for x in [50.0, d.stock.w + 150.0, d.stock.w + 900.0] {
            let c = shapes::new_circle([x, 100.0], 20.0, None);
            d.loops.push(c);
        }
        ids::normalize(&mut d);
        let (first, second, t) = (ObjectId::NONE, d.sheets[0].id, d.stock.t);
        let boards = Boards::new(&d);
        let on = |shapes: &[usize], active| {
            let sel = shapes.iter().map(|&i| d.loops[i].id).collect();
            stock_under(&d, Some(&boards), &sel, active)
        };
        assert_eq!((on(&[0], second), on(&[1], first)), (t, 6.0));
        assert_eq!(on(&[0, 1], first), 6.0);
        assert_eq!((on(&[2], first), on(&[2], second)), (t, 6.0));
        d.sheets.clear();
        assert_eq!(stock_under(&d, None, &Default::default(), first), t);
    }
}
