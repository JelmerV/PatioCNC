//! Built-in file inputs. Catalogue order is priority, including ties between probes.
//! Drawing bounds and warnings live on Imported, model extents on Mesh::size.
use crate::{
    i18n::{n_, tr, tr_f},
    relief::Mesh,
    svg::Imported,
};
use std::io::Read;

pub const MAX_BYTES: usize = 128 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Drawing,
    Bitmap,
    Model,
}

pub enum Artifact {
    Drawing(Imported),
    Bitmap { bytes: Vec<u8>, pixels: (u32, u32) },
    Model { mesh: Mesh, y_up: bool },
}
/// Choices that change how a file is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Keep a drawing's curves as native contours instead of polylines (CV2b/CV2c). On by default since CV4b's accuracy
    /// and regression review and Clean up joining curves (the maintainer's decisions of 19 and 21 December 2026); the
    /// app's Preferences can turn it off, and `false` reads a file exactly as before the curve-keeping import.
    pub keep_curves: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { keep_curves: true }
    }
}

pub struct Importer {
    pub id: &'static str,
    pub kind: Kind,
    pub extensions: &'static [&'static str],
    pub filter: Option<&'static str>,
    pub probe: Option<fn(&[u8]) -> bool>,
    pub decode: fn(Vec<u8>, &Options) -> Result<Artifact, String>,
}

pub static FORMATS: &[Importer] = &[
    Importer {
        id: "svg",
        kind: Kind::Drawing,
        extensions: &["svg", "svgz"],
        filter: Some(n_("SVG drawing")),
        probe: None,
        decode: |b, o| crate::svg::import_with(&gunzip(b)?, o.keep_curves).map(Artifact::Drawing),
    },
    Importer {
        id: "dxf",
        kind: Kind::Drawing,
        extensions: &["dxf"],
        filter: Some(n_("DXF drawing")),
        probe: None,
        decode: |b, o| crate::dxf::import_with(&b, o.keep_curves).map(Artifact::Drawing),
    },
    Importer {
        id: "pdf",
        kind: Kind::Drawing,
        extensions: &["pdf"],
        filter: Some(n_("PDF drawing")),
        probe: None,
        decode: |b, _| pdf::import(b).map(Artifact::Drawing),
    },
    Importer {
        id: "bitmap",
        kind: Kind::Bitmap,
        extensions: &["png", "jpg", "jpeg", "bmp"],
        filter: None,
        probe: None,
        decode: |bytes, _| {
            let pixels = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format()
                .map_err(|e| e.to_string())?
                .into_dimensions()
                .map_err(|e| tr_f("Could not read the picture: {e}", &[("e", &e)]))?;
            Ok(Artifact::Bitmap { bytes, pixels })
        },
    },
    Importer {
        id: "stl",
        kind: Kind::Model,
        extensions: &["stl"],
        filter: None,
        probe: None,
        decode: |b, _| Mesh::parse(&b).map(|mesh| Artifact::Model { mesh, y_up: false }),
    },
    Importer {
        id: "obj",
        kind: Kind::Model,
        extensions: &["obj"],
        filter: None,
        probe: None,
        decode: |b, _| Mesh::parse(&b).map(|mesh| Artifact::Model { mesh, y_up: true }),
    },
];

pub fn drawing(a: Artifact) -> Result<Imported, String> {
    match a {
        Artifact::Drawing(d) => Ok(d),
        _ => Err(unsupported()),
    }
}

fn matches_path(f: &Importer, path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| f.extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}
pub fn kind(path: &str) -> Option<Kind> {
    FORMATS
        .iter()
        .find(|f| matches_path(f, path))
        .map(|f| f.kind)
}

pub fn extensions(formats: &[Importer], kind: Kind) -> Vec<&'static str> {
    let mut result = Vec::new();
    for f in formats.iter().filter(|f| f.kind == kind) {
        for &ext in f.extensions {
            if !result.contains(&ext) {
                result.push(ext);
            }
        }
    }
    result
}

pub fn decode(formats: &[Importer], path: &str, bytes: Vec<u8>) -> Result<Artifact, String> {
    decode_with(formats, path, bytes, &Options::default())
}

/// [`decode`] with `options`.
pub fn decode_with(
    formats: &[Importer],
    path: &str,
    bytes: Vec<u8>,
    options: &Options,
) -> Result<Artifact, String> {
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let f = formats
        .iter()
        .find(|f| matches_path(f, path) && f.probe.is_none_or(|probe| probe(&bytes)))
        .ok_or_else(unsupported)?;
    (f.decode)(bytes, options)
}

/// Decode a file the caller expects to be of `kind`. A suffix of another kind is refused. A file whose suffix no entry
/// claims (the dialogs' "All files" choice, scripted imports) goes to the first entry of `kind` whose probe accepts it,
/// as before the catalogue: SVG for drawings, the image decoder's own guess for pictures, STL's reader (which also
/// reads OBJ) for models.
pub fn decode_as(
    formats: &[Importer],
    kind: Kind,
    path: &str,
    bytes: Vec<u8>,
) -> Result<Artifact, String> {
    decode_as_with(formats, kind, path, bytes, &Options::default())
}

/// [`decode_as`] with `options`.
pub fn decode_as_with(
    formats: &[Importer],
    kind: Kind,
    path: &str,
    bytes: Vec<u8>,
    options: &Options,
) -> Result<Artifact, String> {
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let claimed = formats.iter().any(|f| matches_path(f, path));
    let f = formats
        .iter()
        .filter(|f| f.kind == kind && (!claimed || matches_path(f, path)))
        .find(|f| f.probe.is_none_or(|probe| probe(&bytes)))
        .ok_or_else(unsupported)?;
    (f.decode)(bytes, options)
}
fn unsupported() -> String {
    tr("Unsupported file format.").into()
}
fn too_large() -> String {
    tr("The file exceeds the 128 MiB import limit.").into()
}

/// Read and decode `path` as `expected`; see [`decode_as`] for files with an unknown suffix.
pub fn load(path: &str, expected: Kind) -> Result<Artifact, String> {
    load_with(path, expected, &Options::default())
}

/// [`load`] with `options`.
pub fn load_with(path: &str, expected: Kind, options: &Options) -> Result<Artifact, String> {
    if kind(path).is_some_and(|k| k != expected) {
        return Err(unsupported());
    }
    decode_as_with(FORMATS, expected, path, read(path)?, options)
}

pub fn read(path: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_or(0, |m| m.len());
    if len > MAX_BYTES as u64 {
        return Err(too_large());
    }
    // The reported length only sizes the buffer: a file that grows meanwhile stops one byte past the limit.
    let mut bytes = Vec::with_capacity(len as usize + 1);
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

pub mod passes;
mod pdf;

/// Unzip gzip-compressed SVG (`.svgz`, or any SVG that starts with the gzip header) under the same limit as a plain
/// file: usvg would otherwise unzip it with no bound. Other bytes pass through.
fn gunzip(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes);
    }
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(4).min(MAX_BYTES + 1));
    flate2::read::GzDecoder::new(bytes.as_slice())
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > MAX_BYTES {
        return Err(too_large());
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
