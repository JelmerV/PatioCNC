//! Document history memory and timing (acceptance row H4, then the editing plan's "Memory and timing").
//!
//! Since Ext 2a-0 the `Document` history is the inverse journal: a step keeps typed changes, not a whole-project copy, capped
//! at 60 steps across undo and redo.
//!
//! - `document_history_is_capped_and_independent_of_project_size` (runs in CI): the cap, and equal retained bytes for the
//!   same edits on projects of different sizes.
//! - `history_baseline` (`#[ignore]`, release only): apply/undo/redo/continuous-frame latency and the journal's estimated
//!   retained bytes at 1k, 10k and 100k simple shapes. Run it with
//!   `cargo test --locked --release --test integration history_memory:: -- --ignored --nocapture`.
//!   It is a measurement, not a gate: it asserts nothing about time.
//!
//! `snapshot_bytes` estimates one whole-project copy (each shape's struct, point, operation-id and name buffers), which a
//! working-copy command (`commands::scripted::run`, `commands::derived`) still makes transiently when the document has no
//! kept copy.
use patiocnc_core::document::edit::{Change, ListEdit};
use patiocnc_core::document::Document;
use patiocnc_core::history::journal::Journal;
use patiocnc_core::history::Scope;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::shapes;
use std::time::{Duration, Instant};

fn project_with(n: usize) -> Document {
    let mut file = shapes::blank_project();
    let cols = 1000usize;
    file.data.loops = (0..n)
        .map(|i| {
            let (x, y) = ((i % cols) as f64 * 12.0, (i / cols) as f64 * 12.0);
            shapes::new_rect([x, y], [x + 10.0, y + 10.0], 0.0, None)
        })
        .collect();
    Document::new(file, String::new())
}

fn loop_bytes(l: &LoopData) -> usize {
    std::mem::size_of::<LoopData>()
        + l.pts.len() * std::mem::size_of::<i64>()
        + l.ops.capacity() * std::mem::size_of::<i64>()
        + l.name.capacity()
}

/// Lower-bound heap estimate of one whole-project snapshot (see the module comment for what it omits).
fn snapshot_bytes(d: &ProjectData) -> usize {
    std::mem::size_of::<ProjectData>() + d.loops.iter().map(loop_bytes).sum::<usize>()
}

fn retained_history_bytes(doc: &Document) -> usize {
    doc.history().retained_bytes()
}

fn nudge(d: &mut ProjectData, k: usize, dx: i64) {
    let l = &mut d.loops[k];
    for x in l.pts.moving().iter_mut().step_by(2) {
        *x += dx;
    }
}

#[test]
fn document_history_is_capped_and_independent_of_project_size() {
    let n = 50;
    let mut doc = project_with(n);
    for i in 0..70 {
        patiocnc_core::commands::scripted::run(&mut doc, Some("nudge"), |d| nudge(d, i % n, 1000))
            .unwrap();
    }
    let h = doc.history();
    assert_eq!(
        h.undo_len(),
        60,
        "the history keeps at most 60 steps across undo and redo"
    );
    // Ext 2a-0: steps hold typed inverses, not whole-project snapshots, so a fixed-size edit retains the same bytes
    // whatever the size of the project.
    let mut big = project_with(n * 20);
    for i in 0..70 {
        patiocnc_core::commands::scripted::run(&mut big, Some("nudge"), |d| nudge(d, i % n, 1000))
            .unwrap();
    }
    assert_eq!(h.retained_bytes(), big.history().retained_bytes());
    // A continuous gesture is one step however many frames it has.
    for _ in 0..5 {
        patiocnc_core::commands::scripted::run_continuous(&mut doc, Some("drag"), |d| {
            nudge(d, 0, 10)
        })
        .unwrap();
    }
    doc.end_continuous();
    assert_eq!(doc.history().undo_len(), 60);
    assert_eq!(doc.history().undo_step(59).map(|s| s.0), Some("drag"));
}

fn stats(mut v: Vec<Duration>) -> (f64, f64) {
    v.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let median = ms(v[v.len() / 2]);
    let p95 = ms(v[((v.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(v.len() - 1)]);
    (median, p95)
}

#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn history_baseline() {
    println!(
        "| shapes | typed edit median/p95 ms | undo median/p95 ms | redo median/p95 ms | drag frame median/p95 ms | \
         working-copy command median/p95 ms | panel edit frame median/p95 ms | saved-copy ms | one snapshot (est. MiB) | retained after 60 edits (est. MiB) |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for &n in &[1_000usize, 10_000, 100_000] {
        let mut doc = project_with(n);
        let samples = if n >= 100_000 { 20 } else { 60 };
        let (mut edits, mut undos, mut redos, mut frames, mut derived, mut panel) =
            (vec![], vec![], vec![], vec![], vec![], vec![]);
        let one_shape = |doc: &patiocnc_core::document::Document, i: usize| {
            std::collections::BTreeSet::from([doc.data().loops[i % n].id])
        };
        for i in 0..samples {
            let s = one_shape(&doc, i);
            let t = Instant::now();
            patiocnc_core::commands::translate_selection(&mut doc, &s, 1.0, 0.0).unwrap();
            edits.push(t.elapsed());
        }
        let retained = retained_history_bytes(&doc);
        for _ in 0..samples {
            let t = Instant::now();
            doc.undo(Scope::All);
            undos.push(t.elapsed());
        }
        for _ in 0..samples {
            let t = Instant::now();
            doc.redo(Scope::All);
            redos.push(t.elapsed());
        }
        let s0 = one_shape(&doc, 0);
        for _ in 0..samples {
            let t = Instant::now();
            patiocnc_core::commands::drag_selection(&mut doc, &s0, 0.01, 0.0).unwrap();
            frames.push(t.elapsed());
        }
        doc.end_continuous();
        for i in 0..samples.min(20) {
            let t = Instant::now();
            patiocnc_core::commands::scripted::run(&mut doc, Some("nudge"), |d| {
                nudge(d, i % n, 1000)
            })
            .unwrap();
            derived.push(t.elapsed());
        }
        // a field of the project panel dragged: one typed intent a frame (a panel drawn with nothing typed asks for
        // nothing and makes no document call)
        let mut stock = doc.data().stock.clone();
        for _ in 0..samples {
            stock.w += 1.0;
            let intent = patiocnc_core::commands::panel::Intent::Stock(stock.clone());
            let t = Instant::now();
            patiocnc_core::commands::panel::apply(&mut doc, &intent).unwrap();
            panel.push(t.elapsed());
        }
        doc.end_continuous();
        let t = Instant::now();
        doc.capture_saved_data();
        let saved = t.elapsed().as_secs_f64() * 1e3;
        let one = snapshot_bytes(doc.data()) as f64 / (1024.0 * 1024.0);
        let (em, ep) = stats(edits);
        let (um, up) = stats(undos);
        let (rm, rp) = stats(redos);
        let (fm, fp) = stats(frames);
        let (dm, dp) = stats(derived);
        let (im, ip) = stats(panel);
        println!(
            "| {n} | {em:.3} / {ep:.3} | {um:.3} / {up:.3} | {rm:.3} / {rp:.3} | {fm:.3} / {fp:.3} | {dm:.3} / {dp:.3} | {im:.3} / {ip:.3} | {saved:.3} | {one:.2} | {:.2} |",
            retained as f64 / (1024.0 * 1024.0)
        );
    }
}

fn journal_nudge(
    h: &mut Journal,
    d: &mut ProjectData,
    sel: &mut patiocnc_core::selection::Selection,
    at: usize,
) {
    let mut value = d.loops[at].clone();
    for x in value.pts.moving().iter_mut().step_by(2) {
        *x += 1000;
    }
    let edit = Change::Shape(ListEdit::Replace {
        id: value.id,
        value,
    });
    h.record(d, sel, "nudge", vec![edit], None).unwrap();
}

#[test]
fn journal_retained_memory_depends_on_edits_and_selection() {
    fn retained(shapes: usize, moves: usize) -> usize {
        let mut d = project_with(shapes).data().clone();
        let mut sel = patiocnc_core::selection::Selection::from([d.loops[0].id]);
        let mut h = Journal::default();
        for index in 0..moves {
            journal_nudge(&mut h, &mut d, &mut sel, index % shapes);
        }
        h.retained_bytes()
    }

    assert_eq!(retained(1_000, 1), retained(100_000, 1));
    assert_eq!(retained(50, 60), retained(50, 1_000));
}

#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn journal_measurement() {
    println!("| shapes | apply median/p95 ms | undo median/p95 ms | redo median/p95 ms | 20 entries (estimated bytes) |");
    println!("|---|---|---|---|---|");
    for n in [1_000, 10_000, 100_000] {
        let mut d = project_with(n).data().clone();
        let mut sel = patiocnc_core::selection::Selection::from([d.loops[0].id]);
        let mut h = Journal::default();
        let (mut apply, mut undo, mut redo) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..20 {
            let start = Instant::now();
            journal_nudge(&mut h, &mut d, &mut sel, i);
            apply.push(start.elapsed());
        }
        for _ in 0..20 {
            let start = Instant::now();
            h.undo(&mut d, &mut sel, Scope::All).unwrap().unwrap();
            undo.push(start.elapsed());
        }
        for _ in 0..20 {
            let start = Instant::now();
            h.redo(&mut d, &mut sel, Scope::All).unwrap().unwrap();
            redo.push(start.elapsed());
        }
        let ((am, ap), (um, up), (rm, rp)) = (stats(apply), stats(undo), stats(redo));
        println!(
            "| {n} | {am:.3} / {ap:.3} | {um:.3} / {up:.3} | {rm:.3} / {rp:.3} | {} |",
            h.retained_bytes()
        );
    }
}
