//! Usage and performance recording: what the app was asked to do and how long it took, never what the user drew
//! ([plan](../../docs/plans/usage.md)).
//!
//! This module decides everything that can be decided without a window: the [`Event`] type, the preallocated [`Ring`] the
//! UI thread pushes into, the power-of-ten [`Bucket`]s, the frame-time [`Histogram`], the [`Summary`] of a session, the
//! JSON-lines form with its schema version ([`wire`]) and the journal's rotation rule ([`journal`]). It has no clock, no
//! I/O and no network; the GUI (`gui/src/usage.rs`) owns the hooks and the files.
//!
//! **The event carries no text.** Every name in an event is a [`Code`]: a `&'static str` written in the source (an action's
//! variant name, a job name, a diagnostic code), never a file name, a path or anything taken from a project. There is no
//! `String` in this module outside the offline reader (`tests/usage.rs` refuses one), so what cannot be stored cannot leak.

pub mod bundle;
mod code;
pub mod journal;
pub mod report;
mod ring;
mod stats;
mod summary;
pub mod wire;

pub use code::Code;
pub use journal::Day;
pub use ring::Ring;
pub use stats::{bucket, Bucket, Histogram, FRAME_EDGES_US};
pub use summary::{percentile, Summary};

use crate::opkind::OpKind;
use serde::{Deserialize, Serialize};

/// The version of the JSON-lines form this build writes. It rises when a field is removed or renamed, or a meaning changes;
/// a reader skips a session of a newer schema and names it, never guesses. Adding an event variant or a field does not
/// raise it: an older reader counts a line with an unknown event as unreadable and goes on (an unknown field is ignored, an
/// unknown operation kind is left out of [`Kinds`]). An older session is read by what its schema meant.
///
/// - 1: the first form. [`Event::Job`]'s `ms` ran until the app collected the result, however late.
/// - 2: [`Event::Job`]'s `ms` ends when the worker does, and a check the app repeats on its own (`theme`) is recorded only
///   when its worker is lost. [`Event::Edit`] is one per gesture (a drag, a held step arrow, a typed value); in schema 1 it
///   was one per frame of it.
pub const SCHEMA: u32 = 2;

/// The largest [`Session::run`]: 2^53 - 1, the largest integer a double holds exactly.
pub const MAX_RUN: u64 = (1 << 53) - 1;

/// One recorded event with its time: milliseconds since the session started (never a wall-clock time).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stamped {
    pub t: u64,
    #[serde(flatten)]
    pub event: Event,
}

/// Where an action was started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    Menu,
    Palette,
    Shortcut,
    RightClick,
    /// The header bar: Undo, Redo, the step tabs and the step's own button.
    Header,
    /// A button or link inside a panel or window that runs a listed action.
    Panel,
}

/// How serious a banner message was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Error,
    Warning,
    Info,
}

/// What became of one edit sent to the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditOutcome {
    Changed,
    NoOp,
    /// Refused, with the `EditError` variant's name ([`edit_error_code`]).
    Refused(Code),
}

/// A canvas tool or a tool window: opened, applied or cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Opened,
    Applied,
    Cancelled,
}

/// What a file event was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Open,
    Save,
    Import,
    Export,
}

/// A pointer or touch interaction, by kind. Never where on the screen, never which key: only what kind of thing the
/// person did, and (in [`Event::Input`]) in which part of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gesture {
    Click,
    DoubleClick,
    RightClick,
    MiddleClick,
    DragStart,
    DragEnd,
    /// A scroll, once per run of scrolling (a pause starts a new one).
    Scroll,
    /// A pinch or Ctrl+wheel zoom, once per run.
    Zoom,
}

/// A first-run or help moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onboarding {
    SetupFinished,
    SetupSkipped,
    TipDismissed,
}

/// A set of operation kinds, kept as one bit per [`OpKind`] (its place in [`OpKind::ALL`]); written as the kinds' names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Kinds(u16);

impl Kinds {
    pub fn insert(&mut self, k: OpKind) {
        self.0 |= 1 << kind_bit(k);
    }
    pub fn contains(self, k: OpKind) -> bool {
        self.0 & (1 << kind_bit(k)) != 0
    }
    pub fn iter(self) -> impl Iterator<Item = OpKind> {
        OpKind::ALL.into_iter().filter(move |k| self.contains(*k))
    }
}

impl FromIterator<OpKind> for Kinds {
    fn from_iter<I: IntoIterator<Item = OpKind>>(it: I) -> Self {
        let mut s = Kinds::default();
        for k in it {
            s.insert(k);
        }
        s
    }
}

// one bit per kind: a 17th kind needs a wider set
const _: () = assert!(OpKind::ALL.len() <= 16);

fn kind_bit(k: OpKind) -> u32 {
    OpKind::ALL.iter().position(|x| *x == k).unwrap_or(0) as u32
}

impl Serialize for Kinds {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter().map(OpKind::as_str))
    }
}

impl<'de> Deserialize<'de> for Kinds {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // a kind added after this build is left out, so the rest of the line still reads
        let names = Vec::<Code>::deserialize(d)?;
        Ok(names
            .into_iter()
            .filter_map(|c| OpKind::parse(c.as_str()))
            .collect())
    }
}

/// One thing that happened. Every field is an enum, an integer, a [`Bucket`] or a [`Code`]: no text, no path, no number
/// taken from the project. Variant and field names are the wire form, so renaming one raises [`SCHEMA`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "snake_case")]
pub enum Event {
    /// An action was asked for: its `ActionId` variant name, where from, and whether it was refused (greyed out).
    Action {
        action: Code,
        surface: Surface,
        refused: bool,
    },
    /// The command palette closed: with no match for its search, or with Esc before anything was run (never the query).
    PaletteMiss {
        escaped: bool,
    },
    /// A click, drag, scroll or zoom in a part of the window (`canvas`, `view3d`, `left`, `right`, `header`, `toolbar`,
    /// `status`, `window` for a dialog or menu over the rest, `other`). Its time says when; nothing says where in the part.
    Input {
        gesture: Gesture,
        area: Code,
    },
    /// The workflow step changed to `step` (`workflow::Step::as_str`). The time in a step is the gap to the next change.
    Step {
        step: Code,
    },
    /// The first G-code export of the session.
    FirstExport,
    /// A canvas tool (its `TOOLS` name) was taken up, finished or dropped.
    CanvasTool {
        tool: Code,
        phase: Phase,
    },
    /// A tool window (its `WINDOWS` or tool registry name) was opened, applied or cancelled.
    ToolWindow {
        window: Code,
        phase: Phase,
    },
    /// The 3D view was shown or hidden.
    View3d {
        on: bool,
    },
    /// The guided tour reached a step (0 is the first).
    Tour {
        step: u8,
    },
    /// An edit was sent to the document. A gesture (a drag, a held step arrow, a typed value) is one edit, recorded when it
    /// ends: `changed` when it left an undo step, `no_op` when it ended where it began or was cancelled, and a refusal once
    /// per reason (schema 1: one event per frame).
    Edit {
        outcome: EditOutcome,
    },
    Undo,
    Redo,
    /// Toolpath generation finished or was cancelled.
    Generation {
        ms: u32,
        cancelled: bool,
        kinds: Kinds,
        shapes: Bucket,
        moves: Bucket,
        cache_hit: bool,
    },
    /// A background job finished (`lost`: its worker died without a result). `ms` is the time from its start until its
    /// worker ended, not until the app collected the result (schema 1: until collected).
    Job {
        name: Code,
        ms: u32,
        lost: bool,
    },
    /// One frame took longer than the slow-frame limit.
    SlowFrame {
        ms: u32,
        step: Code,
        view3d: bool,
        shapes: Bucket,
    },
    /// The frame-time histogram since the previous one (written with each flush).
    Frames {
        hist: Histogram,
    },
    /// A banner message, with the action that was running when it appeared.
    Message {
        level: Level,
        action: Option<Code>,
    },
    /// A check or export refused, by diagnostic code.
    Refusal {
        code: Code,
    },
    /// A file was opened, saved, imported or exported: its format, size and time, and the error kind if it failed.
    File {
        kind: FileKind,
        format: Code,
        size: Bucket,
        ms: u32,
        error: Option<Code>,
    },
    /// The post an export used: a built-in post's id, or `custom`.
    Post {
        post: Code,
    },
    Onboarding {
        what: Onboarding,
    },
    /// A preference that differs from its default (its key, never its value).
    Preference {
        key: Code,
    },
    /// A crash: the thread's name and the code location of the panic.
    Crash {
        thread: Code,
        file: Code,
        line: u32,
    },
    /// Events dropped because the ring was full since the previous write.
    Dropped {
        count: u32,
    },
    /// The session ended cleanly, with the time the window had input or work.
    End {
        active_ms: u64,
    },
}

/// The name of an `EditError` variant, for [`EditOutcome::Refused`]: never its text, which names collections and positions.
pub fn edit_error_code(e: &crate::document::edit::EditError) -> Code {
    use crate::document::edit::EditError as E;
    Code::new(match e {
        E::NoActiveGesture => "NoActiveGesture",
        E::InvalidId(_) => "InvalidId",
        E::DuplicateId(_) => "DuplicateId",
        E::MissingId(_) => "MissingId",
        E::IdMismatch(_) => "IdMismatch",
        E::InvalidPosition { .. } => "InvalidPosition",
        E::InvalidReference(_) => "InvalidReference",
        E::InvalidShapeCounter => "InvalidShapeCounter",
        E::FollowUp(_) => "FollowUp",
        E::Nesting(_) => "Nesting",
        E::Sheets(_) => "Sheets",
        E::TooManyCurvePoints => "TooManyCurvePoints",
    })
}

/// The class of the graphics renderer, never its full name (which can name the computer's model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Renderer {
    /// A hardware GPU.
    Gpu,
    /// A software rasterizer (llvmpipe, SwiftShader, Microsoft Basic Render).
    Software,
    #[default]
    Unknown,
}

impl Renderer {
    /// The class of a renderer string as the driver gives it; the string itself is not kept.
    pub fn classify(name: &str) -> Renderer {
        let n = name.to_ascii_lowercase();
        if n.is_empty() {
            Renderer::Unknown
        } else if [
            "llvmpipe",
            "softpipe",
            "swiftshader",
            "software",
            "basic render",
        ]
        .iter()
        .any(|s| n.contains(s))
        {
            Renderer::Software
        } else {
            Renderer::Gpu
        }
    }
}

/// The first line of a session: what it ran on. The date has no time of day.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub schema: u32,
    /// A random number drawn when the session starts. A session that runs past midnight goes on in the next day's file
    /// under a header with the same `run`, so a reader joins the parts ([`wire::join_runs`]). Not derived from the computer. Below 2^53 ([`MAX_RUN`]), so a
    /// spreadsheet or script reading the JSON keeps it exact.
    pub run: u64,
    pub date: Day,
    pub version: Code,
    pub os: Code,
    pub arch: Code,
    pub renderer: Renderer,
    pub language: Code,
    pub units: Code,
    /// The display scale in percent (100 is 1:1).
    pub scale_pct: u16,
}

impl Session {
    /// A header for this build on this platform: version, OS and architecture filled in, the rest as given.
    pub fn this_build(
        run: u64,
        date: Day,
        renderer: Renderer,
        language: Code,
        units: Code,
        scale_pct: u16,
    ) -> Self {
        Session {
            schema: SCHEMA,
            run,
            date,
            version: Code::new(env!("CARGO_PKG_VERSION")),
            os: Code::new(std::env::consts::OS),
            arch: Code::new(std::env::consts::ARCH),
            renderer,
            language,
            units,
            scale_pct,
        }
    }
}

#[cfg(test)]
mod tests;
