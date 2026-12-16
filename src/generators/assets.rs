//! The fonts a generator may set text in (Ext 5f). Generators never look for fonts themselves: they ask [`Assets`] by the name
//! a text records (`TextSpec::font`), so the same project regenerates the same way in the app and headless. [`Fonts`] is the
//! process's store: the built-in single-line fonts always, and the outline fonts the app registered ([`register_font`]) from
//! the ones it loaded for the Text tool. A font nobody registered is missing, and a text that needs it keeps its letters.
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

/// A font's data.
#[derive(Clone, Debug, PartialEq)]
pub enum FontData {
    /// An outline font: its file and the face in it.
    Outline { bytes: Arc<[u8]>, index: u32 },
    /// A built-in single-line font, by id (`linetext::fonts`).
    Line(&'static str),
}

/// Where generators get fonts from.
pub trait Assets: Sync {
    /// The font a text names (`TextSpec::font`), if there is one.
    fn font(&self, label: &str) -> Option<FontData>;
}

fn registered() -> &'static RwLock<HashMap<String, FontData>> {
    static FONTS: OnceLock<RwLock<HashMap<String, FontData>>> = OnceLock::new();
    FONTS.get_or_init(Default::default)
}

/// Makes the outline font `label` (as the Text tool lists it) available to generators. A later registration of the same
/// name replaces the earlier one.
pub fn register_font(label: &str, bytes: Arc<[u8]>, index: u32) {
    if let Ok(mut m) = registered().write() {
        m.insert(label.to_string(), FontData::Outline { bytes, index });
    }
}

/// The process's fonts: the built-in single-line fonts, then the registered outline fonts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fonts;

impl Assets for Fonts {
    fn font(&self, label: &str) -> Option<FontData> {
        if let Some((id, _)) = crate::linetext::fonts()
            .into_iter()
            .find(|(id, l)| *l == label || *id == label)
        {
            return Some(FontData::Line(id));
        }
        registered().read().ok()?.get(label).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_fonts_are_always_there_and_outline_fonts_once_registered() {
        let (id, label) = crate::linetext::fonts()[0];
        assert_eq!(Fonts.font(label), Some(FontData::Line(id)));
        assert_eq!(Fonts.font("No Such Font 5f"), None);
        let bytes: Arc<[u8]> = Arc::from(&b"not really a font"[..]);
        register_font("Registered In 5f", bytes.clone(), 2);
        assert_eq!(
            Fonts.font("Registered In 5f"),
            Some(FontData::Outline { bytes, index: 2 })
        );
    }
}
