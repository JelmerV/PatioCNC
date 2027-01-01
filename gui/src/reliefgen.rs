//! Relief from shapes: closed shapes get a height and a profile (flat top, rounded edge, dome, slope) and become a height map, carved by
//! the 3D relief operation like an imported model. The relief keeps its recipe (Ext 5j): opened with no shapes selected, the
//! tool edits it (its saved settings, and Apply rebuilds it); when its shapes change it is out of date, and its card offers to
//! rebuild it or keep it as it is. A rebuild is worked out off the GUI thread and committed only if the project did not change
//! meanwhile; a newer one cancels it.
use crate::app::{App, Level};
use crate::fields::{self, row::Section};
use crate::theme::space;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{n_, tr, tr_f, tr_n};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::reliefshapes::{self, Params, Profile};
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldKind;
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
    /// The tool edits the project's relief from shapes (its settings were loaded): Apply rebuilds it.
    pub editing: bool,
    /// How many closed shapes were selected, at which edit version and with what selected: groups are opened up to count theirs.
    closed: Option<(u64, Selection, usize)>,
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
/// version: it fingerprints every point of the relief's shapes, too much for every frame of its card and its tool.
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

pub const HELP: &[&str] = &[
    n_("Turns the selected closed shapes into a 3D relief: each one is raised to the height you set, with the profile you choose. A shape inside another one is a hole in it, as in a pocket. Where shapes overlap, the higher one wins."),
    n_("The relief is carved by a 3D relief operation, like an imported model. It remembers its shapes and settings: open this tool with nothing selected (or Edit… in its card) to change the settings. When its shapes change, its card says it is out of date: Rebuild makes it again from the shapes as they are now, at their place and at full size."),
];

/// How many closed shapes there are to raise, counted once for a selection.
fn to_raise(app: &App) -> usize {
    let known = app.tools.reliefgen.closed.as_ref();
    known
        .filter(|(ver, sel, _)| *ver == app.doc.edit_ver() && sel == app.doc.selection())
        .map_or_else(|| app.closed_selection(), |(_, _, n)| *n)
}

/// Why there is nothing to raise.
pub fn why(app: &App) -> Option<String> {
    let none = !app.tools.reliefgen.editing && to_raise(app) == 0;
    none.then(|| tr("Select the closed outlines to raise first").into())
}

impl App {
    /// Commits a rebuild that is ready, and takes over the settings of a relief that the tool starts to edit: with no shape to raise
    /// selected and a relief built from shapes, it edits that one.
    pub fn follow_relief(&mut self, ctx: &egui::Context) {
        self.poll_relief_rebuild();
        if !self.tools.reliefgen.open {
            self.tools.clear_note("relief");
            self.tools.reliefgen.editing = false;
            return;
        }
        let n = to_raise(self);
        let met = (self.doc.edit_ver(), self.doc.selection().clone(), n);
        self.tools.reliefgen.closed = Some(met);
        let saved = match n {
            0 => recipe(ctx, self.doc.edit_ver(), self.doc.data()),
            _ => None,
        };
        let t = &mut self.tools.reliefgen;
        let starts = !t.editing;
        t.editing = saved.is_some();
        if let Some((_, p, _)) = saved.filter(|_| starts) {
            t.params = p;
        }
    }

    pub fn apply_relief(&mut self) {
        let p = self.tools.reliefgen.params;
        if self.tools.reliefgen.editing {
            self.rebuild_relief(Some(p));
            return self.close_tool_windows();
        }
        match self.make_relief(&p) {
            Ok(note) => {
                self.tools.note = None;
                self.say(Level::Info, note);
                self.close_tool_windows();
            }
            Err(e) => self.tools.note = Some(("relief", e)),
        }
    }
}

const fn up_to_200(min: f64, speed: f64) -> FieldKind {
    FieldKind::Length {
        min,
        max: 200.0,
        speed,
        decimals: 2,
    }
}

impl App {
    pub fn relief_form(&mut self, ui: &mut Ui) {
        let app = self;
        let n = to_raise(app);
        let editing = app.tools.reliefgen.editing;
        ui.label(if editing {
            tr("Editing the relief built from shapes: Apply builds it again from its shapes with these settings.").to_string()
        } else if n == 0 {
            tr("Select one or more closed shapes first.").to_string()
        } else {
            tr_n(
                n as u64,
                "{n} closed shape selected.",
                "{n} closed shapes selected.",
            )
        });
        ui.add_space(space::S);
        let p = &mut app.tools.reliefgen.params;
        let names: Vec<&str> = (reliefshapes::PROFILES.iter())
            .map(|(_, name)| tr(name))
            .collect();
        let now = reliefshapes::PROFILES
            .iter()
            .position(|(profile, _)| *profile == p.profile)
            .unwrap_or(0);
        let mut chosen = None;
        let wide = crate::widgets::combo_fit(ui, &names);
        let mut section = Section::new("relief_form")
            .custom("profile", tr("Profile"), wide, |ui, w| {
                let tips = [
                    tr("A flat top at the full height, with straight sides"),
                    tr("A flat top with a rounded rim"),
                    tr("Round over the whole shape, highest along the middle"),
                    tr("A straight slope up to a ridge along the middle"),
                ];
                let (c, r) = fields::choice(ui, "relief_profile", w, &names, &tips, now);
                chosen = c;
                r
            })
            .number("height", tr("Height"), up_to_200(0.1, 0.1), &mut p.height)
            .tip(tr(
                "How high the highest point stands above the lowest level",
            ));
        if p.profile == Profile::Rounded {
            section = section
                .number("edge", tr("Edge width"), up_to_200(0.1, 0.1), &mut p.edge)
                .tip(tr("How far in from the edge the rounding reaches"));
        }
        section
            .number(
                "margin",
                tr("Background"),
                up_to_200(0.0, 0.5),
                &mut p.margin,
            )
            .tip(tr(
                "Lowest-level material kept around the shapes, to be carved away",
            ))
            .show(ui);
        if let Some((profile, _)) = chosen.and_then(|i| reliefshapes::PROFILES.get(i)) {
            p.profile = *profile;
        }
        let height = p.height;
        let boards = patiocnc_core::sheets::several(app.doc.data()).then(|| app.boards());
        let d = app.doc.data();
        let under = patiocnc_core::sheets::under_relief(d).filter(|_| editing);
        let thick = under.unwrap_or_else(|| {
            let (sel, sheet) = (app.doc.selection(), app.active_sheet());
            stock_under(d, boards.as_deref(), sel, sheet)
        });
        if height > thick + 1e-6 {
            ui.add_space(space::S);
            let t = crate::widgets::fmt_len(ui, thick);
            let held = tr_f(
                "Taller than the stock ({t}): the carving depth is held to the stock.",
                &[("t", &t)],
            );
            crate::msg::line(ui, Level::Warning, &held);
        }
        if d.relief.is_some() && !editing {
            ui.add_space(space::S);
            ui.weak(tr("The project already has a relief: this replaces it."));
        }
    }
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
    fn a_relief_from_shapes_is_rebuilt_off_the_thread_and_its_tool_edits_it() {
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
        // opened with nothing selected, the tool edits it with the settings it was built with
        a.doc.set_selection(Default::default());
        a.tools.reliefgen.params = Params::default();
        a.tools.reliefgen.open = true;
        let ctx = egui::Context::default();
        a.follow_relief(&ctx);
        assert!(a.tools.reliefgen.editing);
        assert_eq!(a.tools.reliefgen.params.profile, Profile::Rounded);
        assert!((a.tools.reliefgen.params.height - 6.0).abs() < 1e-9);
    }

    #[test]
    fn the_tool_measures_against_the_sheet_under_the_shapes() {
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
