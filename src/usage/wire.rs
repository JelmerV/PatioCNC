//! The journal's JSON-lines form: a session is a [`Session`] header line followed by its events, one [`Stamped`] per line.
//! A day file holds the sessions of that day one after another; a flush appends lines to the open session.

use super::{Code, Session, Stamped, SCHEMA};
use serde::{Deserialize, Serialize};
use std::io::Write;

/// One line of a journal file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Line {
    Session { session: Session },
    Event(Stamped),
}

/// Appends a session's header line to `out`.
pub fn write_session(out: &mut Vec<u8>, s: &Session) {
    write_line(out, &Line::Session { session: *s });
}

/// Appends one line per event to `out`.
pub fn write_events(out: &mut Vec<u8>, events: &[Stamped]) {
    for e in events {
        write_line(out, &Line::Event(*e));
    }
}

fn write_line(out: &mut Vec<u8>, l: &Line) {
    // Writing to a Vec cannot fail, and every field serializes: an error here would only drop the line.
    if serde_json::to_writer(&mut *out, l).is_ok() {
        let _ = out.write_all(b"\n");
    }
}

/// One session read back.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub session: Session,
    pub events: Vec<Stamped>,
}

/// What [`read`] could not take: neither stops it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skipped {
    /// Sessions of a schema newer than this build's, by schema number, each with its version (never guessed at).
    pub newer: Vec<(u32, Code)>,
    /// Lines that were not JSON, named an unknown event, or held a name that is not a code; and event lines before any
    /// session header (a truncated file).
    pub bad_lines: usize,
}

/// Reads the sessions of a journal file. A session whose schema is newer than [`SCHEMA`] is skipped with its lines and
/// named in [`Skipped::newer`]; any other line that cannot be read is counted and skipped. An event line with a newer
/// session's lines belongs to that skipped session.
pub fn read(text: &str) -> (Vec<Recording>, Skipped) {
    let mut out: Vec<Recording> = Vec::new();
    let mut skipped = Skipped::default();
    // true while the lines belong to a session that was skipped
    let mut in_newer = false;
    let mut have_session = false;
    for raw in text.lines() {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        // A header of a newer schema may carry fields this build does not know: look at its schema number first. A header
        // that cannot be read at all takes its session's lines with it, so they never join the session before.
        if raw.starts_with(HEADER_START) {
            match header(raw) {
                Header::Newer(schema, version) => {
                    skipped.newer.push((schema, version));
                    in_newer = true;
                    continue;
                }
                Header::Unreadable => {
                    skipped.bad_lines += 1;
                    in_newer = true;
                    continue;
                }
                Header::Current => {}
            }
        }
        match serde_json::from_str::<Line>(raw) {
            Ok(Line::Session { session }) => {
                in_newer = false;
                have_session = true;
                out.push(Recording {
                    session,
                    events: Vec::new(),
                });
            }
            _ if in_newer => {}
            Ok(Line::Event(e)) if have_session => {
                if let Some(r) = out.last_mut() {
                    r.events.push(e);
                }
            }
            _ => skipped.bad_lines += 1,
        }
    }
    (out, skipped)
}

/// How every header line starts (`write_session` writes the `session` key first and alone).
const HEADER_START: &str = "{\"session\":";

enum Header {
    Current,
    Newer(u32, Code),
    Unreadable,
}

/// A header line's schema: this build's (or older), a newer one with its version, or none that can be read.
fn header(raw: &str) -> Header {
    #[derive(Deserialize)]
    struct Head {
        session: Probe,
    }
    #[derive(Deserialize)]
    struct Probe {
        schema: u32,
        // read as a plain value: a newer build may write a version this one would not take as a code
        version: Option<serde_json::Value>,
    }
    match serde_json::from_str::<Head>(raw) {
        Ok(h) if h.session.schema > SCHEMA => Header::Newer(
            h.session.schema,
            h.session
                .version
                .as_ref()
                .and_then(serde_json::Value::as_str)
                .and_then(Code::intern)
                .unwrap_or(Code::OVERFLOW),
        ),
        Ok(_) if serde_json::from_str::<Line>(raw).is_ok() => Header::Current,
        _ => Header::Unreadable,
    }
}

/// Joins the parts of a session that ran past midnight (one per day file, each under a header with the same
/// [`Session::run`]) into one recording, in the order given (read the day files oldest first). The first part's header
/// stands for the whole.
pub fn join_runs(parts: Vec<Recording>) -> Vec<Recording> {
    let mut out: Vec<Recording> = Vec::new();
    // by run id, so a day file of many sessions (a received one may hold anything) joins in linear time
    let mut at: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    for p in parts {
        match at.get(&p.session.run) {
            Some(&i) => out[i].events.extend(p.events),
            None => {
                at.insert(p.session.run, out.len());
                out.push(p);
            }
        }
    }
    out
}
