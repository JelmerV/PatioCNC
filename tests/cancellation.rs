//! Cancellation (R4.1b): a generation cancelled at any check it makes returns `Cancelled` and leaves nothing behind. Every
//! attempt below shares one cache; whatever a cancelled attempt computed, the next complete generation is the same as a cold one.
use patiocnc_core::sheets::{self, SheetOutput};
use patiocnc_core::toolpath::{Cache, Cancel, GenError};
use patiocnc_core::{load_project, ProjectData, Units};
use std::path::PathBuf;

fn project(name: &str) -> ProjectData {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{name}.project.json"));
    load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data
}

/// What a generation publishes: each part's text, notes and times.
fn published(parts: &[SheetOutput]) -> Vec<String> {
    parts
        .iter()
        .map(|p| {
            format!(
                "{}\n{:?}\n{:.9} {:.9} {:.9}",
                p.out.lines.join("\n"),
                p.out.notes,
                p.out.time_min,
                p.out.cut_time_min,
                p.out.cut_len_mm
            )
        })
        .collect()
}

fn cold(d: &ProjectData) -> Vec<String> {
    published(&sheets::generate_cached(d, Units::Metric, &Cache::new(), &Cancel::never()).unwrap())
}

/// Cancels generations of `d` on `cache` at ever later checks (`step`) until one runs through, which must publish `cold`; `each`
/// sees the cache after every cancelled attempt. Returns the number of cancelled attempts and the check the complete one reached.
fn sweep(
    name: &str,
    d: &ProjectData,
    cache: &Cache,
    cold: &[String],
    step: impl Fn(u64) -> u64,
    each: impl Fn(&Cache),
) -> (usize, u64) {
    let mut n = 1;
    let mut cancelled = 0;
    loop {
        match sheets::generate_cached(d, Units::Metric, cache, &Cancel::after_checks(n)) {
            Err(GenError::Cancelled) => {
                cancelled += 1;
                each(cache);
            }
            Err(GenError::Failed(e)) => panic!("{name}: cancelled at check {n}, it failed: {e}"),
            // the first attempt with more checks than the generation makes: it must publish what a cold run does
            Ok(parts) => {
                same(
                    &published(&parts),
                    cold,
                    &format!("{name}: after {cancelled} cancelled attempts"),
                );
                return (cancelled, n);
            }
        }
        assert!(n < 1_000_000, "{name}: never finished");
        n = step(n);
    }
}

/// The checks a generation of `d` makes with a warm `cache` (the cold run makes more): counted by cancelling at ever later checks.
fn cancel_everywhere(name: &str, step: impl Fn(u64) -> u64) {
    cancel_everywhere_in(name, &project(name), step);
}

fn cancel_everywhere_in(name: &str, d: &ProjectData, step: impl Fn(u64) -> u64) {
    let cold = cold(d);
    let cache = Cache::new();
    let (cancelled, _) = sweep(name, d, &cache, &cold, step, |_| {});
    assert!(cancelled > 0, "{name}");
    // and once more from the same cache, without cancellation: nothing left to prepare
    let before = cache.stats().prepare_runs;
    let warm = sheets::generate_cached(d, Units::Metric, &cache, &Cancel::never()).unwrap();
    same(&published(&warm), &cold, name);
    assert_eq!(
        cache.stats().prepare_runs,
        before,
        "{name}: the warm run prepared again"
    );
}

/// Two publications are the same; on a difference, names the part and the first line that differs instead of printing both.
fn same(got: &[String], want: &[String], what: &str) {
    assert_eq!(
        got.len(),
        want.len(),
        "{what}: {} parts, not {}",
        got.len(),
        want.len()
    );
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        if g != w {
            let (k, gl, wl) = first_difference(g, w);
            panic!(
                "{what}: part {i} differs at line {}: got `{gl}`, want `{wl}`",
                k + 1
            );
        }
    }
}

/// The first line (counted from 0) where `g` and `w` differ, and each side's own line there: `<end>` for the side that ended
/// first, and the whole texts' last line when only their line endings differ.
fn first_difference<'a>(g: &'a str, w: &'a str) -> (usize, &'a str, &'a str) {
    let (gs, ws): (Vec<&str>, Vec<&str>) = (g.lines().collect(), w.lines().collect());
    let line = |v: &[&'a str], k: usize| v.get(k).copied().unwrap_or("<end>");
    let k = (0..gs.len().max(ws.len()))
        .find(|&k| gs.get(k) != ws.get(k))
        .unwrap_or(gs.len().saturating_sub(1));
    (k, line(&gs, k), line(&ws, k))
}

/// A difference names each side's own line: the one that ended says so, and the other shows the line it has there.
#[test]
fn a_difference_names_the_side_that_ended() {
    assert_eq!(first_difference("a\nb\nc", "a\nx\nc"), (1, "b", "x"));
    assert_eq!(first_difference("a\nb", "a\nb\nc"), (2, "<end>", "c"));
    assert_eq!(first_difference("a\nb\nc", "a\nb"), (2, "c", "<end>"));
}

/// Every check, one after the other.
fn each(n: u64) -> u64 {
    n + 1
}
/// The first checks one by one, then about 4 % further each time (the V-carve and relief graphs check thousands of times).
fn spread(n: u64) -> u64 {
    if n < 64 {
        n + 1
    } else if n < 4096 {
        n + n / 25
    } else {
        // past a few thousand checks the graph loops repeat the same kind of point: coarser
        n + n / 8
    }
}

#[test]
fn a_cancelled_profile_and_pocket_job_leaves_nothing_behind() {
    for name in [
        "two_ops_toolchange",
        "pocket_island",
        "tabs",
        "outside_holes",
    ] {
        cancel_everywhere(name, each);
    }
}

/// A pocket and its plug on a sheet of its own: a program for each sheet.
fn plug_on_a_sheet() -> ProjectData {
    use patiocnc_core::shapes;
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    let board = patiocnc_core::sheets::plug_stock(&d.stock);
    shapes::put_plug_on_sheet(
        d,
        pocket,
        plug,
        &patiocnc_core::sheets::PlugPlace::New(board),
    )
    .unwrap();
    f.data
}

#[test]
fn a_cancelled_job_with_parts_leaves_nothing_behind() {
    cancel_everywhere("parts", spread);
}

#[test]
fn a_cancelled_job_with_two_sheets_leaves_nothing_behind() {
    let d = plug_on_a_sheet();
    let parts =
        sheets::generate_cached(&d, Units::Metric, &Cache::new(), &Cancel::never()).unwrap();
    assert_eq!(parts.len(), 2, "one per sheet");
    cancel_everywhere_in("plug on a sheet", &d, each);
}

/// A split export cancelled at any check returns `Cancelled` and writes no file; the next complete one is the cold one.
#[test]
fn a_cancelled_split_export_leaves_nothing_behind() {
    use patiocnc_core::split::{generate_files_with, Split};
    let d = project("two_ops_toolchange");
    let files = |cache: &Cache, cancel: &Cancel| {
        generate_files_with(
            &d,
            Units::Metric,
            Split::PerOperation,
            None,
            cache,
            cancel,
            &mut |_, _| {},
        )
        .map(|fs| {
            fs.iter()
                .map(|f| f.out.lines.join("\n"))
                .collect::<Vec<_>>()
        })
    };
    let cold = files(&Cache::new(), &Cancel::never()).unwrap();
    assert!(cold.len() > 1);
    let cache = Cache::new();
    let mut n = 1;
    loop {
        match files(&cache, &Cancel::after_checks(n)) {
            Err(GenError::Cancelled) => {}
            Err(GenError::Failed(e)) => panic!("cancelled at check {n}, it failed: {e}"),
            Ok(fs) => {
                assert_eq!(fs, cold, "after {n} checks");
                break;
            }
        }
        assert!(n < 100_000, "never finished");
        n += 1;
    }
    assert!(n > 1);
}

/// A post that sets the flag while the final text is read back (its second `read_back`: the emitter asks for one first): the check
/// after the read-back stops the generation, which otherwise had nothing left to look at and would publish.
struct CancelsOnReadBack {
    inner: patiocnc_core::post::MachinePost,
    cancel: Cancel,
    calls: std::sync::atomic::AtomicUsize,
}

impl patiocnc_core::post::Post for CancelsOnReadBack {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn caps(&self) -> &patiocnc_core::post::Caps {
        self.inner.caps()
    }
    fn properties(&self) -> &[patiocnc_core::post::PropDef] {
        self.inner.properties()
    }
    fn render(
        &self,
        prog: &patiocnc_core::program::Program,
        ctx: &patiocnc_core::post::PostCtx,
    ) -> Result<patiocnc_core::post::Rendered, patiocnc_core::post::PostError> {
        self.inner.render(prog, ctx)
    }
    fn read_back(&self, units: Units) -> patiocnc_core::verify::ReadBack {
        if self
            .calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            >= 1
        {
            self.cancel.cancel();
        }
        self.inner.read_back(units)
    }
    fn writes_inches(&self) -> bool {
        self.inner.writes_inches()
    }
}

#[test]
fn a_cancel_during_the_read_back_publishes_nothing() {
    let d = project("two_ops_toolchange");
    let m = d.machine.clone().unwrap_or_default();
    let cancel = Cancel::new();
    let post = CancelsOnReadBack {
        inner: patiocnc_core::post::for_machine(&m).unwrap(),
        cancel: cancel.clone(),
        calls: Default::default(),
    };
    let r = patiocnc_core::toolpath::generate_cached_with(
        &d,
        Units::Metric,
        &post,
        &std::collections::BTreeMap::new(),
        &Cache::new(),
        &cancel,
    );
    assert!(matches!(r, Err(GenError::Cancelled)));
    assert_eq!(
        post.calls.load(std::sync::atomic::Ordering::Relaxed),
        2,
        "the emitter's and the final read-back"
    );
}

#[test]
fn a_cancelled_vcarve_leaves_nothing_behind() {
    for name in ["vcarve_circle", "oval_sign_phase5"] {
        cancel_everywhere(name, spread);
    }
}

#[test]
fn a_cancelled_relief_and_flute_leave_nothing_behind() {
    for name in ["relief-ledges", "flute_column"] {
        cancel_everywhere(name, spread);
    }
}

#[test]
fn a_flag_set_before_the_start_does_nothing_at_all() {
    let cache = Cache::new();
    let r = sheets::generate_cached(
        &project("two_ops_toolchange"),
        Units::Metric,
        &cache,
        &Cancel::after_checks(0),
    );
    assert!(matches!(r, Err(GenError::Cancelled)));
    let s = cache.stats();
    assert_eq!((s.prepare_runs, s.plan_runs), (0, 0), "{s:?}");
}

/// With every operation prepared already and no plan kept (a cache without room for plans), what is left to cancel is planning,
/// emission, rendering, the read-back and retiming. Cancelled at each of their checks a generation publishes nothing and prepares
/// nothing again; and planning has checks of its own: such a generation makes more of them than one whose plans come from the cache.
/// (That no partial plan is kept is checked with room for plans: `a_cancelled_generation_keeps_no_partial_plan`.)
#[test]
fn a_cancelled_plan_of_prepared_operations_leaves_nothing_behind() {
    // profile and pocket (two_ops_toolchange, pocket_island, tabs), profile, pocket and drill (parts), draw (hardware_pen_test)
    for name in [
        "two_ops_toolchange",
        "pocket_island",
        "tabs",
        "parts",
        "hardware_pen_test",
    ] {
        let d = project(name);
        let cold = cold(&d);
        let prepared = Cache::with_budget(256 << 20, 0);
        sheets::generate_cached(&d, Units::Metric, &prepared, &Cancel::never()).unwrap();
        prepared.reset_counts();
        let (cancelled, planning) = sweep(name, &d, &prepared, &cold, each, |c| {
            let s = c.stats();
            assert_eq!(s.prepare_runs, 0, "{name}: {s:?}");
        });
        assert!(cancelled > 0, "{name}");
        let s = prepared.stats();
        assert_eq!(s.prepare_runs, 0, "{name}: {s:?}");
        assert!(s.plan_runs > 0, "{name}: {s:?}");
        // the same with the plans memoised: none of the planning's checks
        let warm = Cache::new();
        sheets::generate_cached(&d, Units::Metric, &warm, &Cancel::never()).unwrap();
        let (_, memoised) = sweep(name, &d, &warm, &cold, each, |_| {});
        assert!(
            planning > memoised,
            "{name}: planning makes no checks of its own ({planning} with planning, {memoised} without)"
        );
    }
}

/// A generation cancelled at any check keeps no partial plan: from a cache with room for plans, the generation after the
/// cancelled one (which takes every plan the cancelled one kept) publishes what a cold run does.
#[test]
fn a_cancelled_generation_keeps_no_partial_plan() {
    for name in [
        "two_ops_toolchange",
        "pocket_island",
        "tabs",
        "parts",
        "hardware_pen_test",
    ] {
        let d = project(name);
        let cold = cold(&d);
        let mut n = 1;
        let mut kept = 0;
        loop {
            let cache = Cache::new();
            match sheets::generate_cached(&d, Units::Metric, &cache, &Cancel::after_checks(n)) {
                Err(GenError::Cancelled) => {
                    kept += cache.stats().plan_entries;
                    let next = sheets::generate_cached(&d, Units::Metric, &cache, &Cancel::never());
                    same(
                        &published(&next.unwrap()),
                        &cold,
                        &format!("{name}: after a cancel at check {n}"),
                    );
                }
                Err(GenError::Failed(e)) => {
                    panic!("{name}: cancelled at check {n}, it failed: {e}")
                }
                Ok(_) => break,
            }
            n = spread(n);
            assert!(n < 1_000_000, "{name}: never finished");
        }
        assert!(
            kept > 0,
            "{name}: some cancelled generation kept the plans it finished"
        );
    }
}
