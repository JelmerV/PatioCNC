//! The diagnostics bundle a person saves and sends by hand: one zip with a [`Manifest`], the journal's day files and the
//! crash reports. This module lays it out; the GUI reads the files and writes the result where the person chose.

use super::{Code, Day, MAX_RUN, SCHEMA};
use serde::{Deserialize, Serialize};
use std::io::Write;

/// The manifest's `app`: the file is a PatioCNC usage bundle.
pub const APP: Code = Code::new("patiocnc-usage");
/// The bundle's extension.
pub const EXTENSION: &str = "zip";
/// The manifest's name in the zip.
pub const MANIFEST: &str = "manifest.json";
/// The folder of the day files in the zip.
pub const JOURNAL_DIR: &str = "journal/";
/// The folder of the crash reports in the zip.
pub const CRASH_DIR: &str = "crash/";

/// What a bundle is and where it comes from: this build and the install, never the computer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub app: Code,
    pub schema: u32,
    pub version: Code,
    pub os: Code,
    pub arch: Code,
    /// The random id of the install ([`install_id`]), so several bundles from one install can be joined.
    pub install: u64,
    /// The day the bundle was saved.
    pub saved: Day,
}

impl Manifest {
    pub fn this_build(install: u64, saved: Day) -> Manifest {
        Manifest {
            app: APP,
            schema: SCHEMA,
            version: Code::new(env!("CARGO_PKG_VERSION")),
            os: Code::new(std::env::consts::OS),
            arch: Code::new(std::env::consts::ARCH),
            install,
            saved,
        }
    }
}

/// Why a bundle could not be written or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BundleError {
    /// The zip could not be written, or what was read is not a zip.
    Zip,
    /// The zip has no manifest, or one that is not a usage bundle's.
    NotABundle,
    /// An entry, or the whole, is larger than a bundle the app writes can be ([`MAX_READ`]).
    TooBig,
    /// A usage bundle of a newer schema whose manifest this build cannot read: the schema it names.
    Newer(u32),
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BundleError::Zip => f.write_str("not a readable zip"),
            BundleError::NotABundle => f.write_str("not a PatioCNC usage bundle"),
            BundleError::TooBig => f.write_str("larger than a usage bundle can be"),
            BundleError::Newer(schema) => {
                write!(f, "a usage bundle of a newer PatioCNC (schema {schema})")
            }
        }
    }
}

impl std::error::Error for BundleError {}

/// The zip of a bundle: the manifest, each day file as `journal/YYYY-MM-DD.jsonl`, and each crash report under `crash/`
/// with its own name. A crash report whose name is not a code (it was not written by the app) is left out.
pub fn write(
    manifest: &Manifest,
    journal: &[(Day, &[u8])],
    crashes: &[(&str, &[u8])],
) -> Result<Vec<u8>, BundleError> {
    let z = |_| BundleError::Zip;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let mut name = [0u8; 64];
    w.start_file(MANIFEST, opts).map_err(z)?;
    serde_json::to_writer_pretty(&mut w, manifest).map_err(|_| BundleError::Zip)?;
    for (day, bytes) in journal {
        let n = fill(&mut name, format_args!("{JOURNAL_DIR}{}", day.file_name()));
        w.start_file(as_str(&name[..n]), opts).map_err(z)?;
        w.write_all(bytes).map_err(|_| BundleError::Zip)?;
    }
    for (file, bytes) in crashes {
        if !Code::is_valid(file) || file.contains('/') {
            continue;
        }
        let n = fill(&mut name, format_args!("{CRASH_DIR}{file}"));
        w.start_file(as_str(&name[..n]), opts).map_err(z)?;
        w.write_all(bytes).map_err(|_| BundleError::Zip)?;
    }
    Ok(w.finish().map_err(z)?.into_inner())
}

/// Formats `args` into `buf` (cut at its end) and returns the length.
fn fill(buf: &mut [u8], args: std::fmt::Arguments) -> usize {
    let mut c = std::io::Cursor::new(&mut buf[..]);
    let _ = c.write_fmt(args);
    c.position() as usize
}

fn as_str(b: &[u8]) -> &str {
    std::str::from_utf8(b).unwrap_or("?")
}

/// An install id from 64 random bits: kept below 2^53, so a spreadsheet keeps it exact, and never 0 (which reads as
/// "no id").
pub fn install_id(random: u64) -> u64 {
    (random & MAX_RUN).max(1)
}

/// The install id kept in `usage/install-id`: a hexadecimal number on one line. `None` for anything else.
pub fn parse_install_id(text: &str) -> Option<u64> {
    let t = text.trim();
    if t.is_empty() || t.len() > 16 {
        return None;
    }
    u64::from_str_radix(t, 16)
        .ok()
        .filter(|n| *n != 0 && *n <= MAX_RUN)
}

/// The most a received bundle may unpack to: the journal's limit, with room for the crash reports and a day written past it.
pub const MAX_READ: u64 = 2 * super::journal::MAX_BYTES;

/// What a bundle holds, as [`read`] found it.
#[derive(Clone, Debug, PartialEq)]
pub struct Contents {
    pub manifest: Manifest,
    /// The day files, oldest first.
    pub journal: Vec<(Day, Vec<u8>)>,
    /// The crash reports' text, in the zip's order (their names are only times).
    pub crashes: Vec<Vec<u8>>,
    /// Entries that are neither: left alone.
    pub other: usize,
}

/// Reads a bundle (a person's file, so nothing in it is trusted): a manifest of a usage bundle is required, and no more
/// than [`MAX_READ`] is unpacked. A day file whose name is not a day counts as `other`.
pub fn read(bytes: &[u8]) -> Result<Contents, BundleError> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| BundleError::Zip)?;
    let mut left = MAX_READ;
    let mut manifest = None;
    let mut journal = Vec::new();
    let mut crashes = Vec::new();
    let mut other = 0;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|_| BundleError::Zip)?;
        enum Kind {
            Manifest,
            Day(Day),
            Crash,
        }
        let kind = {
            let name = f.name().map_err(|_| BundleError::Zip)?;
            let name: &str = &name;
            if name == MANIFEST {
                Some(Kind::Manifest)
            } else if let Some(d) = name
                .strip_prefix(JOURNAL_DIR)
                .and_then(Day::parse_file_name)
            {
                Some(Kind::Day(d))
            } else if name.starts_with(CRASH_DIR) && name.len() > CRASH_DIR.len() {
                Some(Kind::Crash)
            } else {
                None
            }
        };
        let Some(kind) = kind else {
            other += 1;
            continue;
        };
        if f.size() > left {
            return Err(BundleError::TooBig);
        }
        // the declared size is the writer's word: nothing is reserved on it, the buffer grows with what is read
        let mut buf = Vec::new();
        // the size in the zip's directory is the writer's word: read no more than what is left either way
        (&mut f)
            .take(left + 1)
            .read_to_end(&mut buf)
            .map_err(|_| BundleError::Zip)?;
        if buf.len() as u64 > left {
            return Err(BundleError::TooBig);
        }
        left -= buf.len() as u64;
        match kind {
            Kind::Manifest => {
                let m: Manifest = serde_json::from_slice(&buf).map_err(|_| newer_or_not(&buf))?;
                if m.app != APP {
                    return Err(BundleError::NotABundle);
                }
                manifest = Some(m);
            }
            Kind::Day(d) => journal.push((d, buf)),
            Kind::Crash => crashes.push(buf),
        }
    }
    journal.sort_by_key(|(d, _)| *d);
    Ok(Contents {
        manifest: manifest.ok_or(BundleError::NotABundle)?,
        journal,
        crashes,
        other,
    })
}

/// Why a manifest did not read: a newer bundle may change its shape, so its app and schema are probed first.
fn newer_or_not(buf: &[u8]) -> BundleError {
    let v: serde_json::Value = match serde_json::from_slice(buf) {
        Ok(v) => v,
        Err(_) => return BundleError::NotABundle,
    };
    let schema = v.get("schema").and_then(serde_json::Value::as_u64);
    match (v.get("app").and_then(serde_json::Value::as_str), schema) {
        (Some(app), Some(schema)) if app == APP.as_str() && schema > u64::from(SCHEMA) => {
            BundleError::Newer(u32::try_from(schema).unwrap_or(u32::MAX))
        }
        _ => BundleError::NotABundle,
    }
}
