//! The recorder's performance detail and its cost (`docs/plans/usage.md#um4--performance-detail`): slow frames with what
//! the window showed, the frame histogram, generation and file events, and the overhead budget. The budget is checked in
//! release builds only (`cargo test --release -p patiocnc-gui usage_perf:: -- --nocapture` prints the numbers), like
//! `perf.rs`: a debug build says nothing about the cost in the field.
use crate::app::App;
use crate::usage::{cache_hit, frame, record, sample, start_for_test, stop, take, SLOW_FRAME_US};
use eframe::egui;
use patiocnc_core::usage::{bucket, Event, FileKind, Histogram, Stamped};

fn events() -> Vec<Event> {
    take().into_iter().map(|s: Stamped| s.event).collect()
}

#[test]
fn a_slow_frame_records_one_event_with_the_step_and_view() {
    start_for_test();
    let mut a = App::new(None);
    sample(&a);
    let _ = events();
    frame(SLOW_FRAME_US); // exactly 50 ms is in the ≤ 50 ms bin, not slow
    frame(SLOW_FRAME_US + 12_000);
    a.ui.step = patiocnc_core::workflow::Step::Export;
    sample(&a);
    frame(250_000);
    let slow: Vec<Event> = events()
        .into_iter()
        .filter(|e| matches!(e, Event::SlowFrame { .. }))
        .collect();
    let shapes = bucket(a.doc.data().loops.len() as u64);
    assert_eq!(
        slow,
        vec![
            Event::SlowFrame {
                ms: 62,
                step: patiocnc_core::usage::Code::new("design"),
                view3d: false,
                shapes,
            },
            Event::SlowFrame {
                ms: 250,
                step: patiocnc_core::usage::Code::new("export"),
                view3d: a.ui.shows_3d(),
                shapes,
            }
        ]
    );
    stop();
}

#[test]
fn the_histogram_holds_the_frame_times_it_was_given() {
    start_for_test();
    // 90 frames of 10 ms, 9 of 40 ms and one of 300 ms
    let times = std::iter::repeat_n(10_000, 90)
        .chain(std::iter::repeat_n(40_000, 9))
        .chain([300_000]);
    let mut want = Histogram::default();
    for us in times {
        frame(us);
        want.add(us);
    }
    let hist = events()
        .into_iter()
        .find_map(|e| match e {
            Event::Frames { hist } => Some(hist),
            _ => None,
        })
        .expect("the histogram is written with the events");
    assert_eq!(hist, want);
    assert_eq!(hist.total(), 100);
    assert_eq!(hist.percentile_us(50), Some(16_700));
    assert_eq!(hist.percentile_us(95), Some(50_000));
    assert_eq!(hist.percentile_us(100), Some(1_000_000));
    stop();
}

#[test]
fn a_generation_says_whether_the_cache_was_used() {
    start_for_test();
    assert!(!cache_hit(0), "nothing reused yet");
    assert!(cache_hit(3), "three operations reused");
    assert!(!cache_hit(3), "none since");
    stop();
    assert!(!cache_hit(9), "off: nothing is kept");
}

#[test]
fn opening_and_saving_record_the_format_size_and_time_never_the_name() {
    let dir = crate::toolmgr::config_dir().unwrap().join("usage-files");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Secret client job.patio");
    let path = path.to_str().unwrap();
    start_for_test();
    let mut a = App::new(None);
    assert!(a.write_project(path));
    a.open(path);
    a.open(dir.join("missing.json").to_str().unwrap());
    let files: Vec<(FileKind, String, Option<String>)> = events()
        .into_iter()
        .filter_map(|e| match e {
            Event::File {
                kind,
                format,
                size,
                error,
                ..
            } => {
                assert!(size.0 > 0 || error.is_some(), "a written file has a size");
                Some((
                    kind,
                    format.as_str().to_string(),
                    error.map(|c| c.as_str().to_string()),
                ))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        files,
        vec![
            (FileKind::Save, "patio".into(), None),
            (FileKind::Open, "patio".into(), None),
            (FileKind::Open, "json".into(), Some("read".into())),
        ]
    );
    stop();
}

/// The recorder's own cost: a million records, the budget's first number.
#[test]
fn a_million_records_stay_within_the_budget() {
    start_for_test();
    let t = std::time::Instant::now();
    for _ in 0..1_000_000 {
        record(Event::Undo);
    }
    let took = t.elapsed();
    eprintln!("1,000,000 records: {:.1} ms", took.as_secs_f64() * 1000.0);
    let ev = take();
    assert!(
        matches!(ev[0].event, Event::Dropped { .. }),
        "a full ring drops the oldest and says so"
    );
    stop();
    if !cfg!(debug_assertions) {
        assert!(took.as_millis() < 50, "a million records took {took:?}");
    }
}

/// A frame of a busy project with the recorder on (hooks, sampler, input and histogram) against the same frame with it
/// off: the budget's second number. Recorded and unrecorded rounds alternate, so a machine that slows down or speeds up
/// during the test weighs on both.
#[test]
fn a_recorded_frame_of_a_busy_project_costs_about_the_same() {
    let release = !cfg!(debug_assertions);
    let mut a = crate::perf::busy_project(if release { 12 } else { 4 });
    crate::fuzz::settle(&mut a).expect("the toolpath settles");
    let ctx = egui::Context::default();
    let mut clock = 0.0;
    for _ in 0..20 {
        crate::perf::frame(&ctx, &mut a, &mut clock);
    }
    let (mut on, mut off) = (Vec::new(), Vec::new());
    let rounds = if release { 30 } else { 3 };
    for _ in 0..rounds {
        start_for_test();
        on.extend((0..20).map(|_| crate::perf::frame(&ctx, &mut a, &mut clock)));
        stop();
        off.extend((0..20).map(|_| crate::perf::frame(&ctx, &mut a, &mut clock)));
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let (on, off) = (median(on), median(off));
    eprintln!(
        "busy project, idle frame median: recorded {on:.3} ms, not recorded {off:.3} ms ({:+.2} %)",
        (on / off - 1.0) * 100.0
    );
    if release {
        // set from the first measurement (docs/reference/benchmarks): within 3 % and 0.05 ms, so the noise of a shared
        // machine passes (the worst run was +0.032 ms) and a recorder that adds 0.1 ms a frame does not
        assert!(
            on <= off * 1.03 + 0.05,
            "a recorded frame took {on:.3} ms against {off:.3} ms"
        );
    }
}

#[test]
fn the_first_export_of_a_session_is_marked_once() {
    use crate::usage::file;
    start_for_test();
    let took = std::time::Duration::from_millis(3);
    file(FileKind::Export, "gcode", 10, took, Some("write"));
    file(FileKind::Export, "gcode", 1_000, took, None);
    file(FileKind::Export, "gcode", 1_000, took, None);
    let ev = events();
    assert_eq!(
        ev.iter().filter(|e| **e == Event::FirstExport).count(),
        1,
        "{ev:?}"
    );
    let first = ev.iter().position(|e| *e == Event::FirstExport).unwrap();
    assert!(
        matches!(ev[first + 1], Event::File { error: None, .. }),
        "it comes with the export that succeeded first"
    );
    stop();
}

#[test]
fn an_export_s_post_is_the_built_in_key_or_custom_never_a_folder() {
    use crate::usage::post;
    start_for_test();
    post(Some("builtin:mach"));
    post(Some("local"));
    post(Some("/home/someone/posts/mine"));
    post(None);
    let posts: Vec<&str> = events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Post { post } => Some(post.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(posts, ["mach", "custom", "custom", "custom"]);
    stop();
}
