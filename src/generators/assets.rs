//! The fonts a generator may set text in (Ext 5f). Generators never look for fonts themselves: they ask [`Assets`] by the name
//! a text records (`TextSpec::font`), so the same project regenerates the same way in the app and headless. [`Fonts`] is the
//! process's store: the built-in single-line fonts always, and the outline fonts the app registered ([`register_font`]) from
//! the ones it loaded for the Text tool. The Inter faces the program ships with are always there too, and a text set in one
//! gets that face in the app as headless: they are asked before the computer's fonts. A font nobody registered is missing,
//! and a text that needs it keeps its letters. A lookup is cheap enough for every frame of a drag: a font's bytes are
//! shared, never copied, and a name the resolver did not find is remembered, so the computer's fonts are searched once.
use std::collections::{HashMap, HashSet};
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

/// Where fonts nobody registered are looked for by name (the app's system fonts): set once, by the app at start.
pub type FontResolver = fn(&str) -> Option<(Arc<[u8]>, u32)>;

fn resolver() -> &'static OnceLock<FontResolver> {
    static RESOLVER: OnceLock<FontResolver> = OnceLock::new();
    &RESOLVER
}

/// The names the resolver did not find: it is not asked for them again.
fn missed() -> &'static RwLock<HashSet<String>> {
    static MISSED: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
    MISSED.get_or_init(Default::default)
}

/// Lets generators find outline fonts by name with `f` (the app's system fonts), when nobody registered them; a font found
/// is kept for the rest of the run, and so is a name it did not find. The first call wins.
pub fn set_font_resolver(f: FontResolver) {
    if resolver().set(f).is_ok() {
        if let Ok(mut m) = missed().write() {
            m.clear();
        }
    }
}

/// Makes the outline font `label` (as the Text tool lists it) available to generators. A later registration of the same
/// name replaces the earlier one.
pub fn register_font(label: &str, bytes: Arc<[u8]>, index: u32) {
    if let Ok(mut m) = registered().write() {
        m.insert(label.to_string(), FontData::Outline { bytes, index });
    }
    if let Ok(mut m) = missed().write() {
        m.remove(label);
    }
}

/// The outline fonts the program ships with, by the names the Text tool lists them under.
const BUNDLED: &[(&str, &[u8])] = &[
    (
        "Inter",
        include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    ),
    (
        "Inter Medium",
        include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    ),
    (
        "Inter SemiBold",
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    ),
];

/// The font the program ships with under the name `label` (file and face), if it is one: the Text tool sets a text of
/// that name in it too, so the text is set the same when it follows. Its bytes are shared from the first lookup on.
pub fn bundled_font(label: &str) -> Option<(Arc<[u8]>, u32)> {
    static SHARED: OnceLock<Vec<Arc<[u8]>>> = OnceLock::new();
    let at = BUNDLED.iter().position(|(name, _)| *name == label)?;
    let shared = SHARED.get_or_init(|| BUNDLED.iter().map(|(_, b)| Arc::from(*b)).collect());
    Some((shared.get(at)?.clone(), 0))
}

/// The process's fonts: the built-in single-line fonts, then the bundled Inter, the registered outline fonts and those the
/// app's resolver finds.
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
        if let Some((bytes, index)) = bundled_font(label) {
            return Some(FontData::Outline { bytes, index });
        }
        if let Some(f) = registered().read().ok()?.get(label) {
            return Some(f.clone());
        }
        let find = resolver().get()?;
        if missed().read().ok()?.contains(label) {
            return None;
        }
        match find(label) {
            Some((bytes, index)) => {
                register_font(label, bytes.clone(), index);
                Some(FontData::Outline { bytes, index })
            }
            None => {
                if let Ok(mut m) = missed().write() {
                    m.insert(label.to_string());
                }
                None
            }
        }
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

    #[test]
    fn a_bundled_font_is_shared_and_never_asked_of_the_resolver_and_a_miss_is_asked_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        // the only resolver of the unit tests: it finds nothing, and counts what this test asks
        set_font_resolver(|label| {
            if label == "Inter" || label == "Missing In 6b" {
                ASKED.fetch_add(1, Ordering::SeqCst);
            }
            None
        });
        let (Some(FontData::Outline { bytes: a, .. }), Some(FontData::Outline { bytes: b, .. })) =
            (Fonts.font("Inter"), Fonts.font("Inter"))
        else {
            panic!("Inter is bundled");
        };
        assert!(Arc::ptr_eq(&a, &b), "the same bytes, not a copy");
        assert_eq!(ASKED.load(Ordering::SeqCst), 0, "bundled comes first");
        assert_eq!(Fonts.font("Missing In 6b"), None);
        assert_eq!(Fonts.font("Missing In 6b"), None);
        assert_eq!(ASKED.load(Ordering::SeqCst), 1, "a miss is remembered");
        // registered after all: found from then on
        let bytes: Arc<[u8]> = Arc::from(&b"late"[..]);
        register_font("Missing In 6b", bytes.clone(), 0);
        assert_eq!(
            Fonts.font("Missing In 6b"),
            Some(FontData::Outline { bytes, index: 0 })
        );
    }
}
