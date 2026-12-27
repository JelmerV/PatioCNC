//! Generating the toolpath in the background and running the checks.
use super::*;
use eframe::egui;
use patiocnc_core::checks::job;
use patiocnc_core::i18n::tr;
use patiocnc_core::toolpath::{Note, NoteCode};
use std::sync::Arc;

impl App {
    /// True while the toolpath on hand does not match the drawing yet (a change waits, or the new toolpath is being worked out).
    pub fn gen_stale(&self) -> bool {
        self.tp.gen_stale()
    }

    /// Whether to start generation immediately when the pointer is released.
    pub fn wants_toolpaths(&self) -> bool {
        patiocnc_core::workflow::generates(self.ui.step) || self.ui.win.export
    }

    /// The toolpaths are out of date and waiting for idle time in Design.
    pub fn gen_deferred(&self) -> bool {
        self.tp.state.gen_pending && self.tp.jobs.gen_job.is_none() && !self.wants_toolpaths()
    }

    /// A toolpath is being worked out (or starts on the next frame).
    pub fn gen_running(&self) -> bool {
        self.tp.jobs.gen_job.is_some() || (self.tp.state.gen_pending && self.wants_toolpaths())
    }

    /// Stops a running generation whose result would be out of date.
    pub fn cancel_generation(&mut self) {
        if let Some(cancel) = self.tp.jobs.gen_cancel.take() {
            cancel.cancel();
        }
        self.tp.jobs.gen_job = None;
        self.tp.jobs.gen_started = None;
    }

    /// Start after the pointer is released, or after a short quiet period in Design.
    pub fn schedule_generation(&mut self, ctx: &egui::Context, busy: bool) {
        if busy || !self.tp.state.gen_pending {
            self.tp.jobs.design_idle = None;
            return;
        }
        if !self.wants_toolpaths() {
            // An empty drawing has no toolpath to warm up.
            if self.doc.data().ops.is_empty() && self.tp.state.output.is_none() {
                return;
            }
            let now = ctx.input(|i| i.time);
            let version = self.doc.edit_ver();
            let (_, since) = self
                .tp
                .jobs
                .design_idle
                .filter(|&(v, _)| v == version)
                .unwrap_or((version, now));
            self.tp.jobs.design_idle = Some((version, since));
            let remaining = 0.4 - (now - since);
            if remaining > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
                return;
            }
        }
        self.tp.jobs.design_idle = None;
        self.start_generation();
    }

    /// While a newer toolpath is on its way: the operations of the one on screen that the changes since have made out of date (indices
    /// into the project it was made from, like `Move::op`). `None` when the toolpath on screen is current.
    pub fn stale_ops(&mut self) -> Option<std::collections::BTreeSet<usize>> {
        let open = self.tp.gen_stale().then(|| self.open_job()).flatten();
        self.tp.stale_ops(&self.doc, open.as_deref())
    }

    /// [`Self::stale_ops`] for each sheet.
    pub fn stale(&mut self) -> Option<patiocnc_core::stale::Stale> {
        let open = self.tp.gen_stale().then(|| self.open_job()).flatten();
        self.tp.stale(&self.doc, open.as_deref()).cloned()
    }

    /// Starts working out the toolpath on a worker thread, so the window keeps answering while a big job is generated.
    /// If an older job is still running, sets its cancellation flag and starts the newer request at once.
    pub fn start_generation(&mut self) {
        // Scene hook (`PATIOCNC_STALE_DEMO`): once the first toolpath is in, keep the next generation stalled so the updating state stays visible.
        if self.scenes.stale_demo.is_some() && self.tp.state.output.is_some() {
            return;
        }
        if !self.tabs_looked_up() {
            // it starts when they are
            self.tp.state.gen_pending = true;
            return;
        }
        if let Some(cancel) = self.tp.jobs.gen_cancel.take() {
            cancel.cancel();
        }
        self.tp.state.gen_pending = false;
        let units = if self.ui.imperial {
            Units::Imperial
        } else {
            Units::Metric
        };
        let data = std::sync::Arc::new(self.whole_job_told());
        self.tp.state.gen_from = Some(std::sync::Arc::clone(&data));
        self.tp.state.gen_units = Some(units);
        let cache = self.tp.state.gen_cache.clone();
        let cancel = patiocnc_core::toolpath::Cancel::new();
        let worker_cancel = cancel.clone();
        self.tp.jobs.gen_job = Some(crate::jobs::Job::spawn(&self.ctx, "toolpath", move || {
            let t = std::time::Instant::now();
            let r = patiocnc_core::sheets::generate_cached(&data, units, &cache, &worker_cancel);
            (r, t.elapsed().as_secs_f64() * 1000.0)
        }));
        self.tp.jobs.gen_cancel = Some(cancel);
        self.tp.jobs.gen_started = Some(std::time::Instant::now());
    }

    /// Picks up a finished toolpath; true while one is still being worked out.
    pub fn poll_generation(&mut self) -> bool {
        let Some(job) = &self.tp.jobs.gen_job else {
            return false;
        };
        match job.poll() {
            crate::jobs::Poll::Ready((Ok(parts), ms)) => {
                self.tp.jobs.gen_job = None;
                self.tp.jobs.gen_cancel = None;
                self.tp.jobs.gen_started = None;
                self.apply_generated(Ok(parts), ms);
                false
            }
            crate::jobs::Poll::Ready((Err(patiocnc_core::toolpath::GenError::Failed(e)), ms)) => {
                self.tp.jobs.gen_job = None;
                self.tp.jobs.gen_cancel = None;
                self.tp.jobs.gen_started = None;
                self.apply_generated(Err(*e), ms);
                false
            }
            crate::jobs::Poll::Ready((Err(patiocnc_core::toolpath::GenError::Cancelled), ms)) => {
                self.record_generation(ms, true);
                self.tp.jobs.gen_job = None;
                self.tp.jobs.gen_cancel = None;
                self.tp.jobs.gen_started = None;
                false
            }
            crate::jobs::Poll::Running => true,
            crate::jobs::Poll::Lost => {
                // the worker stopped without an answer (a bug in the generator): say so instead of waiting for ever
                self.tp.jobs.gen_job = None;
                self.tp.jobs.gen_cancel = None;
                self.tp.jobs.gen_started = None;
                self.apply_generated(Err(generator_lost()), 0.0);
                false
            }
        }
    }

    /// Blocks until the toolpath matches the drawing right now (tests only; production Save/Export never wait).
    #[cfg(test)]
    pub fn finish_generation(&mut self) {
        if self.tp.state.gen_pending {
            // a newer change is waiting: cancel any outdated worker and compute the latest synchronously
            if let Some(cancel) = self.tp.jobs.gen_cancel.take() {
                cancel.cancel();
            }
            self.tp.jobs.gen_job = None;
            self.tp.jobs.gen_started = None;
            self.regenerate();
            return;
        }
        if let Some(job) = self.tp.jobs.gen_job.take() {
            self.tp.jobs.gen_cancel = None;
            self.tp.jobs.gen_started = None;
            match job.wait() {
                Some((Ok(parts), ms)) => self.apply_generated(Ok(parts), ms),
                Some((Err(patiocnc_core::toolpath::GenError::Failed(e)), ms)) => {
                    self.apply_generated(Err(*e), ms)
                }
                Some((Err(patiocnc_core::toolpath::GenError::Cancelled), _)) => self.regenerate(),
                None => self.apply_generated(Err(generator_lost()), 0.0),
            }
        }
    }

    /// Blocks until the running toolpath checks are in and applies them as `poll_checks` does (tests only).
    #[cfg(test)]
    pub fn finish_checks(&mut self) {
        if let Some(job) = self.tp.jobs.checks_job.take() {
            self.tp.jobs.checks_job = Some(job.finished());
            self.poll_checks();
        }
    }

    /// Blocks until the lines of *What this will do* are read (tests only).
    #[cfg(test)]
    pub fn finish_summary(&mut self) {
        while self.tp.state.output.is_some() {
            if (self.tp).read_summary(&self.ctx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// No background work is running or waiting to start: the toolpath and its checks match the drawing (tests only).
    #[cfg(test)]
    pub fn background_idle(&self) -> bool {
        !self.tp.state.gen_pending
            && self.tp.jobs.gen_job.is_none()
            && self.tp.jobs.checks_job.is_none()
    }

    /// Works out the toolpath synchronously on the calling thread (tests only).
    #[cfg(test)]
    pub fn regenerate(&mut self) {
        self.after_doc_edit();
        if let Some(cancel) = self.tp.jobs.gen_cancel.take() {
            cancel.cancel();
        }
        self.tp.jobs.gen_job = None;
        self.tp.jobs.gen_started = None;
        self.tp.state.gen_pending = false;
        let units = if self.ui.imperial {
            Units::Imperial
        } else {
            Units::Metric
        };
        let data = std::sync::Arc::new(self.whole_job().into_owned());
        self.tp.state.gen_from = Some(std::sync::Arc::clone(&data));
        self.tp.state.gen_units = Some(units);
        let t = std::time::Instant::now();
        let r = patiocnc_core::sheets::generate_cached(
            &data,
            units,
            &self.tp.state.gen_cache,
            &patiocnc_core::toolpath::Cancel::never(),
        )
        .map_err(|e| match e {
            patiocnc_core::toolpath::GenError::Failed(e) => *e,
            patiocnc_core::toolpath::GenError::Cancelled => generator_lost(),
        });
        self.apply_generated(r, t.elapsed().as_secs_f64() * 1000.0);
    }

    /// The usage recorder's generation hook: how long, which operation kinds, and the size of the drawing and of the result
    /// in powers of ten (never the project's own numbers).
    fn record_generation(&self, ms: f64, cancelled: bool) {
        use patiocnc_core::usage::{bucket, Event, Kinds};
        // the project the toolpath was made from: the one sent (`gen_from`) when cancelled, else the one applied
        // (`out_from`), which then has the moves
        let applied = (!cancelled)
            .then_some(self.tp.state.out_from.as_deref())
            .flatten();
        let d = applied
            .or(self.tp.state.gen_from.as_deref())
            .unwrap_or(self.doc.data());
        let moves = match applied {
            Some(_) => self.tp.state.output.as_ref().map_or(0, |o| o.moves.len()),
            None => 0,
        };
        let stats = self.tp.state.gen_cache.stats();
        crate::usage::record(Event::Generation {
            ms: ms.clamp(0.0, f64::from(u32::MAX)) as u32,
            cancelled,
            kinds: d.ops.iter().map(|o| o.p.kind).collect::<Kinds>(),
            shapes: bucket(d.loops.len() as u64),
            moves: bucket(moves as u64),
            cache_hit: crate::usage::cache_hit(stats.prepare_hits + stats.plan_hits),
        });
    }

    pub(crate) fn apply_generated(
        &mut self,
        r: Result<Vec<patiocnc_core::sheets::SheetOutput>, Note>,
        ms: f64,
    ) {
        self.tp.state.out_ver += 1;
        // the program this one replaces is freed beside the window: a big one is millions of lines, and freeing them took a frame
        let old = (
            self.tp.state.output.take(),
            std::mem::take(&mut self.tp.state.others),
            self.tp.state.first.take(),
            self.tp.state.out_from.take(),
        );
        let were: Vec<_> = old.2.iter().chain(&old.1).map(|p| p.id).collect();
        if old.0.is_some() {
            // a line picked was of the program before
            self.ui.v3.goto_line = None;
            // nothing waits for it: the job is let go at once
            drop(crate::jobs::Job::spawn(
                &self.ctx,
                "free-output",
                move || drop(old),
            ));
        }
        match r {
            Ok(parts) => {
                self.tp.state.out_from = self.tp.state.gen_from.take();
                self.tp.state.out_units = self.tp.state.gen_units;
                if let Some(k) = self.scenes.stale_demo {
                    if let Some(id) = self.doc.data().ops.get(k).map(|o| o.id) {
                        let r = patiocnc_core::commands::edit_operation(
                            &mut self.doc,
                            None,
                            id,
                            false,
                            |o| o.p.depth = (o.p.depth - 1.0).max(0.5),
                        );
                        self.command(r);
                    }
                }
                let mut parts = parts.into_iter().map(|p| SheetPart {
                    index: p.index,
                    id: p.id,
                    data: p.data,
                    output: std::sync::Arc::new(p.out),
                });
                self.tp.state.first = parts.next();
                self.tp.state.others = parts.collect();
                let first = self.tp.state.first.as_ref();
                self.tp.state.output = first.map(|p| std::sync::Arc::clone(&p.output));
                self.tp.state.gen_error = None;
            }
            Err(mut e) => {
                e.text = e.sentence();
                self.tp.state.output = None;
                self.tp.state.out_from = None;
                self.tp.state.gen_error = Some(e);
            }
        }
        // the sheets are picked by their place in the list: the pick stays with the sheet, or goes to the first one when it is gone
        let st = &self.tp.state;
        let are: Vec<_> = st.first.iter().chain(&st.others).map(|p| p.id).collect();
        let place = |part: usize| Some(are.iter().position(|id| Some(id) == were.get(part)));
        let now = |part: usize| match place(part).filter(|_| part < were.len()) {
            Some(at) => at.unwrap_or(0),
            None => part,
        };
        self.tp.state.gcode_part = now(self.tp.state.gcode_part);
        let v3 = &mut self.ui.v3;
        // the 3D view aims at a part once, when it shows another one than it was built for: what stands there of a sheet that is gone is
        // of no part of this program, so the camera goes to the one that takes its place
        let built = were.get(v3.built_part);
        let gone =
            built.is_some_and(|id| !are.contains(id) && (v3.built_part > 0 || !are.is_empty()));
        (v3.part, v3.built_part) = (now(v3.part), now(v3.built_part));
        if gone {
            v3.built_part = usize::MAX;
        }
        self.tp.state.gen_ms = ms;
        self.record_generation(ms, false);
        // the warnings are worked out beside the UI: they replay the whole program. The ones of the program before stay until the
        // new ones replace them (`checks_ver` says they are not about this one), unless there is no program at all
        self.tp.jobs.checks_job = None;
        if self.tp.state.output.is_none() {
            self.tp.clear_checks();
        }
        // a warning picked, or a jump to its move, was of the program before
        self.ui.check_sel = None;
        self.ui.v3.goto_mv = None;
        // a newer change is already waiting: its toolpath gets the checks, not this one
        if self.tp.state.gen_pending {
            return;
        }
        let Some((made, parts)) = self.programs() else {
            return;
        };
        let ver = self.tp.state.out_ver;
        let debug_checks = self.scenes.debug_checks;
        self.tp.jobs.checks_job = Some(crate::jobs::Job::spawn(&self.ctx, "checks", move || {
            let found = job::run(&made, &programs_of(&parts));
            if debug_checks {
                eprintln!(
                    "checks: {} findings, tool0 flute {:?}",
                    found.len(),
                    made.tools.first().map(|t| (t.flute, t.shank))
                );
            }
            (ver, found)
        }));
    }

    /// The project the programs on hand were made from, and the program of each sheet.
    fn programs(&self) -> Option<(Arc<ProjectData>, Vec<SheetPart>)> {
        let st = &self.tp.state;
        st.output.as_ref()?;
        let parts = st.first.iter().chain(&st.others).cloned().collect();
        Some((st.out_from.clone()?, parts))
    }

    /// Where the toolpath of each sheet stands on the canvas, in the order of the parts: where that sheet lies now, because a sheet
    /// moves with everything on it. `None` for one that is gone.
    pub fn part_places(&self) -> Vec<Option<[f64; 2]>> {
        let (st, now) = (&self.tp.state, patiocnc_core::sheets::all(self.doc.data()));
        (st.first.iter().chain(&st.others))
            .map(|p| now.iter().find(|s| s.id == p.id).map(|s| [s.x, s.y]))
            .collect()
    }

    /// Takes over what was found in the programs of version `v`, unless they are gone.
    fn take_checks(&mut self, v: u64, found: job::Found) {
        let made = self.tp.state.out_from.clone();
        if let Some(made) = made.filter(|_| v == self.tp.state.out_ver) {
            // the drawing shows the clamps every sheet shares: a hit on a sheet with clamps of its own marks none of them
            let shared: Vec<_> = (found.iter())
                .filter(|(_, f)| !patiocnc_core::sheets::has_own_clamps(&made, f.sheet))
                .cloned()
                .collect();
            self.tp.state.clamp_hits = patiocnc_core::checks::clamp_hits(&shared);
            self.tp.state.clamps_checked = made.clamps.len();
            self.tp.state.checks.set(found, &made);
            // the finding that was picked was one of the list before
            self.ui.check_sel = None;
            self.tp.state.checks_ver = v;
        }
    }

    /// Pick up finished warnings; true while they are still being worked out.
    pub fn poll_checks(&mut self) -> bool {
        let Some(job) = &self.tp.jobs.checks_job else {
            return false;
        };
        match job.poll() {
            crate::jobs::Poll::Ready((v, f)) => {
                self.take_checks(v, f);
                self.tp.jobs.checks_job = None;
                // Scene hook (`PATIOCNC_CHECK_SHOW`): press "Show in 3D" on this warning.
                if let Some(i) = self.scenes.check_show {
                    if i < self.tp.state.checks.len() {
                        crate::checkui::show_in_3d(&self.tp, &mut self.ui, i);
                    }
                }
                false
            }
            crate::jobs::Poll::Running => true,
            // the toolpath is still good, and so is what the generator said about it: what is missing is said beside that
            crate::jobs::Poll::Lost => {
                self.tp.jobs.checks_job = None;
                if let Some((made, parts)) = self.programs() {
                    let found = job::unchecked(&made, &programs_of(&parts));
                    self.take_checks(self.tp.state.out_ver, found);
                }
                false
            }
        }
    }
}

fn programs_of(parts: &[SheetPart]) -> Vec<job::Program<'_>> {
    (parts.iter())
        .map(|p| job::Program {
            index: p.index,
            data: &p.data,
            out: &p.output,
        })
        .collect()
}

/// The worker stopped without an answer: a fault in the generator.
pub(super) fn generator_lost() -> Note {
    Note::error(NoteCode::Internal, tr("The toolpath could not be generated (internal error). Please report it with the project file."))
}

#[cfg(test)]
mod paused_tests {
    use crate::app::{App, Step};
    use eframe::egui;

    fn frame(a: &mut App, ctx: &egui::Context) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 900.0),
            )),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
    }

    #[test]
    fn design_waits_for_idle_and_operations_starts_generation_immediately() {
        let ctx = egui::Context::default();
        // one pass a frame: when egui runs a second pass (a window sizing itself), it polls a quick job to its end before the checks below
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.finish_generation();
        assert!(a.tp.state.output.is_some() && !a.gen_stale());
        a.ui.step = Step::Operations;
        a.edit(None, |d| d.stock.w += 1.0);
        frame(&mut a, &ctx);
        assert!(
            a.tp.jobs.gen_job.is_some(),
            "Operations works the toolpath out"
        );
        // Edits in Design cancel older work and postpone generation while editing continues.
        a.ui.step = Step::Design;
        assert!(a.drawing_findings().is_empty());
        for k in 0..3 {
            a.edit(None, |d| {
                d.loops[0]
                    .pts
                    .iter_mut()
                    .step_by(2)
                    .for_each(|x| *x += 300_000 + k)
            });
            assert!(
                a.tp.jobs.gen_job.is_none(),
                "the edit stopped the job (edit {k})"
            );
            frame(&mut a, &ctx);
            assert!(a.tp.jobs.gen_job.is_none(), "no job in Design (edit {k})");
        }
        assert!(a.gen_deferred() && !a.gen_running());
        let found = a.drawing_findings();
        assert!(
            found
                .iter()
                .any(|f| f.kind == patiocnc_core::checks::Kind::OutsideStock),
            "the drawing warnings follow the edits: {found:?}"
        );
        // Entering Operations skips the idle delay.
        a.ui.step = Step::Operations;
        frame(&mut a, &ctx);
        assert!(
            a.tp.jobs.gen_job.is_some() && !a.gen_deferred(),
            "one job on entering Operations"
        );
        a.finish_generation();
        assert!(!a.gen_stale());
    }

    #[test]
    fn idle_design_prepares_the_latest_edit_without_a_tab_switch() {
        let ctx = egui::Context::default();
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.ui.step = Step::Design;
        let schedule = |a: &mut App, time, busy| {
            let _ = crate::headless::run_pass(
                &ctx,
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| a.schedule_generation(ctx, busy),
            );
        };
        schedule(&mut a, 0.0, false);
        a.edit(None, |d| d.stock.t += 1.0);
        schedule(&mut a, 0.3, false);
        schedule(&mut a, 0.6, false);
        assert!(a.gen_deferred(), "the latest edit resets the idle delay");
        schedule(&mut a, 0.8, true);
        schedule(&mut a, 0.9, false);
        assert!(
            a.gen_deferred(),
            "the pointer release starts a new idle period"
        );
        schedule(&mut a, 1.4, false);
        assert!(
            a.tp.jobs.gen_job.is_some(),
            "generation starts while still in Design"
        );
        a.finish_generation();
        let generated = a.tp.state.out_from.as_ref().unwrap();
        assert_eq!(generated.stock.t, a.doc.data().stock.t);
        assert!(!a.gen_stale());
    }

    #[test]
    fn export_from_design_works_the_toolpath_out() {
        let ctx = egui::Context::default();
        let mut a = App::new(None);
        a.open(&format!(
            "{}/../tests/data/two_ops_toolchange.project.json",
            env!("CARGO_MANIFEST_DIR")
        ));
        a.finish_generation();
        a.ui.step = Step::Design;
        a.edit(None, |d| d.stock.t += 1.0);
        frame(&mut a, &ctx);
        assert!(a.gen_deferred());
        assert!(
            (crate::app::actions::action(crate::app::actions::ActionId::SetupSheet).why)(&a)
                .is_none(),
            "Setup sheet can start the paused toolpath"
        );
        a.ui.win.export = true;
        frame(&mut a, &ctx);
        assert!(
            a.tp.jobs.gen_job.is_some(),
            "the export window waits for a toolpath, so it starts one"
        );
    }
}
