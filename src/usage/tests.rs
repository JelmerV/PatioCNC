use super::wire::{self, Line};
use super::*;

fn st(t: u64, event: Event) -> Stamped {
    Stamped { t, event }
}

fn session() -> Session {
    Session::this_build(
        0x1234_5678_9abc_def0,
        Day::from_ymd(2026, 12, 18).unwrap(),
        Renderer::Gpu,
        Code::new("en"),
        Code::new("mm"),
        125,
    )
}

/// One of every variant, with every inner enum used at least once.
pub(crate) fn every_event() -> Vec<Event> {
    let a = Code::new("Save");
    vec![
        Event::Action {
            action: a,
            surface: Surface::Menu,
            refused: false,
        },
        Event::Action {
            action: Code::new("ExportDrawingSvg"),
            surface: Surface::RightClick,
            refused: true,
        },
        Event::PaletteMiss { escaped: true },
        Event::Input {
            gesture: Gesture::DoubleClick,
            area: Code::new("canvas"),
        },
        Event::Input {
            gesture: Gesture::Zoom,
            area: Code::new("view3d"),
        },
        Event::Step {
            step: Code::new("operations"),
        },
        Event::FirstExport,
        Event::CanvasTool {
            tool: Code::new("rect"),
            phase: Phase::Cancelled,
        },
        Event::ToolWindow {
            window: Code::new("array"),
            phase: Phase::Applied,
        },
        Event::View3d { on: true },
        Event::Tour { step: 3 },
        Event::Edit {
            outcome: EditOutcome::Refused(Code::new("MissingId")),
        },
        Event::Edit {
            outcome: EditOutcome::NoOp,
        },
        Event::Undo,
        Event::Redo,
        Event::Generation {
            ms: 1234,
            cancelled: false,
            kinds: [crate::opkind::OpKind::Pocket, crate::opkind::OpKind::VCarve]
                .into_iter()
                .collect(),
            shapes: bucket(42),
            moves: bucket(12_345),
            cache_hit: true,
        },
        Event::Job {
            name: Code::new("toolpath"),
            ms: 88,
            lost: true,
        },
        Event::SlowFrame {
            ms: 77,
            step: Code::new("export"),
            view3d: true,
            shapes: bucket(500),
        },
        Event::Frames {
            hist: {
                let mut h = Histogram::default();
                h.add(1_000);
                h.add(70_000);
                h
            },
        },
        Event::Message {
            level: Level::Warning,
            action: Some(a),
        },
        Event::Message {
            level: Level::Info,
            action: None,
        },
        Event::Refusal {
            code: Code::new("tool-too-big"),
        },
        Event::File {
            kind: FileKind::Import,
            format: Code::new("svg"),
            size: bucket(40_000),
            ms: 15,
            error: Some(Code::new("parse")),
        },
        Event::Post {
            post: Code::new("custom"),
        },
        Event::Onboarding {
            what: Onboarding::TipDismissed,
        },
        Event::Preference {
            key: Code::new("dark_mode"),
        },
        Event::Crash {
            thread: Code::new("main"),
            file: Code::new("gui/src/main.rs"),
            line: 42,
        },
        Event::Dropped { count: 9 },
        Event::End { active_ms: 5 },
    ]
}

#[test]
fn every_variant_round_trips_through_lines() {
    let events: Vec<Stamped> = every_event()
        .into_iter()
        .enumerate()
        .map(|(i, e)| st(i as u64 * 10, e))
        .collect();
    let mut out = Vec::new();
    wire::write_session(&mut out, &session());
    wire::write_events(&mut out, &events);
    let text = std::str::from_utf8(&out).unwrap();
    assert_eq!(text.lines().count(), events.len() + 1);
    let (read, skipped) = wire::read(text);
    assert_eq!(skipped, wire::Skipped::default(), "{text}");
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].session, session());
    assert_eq!(read[0].events, events);
}

#[test]
fn a_newer_schema_is_named_and_skipped_and_bad_lines_are_counted() {
    let mut out = Vec::new();
    wire::write_session(&mut out, &session());
    wire::write_events(&mut out, &[st(1, Event::Undo)]);
    out.extend_from_slice(
        b"{\"session\":{\"schema\":99,\"version\":\"9.9.9\",\"new_field\":[1,2]}}\n{\"t\":5,\"e\":\"undo\"}\n{\"t\":6,\"e\":\"teleport\"}\n",
    );
    wire::write_session(&mut out, &session());
    out.extend_from_slice(b"not json\n{\"t\":7,\"e\":\"refusal\",\"code\":\"has space\"}\n");
    wire::write_events(&mut out, &[st(8, Event::Redo)]);
    let (read, skipped) = wire::read(std::str::from_utf8(&out).unwrap());
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].events, vec![st(1, Event::Undo)]);
    assert_eq!(read[1].events, vec![st(8, Event::Redo)]);
    assert_eq!(skipped.newer, vec![(99, Code::new("9.9.9"))]);
    // "not json" and the refusal whose code has a space; the newer session's lines are not counted as bad
    assert_eq!(skipped.bad_lines, 2);
}

#[test]
fn wire_read_separates_interleaved_supported_and_unsupported_schemas() {
    let mut s1 = session();
    s1.schema = 1;
    s1.run = 101;
    let mut s2 = session();
    s2.schema = SCHEMA;
    s2.run = 102;
    let mut s1_again = session();
    s1_again.schema = 1;
    s1_again.run = 103;

    let mut out = Vec::new();
    wire::write_session(&mut out, &s1);
    wire::write_events(
        &mut out,
        &[
            st(
                10,
                Event::Job {
                    name: Code::new("3d-preview"),
                    ms: 500,
                    lost: false,
                },
            ),
            st(
                20,
                Event::Edit {
                    outcome: EditOutcome::Changed,
                },
            ),
        ],
    );
    // Schema 3 (unsupported) with known and unknown event shapes: skipped without bad_lines.
    out.extend_from_slice(
        b"{\"session\":{\"schema\":3,\"version\":\"2.0.0\",\"extra\":true}}\n{\"t\":30,\"e\":\"undo\"}\n{\"t\":40,\"e\":\"warp\",\"speed\":9}\n",
    );
    wire::write_session(&mut out, &s2);
    wire::write_events(
        &mut out,
        &[
            st(
                50,
                Event::Job {
                    name: Code::new("3d-preview"),
                    ms: 35,
                    lost: false,
                },
            ),
            st(
                60,
                Event::Edit {
                    outcome: EditOutcome::Changed,
                },
            ),
        ],
    );
    // Schema 4 (unsupported) with a non-code version string -> Code::OVERFLOW.
    out.extend_from_slice(
        b"{\"session\":{\"schema\":4,\"version\":\"3.0 beta\"}}\n{\"t\":70,\"e\":\"redo\"}\n",
    );
    wire::write_session(&mut out, &s1_again);
    wire::write_events(&mut out, &[st(80, Event::Undo)]);
    // Trailing schema 5 (unsupported) with no version field -> Code::OVERFLOW.
    out.extend_from_slice(b"{\"session\":{\"schema\":5}}\n{\"t\":90,\"e\":\"undo\"}\n");

    let (read, skipped) = wire::read(std::str::from_utf8(&out).unwrap());
    let ids: Vec<(u32, u64)> = read
        .iter()
        .map(|r| (r.session.schema, r.session.run))
        .collect();
    assert_eq!(ids, vec![(1, 101), (SCHEMA, 102), (1, 103)]);
    assert_eq!(read[0].events.len(), 2);
    assert_eq!(read[1].events.len(), 2);
    assert_eq!(read[2].events, vec![st(80, Event::Undo)]);
    assert_eq!(skipped.bad_lines, 0);
    assert_eq!(
        skipped.newer,
        vec![
            (3, Code::new("2.0.0")),
            (4, Code::OVERFLOW),
            (5, Code::OVERFLOW),
        ]
    );

    let summary = Summary::of(read.iter());
    assert_eq!(summary.sessions, 3);
    assert_eq!(
        summary.undos, 1,
        "undos from unsupported schemas are excluded"
    );
    assert_eq!(summary.edits.changed, 1);
    assert_eq!(summary.edit_frames.changed, 1);
    let preview = Code::new("3d-preview");
    assert_eq!(summary.jobs[&(preview, false)].ms, vec![500]);
    assert_eq!(summary.jobs[&(preview, true)].ms, vec![35]);
}

#[test]
fn event_lines_before_any_header_are_bad() {
    let (read, skipped) = wire::read("{\"t\":1,\"e\":\"undo\"}\n");
    assert!(read.is_empty());
    assert_eq!(skipped.bad_lines, 1);
}

#[test]
fn the_ring_drops_the_oldest_and_counts() {
    let mut r = Ring::new(3);
    for t in 0..5 {
        r.push(st(t, Event::Undo));
    }
    assert_eq!(r.len(), 3);
    assert_eq!(r.dropped(), 2);
    let mut out = Vec::new();
    r.drain_into(99, &mut out);
    let times: Vec<u64> = out.iter().map(|e| e.t).collect();
    assert_eq!(times, vec![2, 2, 3, 4]);
    assert_eq!(out[0].event, Event::Dropped { count: 2 });
    assert!(r.is_empty());
    assert_eq!(r.dropped(), 0);
    // empty again: the next drain has no gap
    r.push(st(100, Event::Redo));
    let mut out = Vec::new();
    r.drain_into(101, &mut out);
    assert_eq!(out, vec![st(100, Event::Redo)]);
}

#[test]
fn the_ring_never_grows() {
    let mut r = Ring::new(16);
    let cap = r.capacity();
    for t in 0..10_000 {
        r.push(st(t, Event::Undo));
    }
    assert_eq!(r.capacity(), cap);
    assert_eq!(r.len(), 16);
}

#[test]
fn buckets_at_their_edges() {
    let cases = [
        (0, 0),
        (1, 1),
        (9, 1),
        (10, 2),
        (99, 2),
        (100, 3),
        (999_999, 6),
        (1_000_000, 7),
        (u64::MAX, 20),
    ];
    for (n, b) in cases {
        assert_eq!(bucket(n), Bucket(b), "{n}");
        let (lo, hi) = bucket(n).range();
        assert!(lo <= n && n <= hi, "{n} in {lo}..={hi}");
    }
    assert_eq!(bucket(42).to_string(), "10-99");
    assert_eq!(bucket(0).to_string(), "0");
}

#[test]
fn histogram_bins_and_percentiles() {
    let mut h = Histogram::default();
    assert_eq!(h.percentile_us(50), None);
    for _ in 0..90 {
        h.add(10_000); // the 16.7 ms bin
    }
    for _ in 0..9 {
        h.add(60_000); // the 100 ms bin
    }
    h.add(5_000_000); // past the last edge
    assert_eq!(h.total(), 100);
    assert_eq!(h.percentile_us(50), Some(16_700));
    assert_eq!(h.percentile_us(90), Some(16_700));
    assert_eq!(h.percentile_us(95), Some(100_000));
    assert_eq!(h.percentile_us(100), Some(u32::MAX));
    // an edge belongs to its own bin
    let mut e = Histogram::default();
    e.add(FRAME_EDGES_US[0]);
    assert_eq!(e.0[0], 1);
}

#[test]
fn percentiles_by_nearest_rank() {
    let v: Vec<u32> = (1..=100).rev().collect();
    assert_eq!(percentile(&v, 50), Some(50));
    assert_eq!(percentile(&v, 95), Some(95));
    assert_eq!(percentile(&v, 0), Some(1));
    assert_eq!(percentile(&v, 100), Some(100));
    assert_eq!(percentile(&[7], 95), Some(7));
    assert_eq!(percentile(&[], 50), None);
}

#[test]
fn summary_counts_steps_undos_and_work() {
    let save = Code::new("Save");
    let mirror = Code::new("MirrorX");
    let act = |action, refused| Event::Action {
        action,
        surface: Surface::Shortcut,
        refused,
    };
    let r = wire::Recording {
        session: session(),
        events: vec![
            st(
                0,
                Event::Step {
                    step: Code::new("design"),
                },
            ),
            st(1_000, act(mirror, false)),
            st(3_000, Event::Undo), // 2 s after MirrorX: counts
            st(3_500, Event::Undo), // a second undo counts for nothing
            st(4_000, act(save, true)),
            st(
                10_000,
                Event::Step {
                    step: Code::new("export"),
                },
            ),
            st(11_000, act(save, false)),
            st(20_000, Event::Undo), // 9 s after Save: does not count
            st(21_000, Event::FirstExport),
            st(
                22_000,
                Event::Generation {
                    ms: 300,
                    cancelled: false,
                    kinds: Kinds::default(),
                    shapes: bucket(1),
                    moves: bucket(1),
                    cache_hit: true,
                },
            ),
            st(
                23_000,
                Event::Generation {
                    ms: 0,
                    cancelled: true,
                    kinds: Kinds::default(),
                    shapes: bucket(1),
                    moves: bucket(1),
                    cache_hit: false,
                },
            ),
            st(
                24_000,
                Event::Job {
                    name: Code::new("toolpath"),
                    ms: 40,
                    lost: false,
                },
            ),
            st(
                25_000,
                Event::Job {
                    name: Code::new("toolpath"),
                    ms: 0,
                    lost: true,
                },
            ),
            st(30_000, Event::End { active_ms: 12_000 }),
        ],
    };
    let s = Summary::of([&r, &r]);
    assert_eq!(s.sessions, 2);
    assert_eq!(s.duration_ms, 60_000);
    assert_eq!(s.active_ms, 24_000);
    assert_eq!(s.clean_ends, 2);
    assert_eq!(s.actions[&save], summary_count(2, 2));
    assert_eq!(s.actions[&mirror], summary_count(2, 0));
    assert_eq!(s.step_ms[&Code::new("design")], 20_000);
    assert_eq!(s.step_ms[&Code::new("export")], 40_000);
    assert_eq!(s.undo_after.get(&mirror), Some(&2));
    assert_eq!(s.undo_after.get(&save), None);
    assert_eq!(s.undos, 6);
    assert_eq!(s.first_export_ms, vec![21_000, 21_000]);
    assert_eq!(s.generation.ms, vec![300, 300]);
    assert_eq!(s.generation.failed, 2);
    assert_eq!(s.generation_cache_hits, 2);
    let toolpath = Code::new("toolpath");
    let tp = &s.jobs[&(toolpath, true)];
    assert_eq!((tp.count(), tp.failed, tp.p(50)), (4, 2, Some(40)));
    // the same session from before schema 2: its times ran until collected, so they stay apart
    let mut old = r.clone();
    old.session.schema = 1;
    let s = Summary::of([&r, &old]);
    assert_eq!(s.jobs[&(toolpath, true)].count(), 2);
    assert_eq!(s.jobs[&(toolpath, false)].count(), 2);
}

fn summary_count(run: u32, refused: u32) -> super::summary::ActionCount {
    super::summary::ActionCount { run, refused }
}

#[test]
fn days_round_trip_through_dates_and_file_names() {
    let d = Day::from_ymd(2026, 12, 18).unwrap();
    assert_eq!(d.ymd(), (2026, 12, 18));
    assert_eq!(Day::from_ymd(1970, 1, 1), Some(Day(0)));
    assert_eq!(Day::from_unix_secs(86_400 * 2 + 5), Day(2));
    assert_eq!(d.compact(), 20261218);
    assert_eq!(Day::from_compact(20261218), Some(d));
    assert_eq!(Day::from_compact(20260230), None);
    assert_eq!(
        Day::from_ymd(2024, 2, 29).map(|d| d.ymd()),
        Some((2024, 2, 29))
    );
    assert_eq!(Day::from_ymd(2100, 2, 29), None);
    assert_eq!(d.file_name().to_string(), "2026-12-18.jsonl");
    assert_eq!(Day::parse_file_name("2026-12-18.jsonl"), Some(d));
    for bad in [
        "install-id",
        "2026-12-18.json",
        "2026-1-18.jsonl",
        "2026-13-01.jsonl",
        "+026-12-18.jsonl",
    ] {
        assert_eq!(Day::parse_file_name(bad), None, "{bad}");
    }
    // every day of four years, both ways
    for n in Day::from_ymd(2023, 1, 1).unwrap().0..Day::from_ymd(2027, 1, 1).unwrap().0 {
        let (y, m, dd) = Day(n).ymd();
        assert_eq!(Day::from_ymd(y, m, dd), Some(Day(n)));
    }
}

#[test]
fn rotation_drops_old_days_then_the_oldest_until_it_fits() {
    let today = Day::from_ymd(2026, 12, 18).unwrap();
    let ago = |n: i32| Day(today.0 - n);
    // by age: 90 days or older goes, 89 stays
    let files = [(ago(90), 1), (ago(89), 1), (ago(200), 1), (today, 1)];
    assert_eq!(journal::to_delete(&files, today), vec![ago(200), ago(90)]);
    // by size: oldest first until the rest fits in 100 bytes
    let files = [(ago(1), 40), (ago(3), 40), (ago(2), 40), (today, 30)];
    assert_eq!(
        journal::to_delete_with(&files, today, 90, 100),
        vec![ago(3), ago(2)]
    );
    // today is never deleted, even alone over the limit
    assert!(journal::to_delete_with(&[(today, 500)], today, 90, 100).is_empty());
    assert!(!journal::room_today(journal::MAX_BYTES));
    assert!(journal::room_today(journal::MAX_BYTES - 1));
    // a day in the future (a wrong clock) is not too old, and goes by size like any other
    assert!(journal::to_delete(&[(Day(today.0 + 3), 1)], today).is_empty());
}

#[test]
fn codes_refuse_text_and_reading_interns() {
    for ok in [
        "Save",
        "tool-too-big",
        "gui/src/main.rs",
        "a:b_c.d",
        "0.8.0",
    ] {
        assert!(Code::is_valid(ok), "{ok}");
    }
    let long = "x".repeat(super::code::MAX_LEN + 1);
    for bad in [
        "",
        "two words",
        "C:\\Users\\me",
        "ünïcode",
        "a\nb",
        "\"q\"",
        long.as_str(),
    ] {
        assert!(!Code::is_valid(bad), "{bad}");
        assert_eq!(Code::intern(bad), None);
    }
    let a = Code::intern("SomeActionRead").unwrap();
    let b = Code::intern("SomeActionRead").unwrap();
    assert!(std::ptr::eq(a.as_str(), b.as_str()), "a name is kept once");
}

#[test]
fn kinds_write_their_names() {
    use crate::opkind::OpKind;
    let k: Kinds = [OpKind::Drill, OpKind::Outside].into_iter().collect();
    assert_eq!(serde_json::to_string(&k).unwrap(), r#"["outside","drill"]"#);
    let back: Kinds = serde_json::from_str(r#"["drill","outside"]"#).unwrap();
    assert_eq!(back, k);
    // a kind from a newer build is left out, the line still reads
    let newer: Kinds = serde_json::from_str(r#"["laser","drill"]"#).unwrap();
    assert_eq!(newer.iter().collect::<Vec<_>>(), vec![OpKind::Drill]);
    // every kind has its own bit
    let all: Kinds = OpKind::ALL.into_iter().collect();
    assert_eq!(all.iter().count(), OpKind::ALL.len());
}

#[test]
fn renderer_classes() {
    assert_eq!(
        Renderer::classify("llvmpipe (LLVM 15.0.7, 256 bits)"),
        Renderer::Software
    );
    assert_eq!(
        Renderer::classify("Microsoft Basic Render Driver"),
        Renderer::Software
    );
    assert_eq!(
        Renderer::classify("NVIDIA GeForce RTX 3060/PCIe/SSE2"),
        Renderer::Gpu
    );
    assert_eq!(Renderer::classify(""), Renderer::Unknown);
}

#[test]
fn edit_errors_are_named_by_variant_only() {
    use crate::document::edit::EditError;
    let e = EditError::FollowUp(Box::new(EditError::InvalidPosition {
        collection: "shapes",
        at: 7,
    }));
    assert_eq!(edit_error_code(&e).as_str(), "FollowUp");
    assert_eq!(
        edit_error_code(&EditError::MissingId("layers")).as_str(),
        "MissingId"
    );
}

#[test]
fn a_line_is_one_of_two_shapes() {
    let l: Line = serde_json::from_str(r#"{"t":3,"e":"view3d","on":false}"#).unwrap();
    assert_eq!(l, Line::Event(st(3, Event::View3d { on: false })));
}

/// The contract of the plan: what an event writes holds no text but codes and no number but integers. Walks the serialized
/// form of every variant.
#[test]
fn serialized_events_hold_only_codes_and_integers() {
    fn walk(v: &serde_json::Value, path: &str) {
        match v {
            serde_json::Value::String(s) => {
                assert!(Code::is_valid(s), "{path}: {s:?} is not a code")
            }
            serde_json::Value::Number(n) => {
                assert!(n.is_u64() || n.is_i64(), "{path}: {n} is not an integer")
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, path)),
            serde_json::Value::Object(o) => {
                o.iter().for_each(|(k, x)| walk(x, &format!("{path}.{k}")))
            }
            serde_json::Value::Bool(_) | serde_json::Value::Null => {}
        }
    }
    for e in every_event() {
        let v = serde_json::to_value(st(1, e)).unwrap();
        walk(&v, "event");
    }
    walk(&serde_json::to_value(session()).unwrap(), "session");
}

#[test]
fn time_to_first_export_counts_from_the_start_of_the_session() {
    let r = wire::Recording {
        session: session(),
        events: vec![
            st(
                5_000,
                Event::Step {
                    step: Code::new("design"),
                },
            ),
            st(21_000, Event::FirstExport),
        ],
    };
    let s = Summary::of([&r]);
    assert_eq!(s.first_export_ms, vec![21_000]);
    assert_eq!(s.duration_ms, 21_000);
    assert_eq!(s.step_ms[&Code::new("design")], 16_000);
}

#[test]
fn an_edit_of_its_own_ends_the_undo_attribution() {
    let mirror = Code::new("MirrorX");
    let r = wire::Recording {
        session: session(),
        events: vec![
            st(
                1_000,
                Event::Action {
                    action: mirror,
                    surface: Surface::Menu,
                    refused: false,
                },
            ),
            // the action's own edit, in its frame
            st(
                1_010,
                Event::Edit {
                    outcome: EditOutcome::Changed,
                },
            ),
            // a drag a second later
            st(
                2_000,
                Event::Edit {
                    outcome: EditOutcome::Changed,
                },
            ),
            st(2_500, Event::Undo),
        ],
    };
    assert!(Summary::of([&r]).undo_after.is_empty());
    let mut kept = r.clone();
    kept.events.remove(2);
    assert_eq!(Summary::of([&kept]).undo_after.get(&mirror), Some(&1));
}

#[test]
fn canvas_tools_and_windows_are_counted_apart() {
    let r = wire::Recording {
        session: session(),
        events: vec![
            st(
                1,
                Event::CanvasTool {
                    tool: Code::new("array"),
                    phase: Phase::Opened,
                },
            ),
            st(
                2,
                Event::ToolWindow {
                    window: Code::new("array"),
                    phase: Phase::Cancelled,
                },
            ),
        ],
    };
    let s = Summary::of([&r]);
    assert_eq!(s.tools[&(false, Code::new("array"))], [1, 0, 0]);
    assert_eq!(s.tools[&(true, Code::new("array"))], [0, 0, 1]);
}

#[test]
fn a_damaged_header_takes_its_lines_with_it() {
    let mut out = Vec::new();
    wire::write_session(&mut out, &session());
    wire::write_events(&mut out, &[st(1, Event::Undo)]);
    // a header cut short, and a newer one whose version is no code: neither session's lines join the first
    out.extend_from_slice(b"{\"session\":{\"schema\":1,\"run\":3\n{\"t\":2,\"e\":\"redo\"}\n");
    out.extend_from_slice(
        b"{\"session\":{\"schema\":7,\"version\":\"1.0 beta+x\"}}\n{\"t\":3,\"e\":\"redo\"}\n",
    );
    let (read, skipped) = wire::read(std::str::from_utf8(&out).unwrap());
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].events, vec![st(1, Event::Undo)]);
    assert_eq!(skipped.bad_lines, 1);
    assert_eq!(skipped.newer, vec![(7, Code::OVERFLOW)]);
}

#[test]
fn a_session_past_midnight_is_joined_by_its_run() {
    let mut late = session();
    late.date = Day(late.date.0 + 1);
    let other = Session {
        run: 99,
        ..session()
    };
    let parts = vec![
        wire::Recording {
            session: session(),
            events: vec![st(1, Event::Undo)],
        },
        wire::Recording {
            session: other,
            events: vec![st(5, Event::Undo)],
        },
        wire::Recording {
            session: late,
            events: vec![st(2, Event::Redo)],
        },
    ];
    let joined = wire::join_runs(parts);
    assert_eq!(joined.len(), 2);
    assert_eq!(joined[0].session, session());
    assert_eq!(
        joined[0].events,
        vec![st(1, Event::Undo), st(2, Event::Redo)]
    );
    assert_eq!(joined[1].session.run, 99);
}

#[test]
fn source_locations_keep_only_the_part_from_src() {
    let cases = [
        ("gui/src/main.rs", Some("src/main.rs")),
        ("/home/alice/.cargo/registry/src/index.crates.io-6f17d22bba15001f/serde-1.0.229/src/de/mod.rs", Some("src/de/mod.rs")),
        ("C:\\Users\\alice\\PatioCNC\\gui\\src\\app\\edit.rs", Some("src/app/edit.rs")),
        ("/rustc/abc123/library/core/src/option.rs", Some("src/option.rs")),
        ("/home/alice/notes/build.rs", Some("build.rs")),
        ("mysrc/x.rs", Some("x.rs")),
        ("src/a b.rs", None),
        ("", None),
    ];
    for (file, want) in cases {
        assert_eq!(
            Code::source_location(file).map(Code::as_str),
            want,
            "{file}"
        );
    }
}

#[test]
fn days_stay_within_the_years_a_file_name_holds() {
    let last = Day::from_ymd(9999, 12, 31).unwrap();
    assert_eq!(Day::from_unix_secs(u64::MAX), last);
    assert_eq!(Day(i32::MAX).ymd(), (9999, 12, 31));
    assert_eq!(Day::from_ymd(10_000, 1, 1), None);
    assert_eq!(Day::from_compact(100_000_101), None);
    assert_eq!(
        Day::parse_file_name(&last.file_name().to_string()),
        Some(last)
    );
}

#[test]
fn a_bundle_reads_back_what_was_written() {
    let m =
        bundle::Manifest::this_build(bundle::install_id(42), Day::from_ymd(2026, 12, 18).unwrap());
    let d1 = Day::from_ymd(2026, 12, 17).unwrap();
    let d2 = Day::from_ymd(2026, 12, 18).unwrap();
    let zip = bundle::write(
        &m,
        &[(d2, b"two\n".as_slice()), (d1, b"one\n".as_slice())],
        &[
            ("crash-1-2.txt", b"panicked".as_slice()),
            ("../evil.txt", b"x".as_slice()),
        ],
    )
    .unwrap();
    let c = bundle::read(&zip).unwrap();
    assert_eq!(c.manifest, m);
    assert_eq!(
        c.journal,
        vec![(d1, b"one\n".to_vec()), (d2, b"two\n".to_vec())]
    );
    assert_eq!(
        c.crashes,
        vec![b"panicked".to_vec()],
        "a name the app could not have written is left out"
    );
    assert_eq!(c.other, 0);
}

#[test]
fn a_damaged_or_foreign_bundle_is_an_error() {
    assert_eq!(bundle::read(b"not a zip"), Err(bundle::BundleError::Zip));
    let m = bundle::Manifest::this_build(1, Day::from_ymd(2026, 12, 18).unwrap());
    let zip = bundle::write(&m, &[], &[]).unwrap();
    assert!(bundle::read(&zip).is_ok());
    // a zip without the manifest: a setup backup or anything else
    let mut cut = zip.clone();
    cut.truncate(zip.len() / 2);
    assert!(bundle::read(&cut).is_err());
    let text = String::from_utf8_lossy(&zip).replace("patiocnc-usage", "patiocnc-setup");
    if let Ok(c) = bundle::read(text.as_bytes()) {
        panic!("a foreign manifest was read: {c:?}");
    }
}

#[test]
fn install_ids_stay_below_2_53_and_are_never_zero() {
    assert_eq!(bundle::install_id(0), 1);
    assert!(bundle::install_id(u64::MAX) <= MAX_RUN);
    assert_eq!(bundle::parse_install_id("1f\n"), Some(31));
    for bad in ["", "0", "zz", "20000000000000", "ffffffffffffffffff"] {
        assert_eq!(bundle::parse_install_id(bad), None, "{bad}");
    }
}

#[test]
fn a_bundle_s_declared_sizes_reserve_no_memory() {
    // a thousand empty crash reports, each saying it unpacks to 40 MB: zip checks only that an entry is not longer
    // than it says, so the declared size must not be what is reserved
    let names: Vec<String> = (0..1000).map(|i| format!("c{i}")).collect();
    let crashes: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), b"".as_slice())).collect();
    let m = bundle::Manifest::this_build(1, Day::from_ymd(2026, 12, 18).unwrap());
    let mut zip = bundle::write(&m, &[], &crashes).unwrap();
    let declared = 40_000_000u32.to_le_bytes();
    let mut patched = 0;
    for i in 0..zip.len().saturating_sub(46) {
        let sig = &zip[i..i + 4];
        // the uncompressed size: at 22 in a local header, at 24 in the central directory; only the empty entries
        let at = match sig {
            [0x50, 0x4b, 0x03, 0x04] => 22,
            [0x50, 0x4b, 0x01, 0x02] => 24,
            _ => continue,
        };
        if zip[i + at..i + at + 4] == [0, 0, 0, 0] {
            zip[i + at..i + at + 4].copy_from_slice(&declared);
            patched += 1;
        }
    }
    assert_eq!(patched, 2000, "each entry's two headers");
    let c = bundle::read(&zip).expect("zip reads an entry shorter than it declares");
    assert_eq!(c.crashes.len(), 1000);
    let reserved: usize = c.crashes.iter().map(Vec::capacity).sum();
    assert!(
        reserved <= 64 << 10,
        "{reserved} bytes reserved for 1000 empty entries"
    );
}
