//! Generating the toolpath in the background and running the checks.
use super::*;
use eframe::egui;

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
        self.tp
            .stale_ops(&self.doc, self.canvas.part_edit.as_deref())
    }

    /// [`Self::stale_ops`] for each sheet.
    pub fn stale(&mut self) -> Option<patiocnc_core::stale::Stale> {
        let part = self.canvas.part_edit.as_deref();
        self.tp.stale(&self.doc, part).cloned()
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

    /// Whether the "What this will do" lines (`tp.state.summary`) are those of `out`, the program of output version and part `key`. If
    /// not, they are read from it on a worker thread (it reads every line: seconds for a big program, which froze the window) and this
    /// says false until they are in.
    pub fn summary_for(&mut self, key: (u64, usize), out: &std::sync::Arc<Output>) -> bool {
        if self.tp.state.summary.as_ref().is_some_and(|s| s.0 == key) {
            return true;
        }
        if let Some((k, job)) = &self.tp.jobs.summary_job {
            if *k == key {
                let rows = match job.poll() {
                    crate::jobs::Poll::Running => return false,
                    crate::jobs::Poll::Ready(rows) => rows,
                    crate::jobs::Poll::Lost => Vec::new(),
                };
                self.tp.jobs.summary_job = None;
                self.tp.state.summary = Some((key, rows));
                return true;
            }
        }
        let units = if self.ui.imperial {
            Units::Imperial
        } else {
            Units::Metric
        };
        // of one sheet the project itself, of several what is cut from this one
        let st = &self.tp.state;
        let whole = (st.out_from.clone()).filter(|d| !patiocnc_core::sheets::several(d));
        let data = whole
            .or_else(|| Some(std::sync::Arc::clone(&st.part(key.1)?.data)))
            .unwrap_or_else(|| std::sync::Arc::new(self.doc.data().clone()));
        let out = std::sync::Arc::clone(out);
        let job = crate::jobs::Job::spawn(&self.ctx, "summary", move || {
            patiocnc_core::summary::describe(&data, &out, units)
        });
        self.tp.jobs.summary_job = Some((key, job));
        false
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
                self.apply_generated(Err(e.text), ms);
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
                self.apply_generated(Err(patiocnc_core::i18n::tr("The toolpath could not be generated (internal error). Please report it with the project file.").into()), 0.0);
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
                Some((Err(patiocnc_core::toolpath::GenError::Failed(e)), ms)) => self.apply_generated(Err(e.text), ms),
                Some((Err(patiocnc_core::toolpath::GenError::Cancelled), _)) => self.regenerate(),
                None => self.apply_generated(Err(patiocnc_core::i18n::tr("The toolpath could not be generated (internal error). Please report it with the project file.").into()), 0.0),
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
        let t = std::time::Instant::now();
        let r = patiocnc_core::sheets::generate_cached(
            &data,
            units,
            &self.tp.state.gen_cache,
            &patiocnc_core::toolpath::Cancel::never(),
        )
        .map_err(|e| match e {
            patiocnc_core::toolpath::GenError::Failed(s) => s.text,
            patiocnc_core::toolpath::GenError::Cancelled => String::new(),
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
        r: Result<Vec<patiocnc_core::sheets::SheetOutput>, String>,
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
        if old.0.is_some() {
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
                    data: p.data,
                    output: std::sync::Arc::new(p.out),
                });
                self.tp.state.first = parts.next();
                self.tp.state.others = parts.collect();
                let first = self.tp.state.first.as_ref();
                self.tp.state.output = first.map(|p| std::sync::Arc::clone(&p.output));
                self.tp.state.gen_error = None;
            }
            Err(e) => {
                self.tp.state.output = None;
                self.tp.state.out_from = None;
                self.tp.state.gen_error = Some(e);
            }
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
        if self.tp.state.output.is_some() {
            let ver = self.tp.state.out_ver;
            // each sheet is checked on its own, in its own coordinates
            let st = &self.tp.state;
            let parts: Vec<SheetPart> = st.first.iter().chain(&st.others).cloned().collect();
            let whole = st.out_from.clone();
            let debug_checks = self.scenes.debug_checks;
            self.tp.jobs.checks_job =
                Some(crate::jobs::Job::spawn(&self.ctx, "checks", move || {
                    let mut all: Vec<(usize, patiocnc_core::checks::Finding)> = vec![];
                    for (i, p) in parts.iter().enumerate() {
                        let found = match &whole {
                            Some(d) => {
                                patiocnc_core::checks::run_sheet(d, p.index, &p.data, &p.output)
                            }
                            None => patiocnc_core::checks::run(&p.data, &p.output),
                        };
                        if debug_checks {
                            eprintln!(
                                "checks: {} findings, tool0 flute {:?}",
                                found.len(),
                                p.data.tools.first().map(|t| (t.flute, t.shank))
                            );
                        }
                        all.extend(found.into_iter().map(|f| (i, f)));
                    }
                    (ver, all)
                }));
        }
    }

    /// Pick up finished warnings; true while they are still being worked out.
    pub fn poll_checks(&mut self) -> bool {
        let Some(job) = &self.tp.jobs.checks_job else {
            return false;
        };
        match job.poll() {
            crate::jobs::Poll::Ready((v, f)) => {
                if v == self.tp.state.out_ver {
                    self.tp.state.clamp_hits = patiocnc_core::checks::clamp_hits(&f);
                    let st = &self.tp.state;
                    let checked = st.out_from.as_ref();
                    // the drawing shows the clamps every sheet shares: a hit on a sheet with clamps of its own marks none of them
                    let elsewhere = f.iter().any(|(part, f)| {
                        let of = st.part(*part).and_then(|p| p.index.checked_sub(1));
                        let sheet = of.and_then(|k| checked?.sheets.get(k));
                        f.kind.about_clamps() && sheet.is_some_and(|s| s.clamps.is_some())
                    });
                    self.tp.state.clamps_checked = match checked {
                        Some(d) if !elsewhere => d.clamps.len(),
                        _ => 0,
                    };
                    self.tp.state.checks.set(f);
                    self.tp.state.checks_ver = v;
                    self.tp.add_setting_warnings();
                }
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
            // a check worker that dies loses only its warnings; the toolpath itself is still good, and a spurious
            // "could not be checked" banner would be worse than the silence. (Generation, above, does report.)
            crate::jobs::Poll::Lost => {
                self.tp.jobs.checks_job = None;
                false
            }
        }
    }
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
