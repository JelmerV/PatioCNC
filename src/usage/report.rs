//! Reading received usage bundles (`patio-gcode usage`): the bundles are joined by install id, a day file sent in two
//! bundles is read once, and a session that ran past midnight is one session. The standard reports answer the
//! questions of [the plan](../../docs/plans/usage.md#what-is-worth-recording) as tables, printed as text or CSV.
//!
//! The reader trusts nothing in a bundle: [`bundle::read`] bounds what it unpacks, a session of a newer schema is named
//! and skipped (never guessed at), and a line it cannot read is counted, not fatal. This is the one file of
//! `usage/` that holds owned text: it runs on the maintainer's computer, never in the app.

use super::bundle::{self, BundleError};
use super::summary::{percentile, Summary, Times};
use super::wire::{self, Recording};
use super::{Code, Day, FileKind, Gesture, Level, Renderer, SCHEMA};
use std::collections::{BTreeMap, BTreeSet};

/// The bundles read, by install.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    /// Each install's sessions, oldest day first, a session past midnight joined.
    pub installs: BTreeMap<u64, Vec<Recording>>,
    /// Bundles read, and their crash reports.
    pub bundles: usize,
    pub crash_reports: usize,
    /// Bundles whose manifest is of a newer schema than this build reads: file name, schema and, when this build can read
    /// the manifest, version. Skipped whole.
    pub newer_bundles: Vec<(String, u32, Option<Code>)>,
    /// Sessions of a newer schema inside a bundle this build reads: schema and version. Skipped.
    pub newer_sessions: Vec<(u32, Code)>,
    /// Lines that could not be read (and event lines before any header).
    pub bad_lines: usize,
}

/// A bundle that could not be read: its file name and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub file: String,
    pub error: BundleError,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.file, self.error)
    }
}

impl std::error::Error for LoadError {}

/// Reads `bundles` (file name and bytes). A bundle that is not a readable usage bundle is an error naming it; nothing
/// else is.
pub fn load<'a>(
    bundles: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Loaded, LoadError> {
    let mut l = Loaded::default();
    // a day file sent in two bundles (Save bundle twice the same day) is read once: the longer copy holds the other
    let mut days: BTreeMap<(u64, Day), Vec<u8>> = BTreeMap::new();
    // every bundle carries every crash report still in the config folder: count each once per install
    let mut crashes: BTreeSet<(u64, Vec<u8>)> = BTreeSet::new();
    for (name, bytes) in bundles {
        let c = match bundle::read(bytes) {
            Ok(c) => c,
            Err(BundleError::Newer(schema)) => {
                l.newer_bundles.push((name.to_string(), schema, None));
                continue;
            }
            Err(error) => {
                return Err(LoadError {
                    file: name.to_string(),
                    error,
                })
            }
        };
        if c.manifest.schema > SCHEMA {
            l.newer_bundles.push((
                name.to_string(),
                c.manifest.schema,
                Some(c.manifest.version),
            ));
            continue;
        }
        l.bundles += 1;
        crashes.extend(c.crashes.into_iter().map(|b| (c.manifest.install, b)));
        for (day, text) in c.journal {
            let kept = days.entry((c.manifest.install, day)).or_default();
            if text.len() > kept.len() {
                *kept = text;
            }
        }
    }
    let mut parts: BTreeMap<u64, Vec<Recording>> = BTreeMap::new();
    for ((install, _), text) in days {
        let (recs, skipped) = wire::read(&String::from_utf8_lossy(&text));
        l.newer_sessions.extend(skipped.newer);
        l.bad_lines += skipped.bad_lines;
        parts.entry(install).or_default().extend(recs);
    }
    l.crash_reports = crashes.len();
    l.installs = parts
        .into_iter()
        .map(|(id, recs)| (id, wire::join_runs(recs)))
        .collect();
    Ok(l)
}

/// One report: a name, its columns and its rows, already as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: &'static str,
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    fn new(name: &'static str, columns: &[&'static str]) -> Table {
        Table {
            name,
            columns: columns.to_vec(),
            rows: Vec::new(),
        }
    }

    fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    /// The rows whose first cell is `key` (for tests and quick lookups).
    pub fn find(&self, key: &str) -> Option<&[String]> {
        self.rows
            .iter()
            .find(|r| r.first().is_some_and(|c| c == key))
            .map(Vec::as_slice)
    }

    /// The table as aligned text, under its name.
    pub fn text(&self) -> String {
        let mut w: Vec<usize> = self.columns.iter().map(|c| c.chars().count()).collect();
        for r in &self.rows {
            for (i, c) in r.iter().enumerate() {
                if let Some(wi) = w.get_mut(i) {
                    *wi = (*wi).max(c.chars().count());
                }
            }
        }
        let line = |cells: &mut dyn Iterator<Item = &str>| {
            let mut s = String::new();
            for (i, c) in cells.enumerate() {
                if i > 0 {
                    s.push_str("  ");
                }
                s.push_str(c);
                let pad = w
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub(c.chars().count());
                s.extend(std::iter::repeat_n(' ', pad));
            }
            s.truncate(s.trim_end().len());
            s.push('\n');
            s
        };
        let mut out = format!("== {} ==\n", self.name);
        out.push_str(&line(&mut self.columns.iter().copied()));
        for r in &self.rows {
            out.push_str(&line(&mut r.iter().map(String::as_str)));
        }
        if self.rows.is_empty() {
            out.push_str("(none)\n");
        }
        out
    }

    /// The table as CSV (RFC 4180: a cell with a comma, a quote or a line break is quoted).
    pub fn csv(&self) -> String {
        let cell = |c: &str| {
            if c.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", c.replace('"', "\"\""))
            } else {
                c.to_string()
            }
        };
        let mut out = String::new();
        let mut put = |cells: Vec<String>| {
            out.push_str(&cells.join(","));
            out.push_str("\r\n");
        };
        put(self.columns.iter().map(|c| cell(c)).collect());
        for r in &self.rows {
            put(r.iter().map(|c| cell(c)).collect());
        }
        out
    }
}

fn n(v: impl std::fmt::Display) -> String {
    v.to_string()
}

fn opt(v: Option<u32>) -> String {
    v.map_or_else(|| "-".to_string(), |v| v.to_string())
}

/// Hours with one decimal.
fn hours(ms: u64) -> String {
    format!("{:.1}", ms as f64 / 3_600_000.0)
}

fn level(l: Level) -> &'static str {
    match l {
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
    }
}

fn renderer(r: Renderer) -> &'static str {
    match r {
        Renderer::Gpu => "gpu",
        Renderer::Software => "software",
        Renderer::Unknown => "unknown",
    }
}

fn file_kind(k: FileKind) -> &'static str {
    match k {
        FileKind::Open => "open",
        FileKind::Save => "save",
        FileKind::Import => "import",
        FileKind::Export => "export",
    }
}

fn gesture(g: Gesture) -> &'static str {
    match g {
        Gesture::Click => "click",
        Gesture::DoubleClick => "double_click",
        Gesture::RightClick => "right_click",
        Gesture::MiddleClick => "middle_click",
        Gesture::DragStart => "drag_start",
        Gesture::DragEnd => "drag_end",
        Gesture::Scroll => "scroll",
        Gesture::Zoom => "zoom",
    }
}

fn times_row(name: String, t: &Times) -> Vec<String> {
    vec![name, n(t.count()), opt(t.p(50)), opt(t.p(95)), n(t.failed)]
}

/// The standard reports of `l`. `actions` names every action the app has (for `patio-gcode usage --actions`); with it,
/// the actions nobody ran are listed too, with a count of 0.
pub fn reports(l: &Loaded, actions: &[&str]) -> Vec<Table> {
    let all: Vec<&Recording> = l.installs.values().flatten().collect();
    let s = Summary::of(all.iter().copied());
    // which installs ran each action, so one person's habit is not read as everyone's
    let mut ran_by: BTreeMap<Code, BTreeSet<u64>> = BTreeMap::new();
    for (id, recs) in &l.installs {
        let one = Summary::of(recs);
        for (a, c) in one.actions {
            if c.run > 0 {
                ran_by.entry(a).or_default().insert(*id);
            }
        }
    }
    vec![
        overview(l, &s),
        by_version(l),
        actions_table(&s, &ran_by, actions),
        palette(&s),
        steps(&s),
        undo_after(&s),
        edits(&s),
        errors(&s),
        performance(l),
        tools(&s),
        inputs(&s),
        jobs(&s),
        files(&s),
        crashes(&s),
    ]
}

fn overview(l: &Loaded, s: &Summary) -> Table {
    let mut t = Table::new("overview", &["what", "value"]);
    // sessions by schema and version, counted: one that ran past midnight is in two day files
    let mut sessions: BTreeMap<(u32, &str), usize> = BTreeMap::new();
    for (schema, v) in &l.newer_sessions {
        *sessions.entry((*schema, v.as_str())).or_default() += 1;
    }
    let skipped: Vec<String> = l
        .newer_bundles
        .iter()
        .map(|(f, schema, v)| match v {
            Some(v) => format!("{f} (schema {schema}, {})", v.as_str()),
            None => format!("{f} (schema {schema})"),
        })
        .chain(
            sessions
                .iter()
                .map(|((schema, v), c)| format!("{c} session day file(s) (schema {schema}, {v})")),
        )
        .collect();
    for (k, v) in [
        ("bundles", n(l.bundles)),
        ("installs", n(l.installs.len())),
        ("sessions", n(s.sessions)),
        ("sessions ended cleanly", n(s.clean_ends)),
        ("hours open", hours(s.duration_ms)),
        ("hours active", hours(s.active_ms)),
        ("crash reports", n(l.crash_reports)),
        ("events dropped (ring full)", n(s.dropped)),
        ("lines not read", n(l.bad_lines)),
        (
            "skipped, newer schema",
            if skipped.is_empty() {
                "0".to_string()
            } else {
                skipped.join("; ")
            },
        ),
    ] {
        t.row(vec![k.to_string(), v]);
    }
    t
}

fn by_version(l: &Loaded) -> Table {
    let mut t = Table::new(
        "sessions by version",
        &["version", "os", "installs", "sessions"],
    );
    let mut m: BTreeMap<(Code, Code), (BTreeSet<u64>, u32)> = BTreeMap::new();
    for (id, recs) in &l.installs {
        for r in recs {
            let e = m.entry((r.session.version, r.session.os)).or_default();
            e.0.insert(*id);
            e.1 += 1;
        }
    }
    for ((v, os), (ids, sessions)) in m {
        t.row(vec![
            n(v.as_str()),
            n(os.as_str()),
            n(ids.len()),
            n(sessions),
        ]);
    }
    t
}

fn actions_table(s: &Summary, ran_by: &BTreeMap<Code, BTreeSet<u64>>, known: &[&str]) -> Table {
    let mut t = Table::new("actions", &["action", "run", "refused", "installs"]);
    let mut rows: Vec<(String, u32, u32, usize)> = s
        .actions
        .iter()
        .map(|(a, c)| {
            (
                a.as_str().to_string(),
                c.run,
                c.refused,
                ran_by.get(a).map_or(0, BTreeSet::len),
            )
        })
        .collect();
    for k in known {
        let k = k.trim();
        if !k.is_empty() && !rows.iter().any(|r| r.0 == k) {
            rows.push((k.to_string(), 0, 0, 0));
        }
    }
    // the most run first; the actions nobody ran at the end
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    for (a, run, refused, installs) in rows {
        t.row(vec![a, n(run), n(refused), n(installs)]);
    }
    t
}

fn palette(s: &Summary) -> Table {
    let mut t = Table::new("palette", &["ended", "count"]);
    t.row(vec!["no match".into(), n(s.palette_no_match)]);
    t.row(vec!["closed with Esc".into(), n(s.palette_escaped)]);
    t
}

fn steps(s: &Summary) -> Table {
    let mut t = Table::new("steps", &["step", "hours", "share %"]);
    let total = s.step_ms.values().fold(0u64, |a, b| a.saturating_add(*b));
    for step in ["design", "operations", "export"] {
        let ms = s.step_ms.get(&Code::new(step)).copied().unwrap_or(0);
        let share = if total == 0 {
            0.0
        } else {
            ms as f64 * 100.0 / total as f64
        };
        t.row(vec![step.into(), hours(ms), format!("{share:.0}")]);
    }
    t.row(vec![
        "sessions that exported".into(),
        n(s.first_export_ms.len()),
        String::new(),
    ]);
    t.row(vec![
        "minutes to first export (p50)".into(),
        percentile(&s.first_export_ms, 50).map_or_else(
            || "-".to_string(),
            |ms| format!("{:.1}", f64::from(ms) / 60_000.0),
        ),
        String::new(),
    ]);
    t
}

fn undo_after(s: &Summary) -> Table {
    let mut t = Table::new(
        "undone within 5 s",
        &["action", "undone", "run", "undone %"],
    );
    let mut rows: Vec<(Code, u32)> = s.undo_after.iter().map(|(a, u)| (*a, *u)).collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.as_str().cmp(b.0.as_str())));
    for (a, undone) in rows {
        let run = s.actions.get(&a).map_or(0, |c| c.run);
        let pct = if run == 0 {
            0.0
        } else {
            f64::from(undone) * 100.0 / f64::from(run)
        };
        t.row(vec![n(a.as_str()), n(undone), n(run), format!("{pct:.0}")]);
    }
    t
}

fn edits(s: &Summary) -> Table {
    let mut t = Table::new("edits", &["outcome", "count"]);
    let sum = |m: &BTreeMap<Code, u32>| m.values().map(|c| u64::from(*c)).sum::<u64>();
    t.row(vec!["changed".into(), n(s.edits_changed)]);
    t.row(vec!["no change".into(), n(s.edits_no_op)]);
    t.row(vec!["refused".into(), n(sum(&s.edits_refused))]);
    t.row(vec![
        "frames (schema 1)".into(),
        n(u64::from(s.edit_frames) + sum(&s.edit_frames_refused)),
    ]);
    t
}

fn errors(s: &Summary) -> Table {
    let mut t = Table::new(
        "errors and refusals",
        &["kind", "code or level", "action", "count"],
    );
    let mut rows: Vec<[String; 4]> = Vec::new();
    for ((l, a), c) in &s.messages {
        if *l != Level::Info {
            rows.push([
                "message".into(),
                level(*l).into(),
                a.map_or_else(|| "-".to_string(), |a| a.as_str().to_string()),
                n(c),
            ]);
        }
    }
    for (kind, refused) in [
        ("edit refused", &s.edits_refused),
        ("edit refused, frames (schema 1)", &s.edit_frames_refused),
    ] {
        for (code, c) in refused {
            rows.push([kind.into(), n(code.as_str()), "-".into(), n(c)]);
        }
    }
    for (code, c) in &s.refusals {
        rows.push(["refusal".into(), n(code.as_str()), "-".into(), n(c)]);
    }
    rows.sort_by(|a, b| {
        let count = |r: &[String; 4]| r[3].parse::<u32>().unwrap_or(0);
        count(b).cmp(&count(a)).then(a.cmp(b))
    });
    for r in rows {
        t.row(r.to_vec());
    }
    t
}

fn performance(l: &Loaded) -> Table {
    let mut t = Table::new(
        "performance by version and platform",
        &[
            "version",
            "os",
            "renderer",
            "generations",
            "gen p50 ms",
            "gen p95 ms",
            "cache hits",
            "frames",
            "frame p50 ms",
            "frame p95 ms",
            "slow frames",
        ],
    );
    let mut groups: BTreeMap<(Code, Code, &'static str), Vec<&Recording>> = BTreeMap::new();
    for r in l.installs.values().flatten() {
        groups
            .entry((
                r.session.version,
                r.session.os,
                renderer(r.session.renderer),
            ))
            .or_default()
            .push(r);
    }
    let ms = |us: Option<u32>| match us {
        None => "-".to_string(),
        Some(u32::MAX) => ">1000".to_string(),
        Some(us) => format!("{:.1}", f64::from(us) / 1000.0),
    };
    for ((v, os, renderer), recs) in groups {
        let s = Summary::of(recs.iter().copied());
        let slow: usize = s.slow_frames.values().map(Times::count).sum();
        t.row(vec![
            n(v.as_str()),
            n(os.as_str()),
            n(renderer),
            n(s.generation.count()),
            opt(s.generation.p(50)),
            opt(s.generation.p(95)),
            n(s.generation_cache_hits),
            n(s.frames.total()),
            ms(s.frames.percentile_us(50)),
            ms(s.frames.percentile_us(95)),
            n(slow),
        ]);
    }
    t
}

fn tools(s: &Summary) -> Table {
    let mut t = Table::new(
        "tools and tool windows",
        &["name", "kind", "opened", "applied", "cancelled"],
    );
    let mut rows: Vec<(&(bool, Code), &[u32; 3])> = s.tools.iter().collect();
    rows.sort_by(|a, b| {
        b.1[0]
            .cmp(&a.1[0])
            .then(a.0 .1.as_str().cmp(b.0 .1.as_str()))
    });
    for ((window, name), [o, a, c]) in rows {
        t.row(vec![
            n(name.as_str()),
            n(if *window { "window" } else { "canvas tool" }),
            n(o),
            n(a),
            n(c),
        ]);
    }
    t
}

fn inputs(s: &Summary) -> Table {
    let mut t = Table::new("interactions", &["area", "gesture", "count"]);
    for ((area, g), c) in &s.inputs {
        t.row(vec![n(area.as_str()), n(gesture(*g)), n(c)]);
    }
    t
}

fn jobs(s: &Summary) -> Table {
    let mut t = Table::new(
        "background jobs",
        &["job", "time until", "count", "p50 ms", "p95 ms", "lost"],
    );
    for (until, jobs) in [
        ("finished", &s.jobs),
        ("collected (schema 1)", &s.jobs_collected),
    ] {
        for (name, times) in jobs {
            let mut r = times_row(n(name.as_str()), times);
            r.insert(1, until.into());
            t.row(r);
        }
    }
    t
}

fn files(s: &Summary) -> Table {
    let mut t = Table::new(
        "files",
        &["kind", "format", "count", "p50 ms", "p95 ms", "failed"],
    );
    for ((kind, format), times) in &s.files {
        let mut r = times_row(n(file_kind(*kind)), times);
        r.insert(1, n(format.as_str()));
        t.row(r);
    }
    for (post, c) in &s.posts {
        t.row(vec![
            "post".into(),
            n(post.as_str()),
            n(c),
            "-".into(),
            "-".into(),
            "0".into(),
        ]);
    }
    t
}

fn crashes(s: &Summary) -> Table {
    let mut t = Table::new("crashes", &["thread", "where", "count"]);
    let mut rows: Vec<(&(Code, Code, u32), &u32)> = s.crashes.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for ((thread, file, line), c) in rows {
        t.row(vec![
            n(thread.as_str()),
            format!("{}:{line}", file.as_str()),
            n(c),
        ]);
    }
    t
}
