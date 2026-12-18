//! The journal on disk (`docs/plans/usage.md#um3--journal-window-and-bundle`). Each test has its own config folder.
use super::*;
use crate::usage::{finish, is_on, record, start_journal, stop, take, Info, CAPACITY};
use patiocnc_core::usage::{Event, Level, SCHEMA};

/// A config folder of this test's own, emptied.
fn config(tag: &str) -> PathBuf {
    let c = crate::toolmgr::config_dir().unwrap().join(tag);
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(&c).unwrap();
    c
}

fn message() -> Event {
    Event::Message {
        level: Level::Info,
        action: None,
    }
}

fn read_all(dir: &Path) -> Vec<wire::Recording> {
    let mut out = Vec::new();
    for (_, _, p) in day_files(dir) {
        let (r, skipped) = wire::read(&std::fs::read_to_string(p).unwrap());
        assert_eq!(skipped, wire::Skipped::default());
        out.extend(r);
    }
    out
}

#[test]
fn a_session_writes_lines_that_the_core_reads_back() {
    let c = config("session");
    start_journal(Some(c.clone()), CAPACITY);
    record(message());
    record(message());
    finish(Info::default());
    stop();
    let dir = folder(&c);
    let rec = read_all(&dir);
    assert_eq!(rec.len(), 1, "one session");
    assert_eq!(rec[0].session.schema, SCHEMA);
    let ev: Vec<&Event> = rec[0].events.iter().map(|s| &s.event).collect();
    assert_eq!(ev.iter().filter(|e| ***e == message()).count(), 2);
    assert!(matches!(ev.last(), Some(Event::End { .. })), "{ev:?}");
    // the install id is made at start, in its own file
    assert!(dir.join(INSTALL_ID).is_file());
    assert_eq!(install_id(&dir), install_id(&dir));
}

#[test]
fn a_second_write_on_the_same_day_adds_no_second_header() {
    let c = config("two-writes");
    let dir = folder(&c);
    let day = Day::from_ymd(2026, 12, 18).unwrap();
    let s = patiocnc_core::usage::Session::this_build(
        7,
        day,
        patiocnc_core::usage::Renderer::Unknown,
        patiocnc_core::usage::Code::new("en"),
        patiocnc_core::usage::Code::new("mm"),
        100,
    );
    let e = |t| Stamped {
        t,
        event: message(),
    };
    append(&dir, day, Some(&s), &[e(1)]).unwrap();
    append(&dir, day, None, &[e(2)]).unwrap();
    let rec = read_all(&dir);
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].events.len(), 2);
}

#[test]
fn the_oldest_day_files_go_after_90_days() {
    let c = config("prune");
    let dir = folder(&c);
    std::fs::create_dir_all(&dir).unwrap();
    let today = Day::from_ymd(2026, 12, 18).unwrap();
    let old = Day::from_ymd(2026, 9, 1).unwrap();
    let recent = Day::from_ymd(2026, 12, 1).unwrap();
    for d in [old, recent] {
        std::fs::write(dir.join(d.file_name().to_string()), "{}\n").unwrap();
    }
    std::fs::write(dir.join("notes.txt"), "mine").unwrap();
    append(
        &dir,
        today,
        None,
        &[Stamped {
            t: 0,
            event: message(),
        }],
    )
    .unwrap();
    let days: Vec<Day> = day_files(&dir).into_iter().map(|(d, _, _)| d).collect();
    assert_eq!(days, vec![recent, today]);
    assert!(dir.join("notes.txt").is_file(), "only day files are pruned");
}

#[test]
fn the_oldest_day_files_go_over_50_mb() {
    let c = config("prune-size");
    let dir = folder(&c);
    std::fs::create_dir_all(&dir).unwrap();
    let today = Day::from_ymd(2026, 12, 18).unwrap();
    let big = vec![b'x'; 30_000_000];
    let a = Day::from_ymd(2026, 12, 10).unwrap();
    let b = Day::from_ymd(2026, 12, 11).unwrap();
    std::fs::write(dir.join(a.file_name().to_string()), &big).unwrap();
    std::fs::write(dir.join(b.file_name().to_string()), &big).unwrap();
    append(
        &dir,
        today,
        None,
        &[Stamped {
            t: 0,
            event: message(),
        }],
    )
    .unwrap();
    let days: Vec<Day> = day_files(&dir).into_iter().map(|(d, _, _)| d).collect();
    assert_eq!(days, vec![b, today]);
}

#[test]
fn delete_empties_the_folder_and_replaces_the_id() {
    let c = config("delete");
    let dir = folder(&c);
    let id = install_id(&dir);
    append(
        &dir,
        today(),
        None,
        &[Stamped {
            t: 0,
            event: message(),
        }],
    )
    .unwrap();
    assert_eq!(day_files(&dir).len(), 1);
    let new = delete_all(&dir);
    assert!(day_files(&dir).is_empty());
    assert_ne!(new, id);
    assert_eq!(install_id(&dir), new);
    assert_eq!(listing(&dir).total_lines, 0);
}

#[test]
fn an_app_setup_holds_no_install_id_and_restoring_one_keeps_the_ids() {
    let a = config("setup-a");
    let b = config("setup-b");
    let id_a = install_id(&folder(&a));
    let id_b = install_id(&folder(&b));
    assert_ne!(id_a, id_b);
    std::fs::write(a.join(patiocnc_core::backup::SETTINGS), "{}").unwrap();
    let mut setup = patiocnc_core::backup::collect(&a).unwrap();
    setup.put(
        patiocnc_core::backup::MANIFEST,
        &patiocnc_core::backup::Manifest::now("test").to_json(),
    );
    let names: Vec<&String> = setup.files.keys().collect();
    assert!(
        names
            .iter()
            .all(|n| !n.contains(FOLDER) && !n.contains(INSTALL_ID)),
        "{names:?}"
    );
    patiocnc_core::backup::restore(&setup, &b).unwrap();
    assert_eq!(install_id(&folder(&b)), id_b);
    // a new folder makes its own
    let fresh = config("setup-c");
    patiocnc_core::backup::restore(&setup, &fresh).unwrap();
    let id_c = install_id(&folder(&fresh));
    assert!(id_c != id_a && id_c != id_b);
}

#[test]
fn switched_off_nothing_is_written() {
    let c = config("off");
    crate::usage::start(Some(c.clone()), false);
    assert!(!is_on());
    record(message());
    finish(Info::default());
    assert!(!folder(&c).exists(), "no folder, no id, no file");
}

#[test]
fn an_unwritable_folder_is_let_go_without_a_word() {
    let c = config("unwritable");
    // the journal's folder is a file: nothing can be written under it
    std::fs::write(folder(&c), "not a folder").unwrap();
    start_journal(Some(c.clone()), CAPACITY);
    record(message());
    finish(Info::default());
    assert!(!is_on() || take().is_empty());
    stop();
    assert!(append(
        &folder(&c),
        today(),
        None,
        &[Stamped {
            t: 0,
            event: message()
        }]
    )
    .is_err());
}

#[test]
fn the_bundle_unzips_to_the_journal_version_and_crash_reports() {
    let c = config("bundle");
    let dir = folder(&c);
    let day = Day::from_ymd(2026, 12, 18).unwrap();
    append(
        &dir,
        day,
        None,
        &[Stamped {
            t: 0,
            event: message(),
        }],
    )
    .unwrap();
    std::fs::write(c.join("crash-1-2.txt"), "panicked").unwrap();
    std::fs::write(c.join("settings.json"), "{}").unwrap();
    let dest = c.join("out.zip");
    save_bundle(&c, &dest).unwrap();
    let got = bundle::read(&std::fs::read(&dest).unwrap()).unwrap();
    assert_eq!(got.journal.len(), 1);
    assert_eq!(got.journal[0].0, day);
    let (r, _) = wire::read(std::str::from_utf8(&got.journal[0].1).unwrap());
    assert!(r.is_empty(), "a day file with no header holds no session");
    assert_eq!(got.crashes, vec![b"panicked".to_vec()]);
    assert_eq!(got.other, 0, "nothing else of the config folder: {got:?}");
    assert_eq!(got.manifest.app, bundle::APP);
    assert_eq!(got.manifest.install, install_id(&dir));
    assert_eq!(got.manifest.version.as_str(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn the_window_lists_the_newest_lines_first_and_at_most_its_limit() {
    let c = config("listing");
    let dir = folder(&c);
    let d1 = Day::from_ymd(2026, 12, 17).unwrap();
    let d2 = Day::from_ymd(2026, 12, 18).unwrap();
    let ev: Vec<Stamped> = (0..SHOWN_LINES as u64)
        .map(|t| Stamped {
            t,
            event: message(),
        })
        .collect();
    append(&dir, d1, None, &ev).unwrap();
    append(
        &dir,
        d2,
        None,
        &[Stamped {
            t: 99_999,
            event: message(),
        }],
    )
    .unwrap();
    let l = listing(&dir);
    assert_eq!(l.total_lines, SHOWN_LINES + 1);
    assert_eq!(l.lines.len(), SHOWN_LINES);
    assert!(l.lines[0].contains("99999"), "{}", l.lines[0]);
    assert_eq!(l.days, 2);
}
