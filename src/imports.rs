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
pub struct Importer {
    pub id: &'static str,
    pub kind: Kind,
    pub extensions: &'static [&'static str],
    pub filter: Option<&'static str>,
    pub probe: Option<fn(&[u8]) -> bool>,
    pub decode: fn(Vec<u8>) -> Result<Artifact, String>,
}

pub static FORMATS: &[Importer] = &[
    Importer {
        id: "svg",
        kind: Kind::Drawing,
        extensions: &["svg", "svgz"],
        filter: Some(n_("SVG drawing")),
        probe: None,
        decode: |b| crate::svg::import(&b).map(Artifact::Drawing),
    },
    Importer {
        id: "dxf",
        kind: Kind::Drawing,
        extensions: &["dxf"],
        filter: Some(n_("DXF drawing")),
        probe: None,
        decode: |b| crate::dxf::import(&b).map(Artifact::Drawing),
    },
    Importer {
        id: "bitmap",
        kind: Kind::Bitmap,
        extensions: &["png", "jpg", "jpeg", "bmp"],
        filter: None,
        probe: None,
        decode: |bytes| {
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
        decode: |b| Mesh::parse(&b).map(|mesh| Artifact::Model { mesh, y_up: false }),
    },
    Importer {
        id: "obj",
        kind: Kind::Model,
        extensions: &["obj"],
        filter: None,
        probe: None,
        decode: |b| Mesh::parse(&b).map(|mesh| Artifact::Model { mesh, y_up: true }),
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
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let f = formats
        .iter()
        .find(|f| matches_path(f, path) && f.probe.is_none_or(|probe| probe(&bytes)))
        .ok_or_else(unsupported)?;
    (f.decode)(bytes)
}
fn unsupported() -> String {
    tr("Unsupported file format.").into()
}
fn too_large() -> String {
    tr("The file exceeds the 128 MiB import limit.").into()
}

pub fn load(path: &str, expected: Kind) -> Result<Artifact, String> {
    if kind(path) != Some(expected) {
        return Err(unsupported());
    }
    decode(FORMATS, path, read(path)?)
}

pub fn read(path: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().is_ok_and(|m| m.len() > MAX_BYTES as u64) {
        return Err(too_large());
    }
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

pub mod passes;
#[cfg(test)]
mod tests;
