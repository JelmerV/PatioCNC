//! The interface's fonts (decision D7): Inter for the interface and IBM Plex Mono for G-code and coordinates, bundled with the
//! program (`assets/fonts/`, SIL Open Font License 1.1, licences beside them). *Use desktop fonts* (Preferences → Appearance)
//! puts the desktop's own UI and monospace fonts first instead. egui's fonts and Hack stay as the glyph fallback either way, so
//! a symbol the first font lacks still draws.
//!
//! Three named families exist in both cases, so text styles may use them whichever fonts are chosen: [`MEDIUM`] (buttons) and
//! [`SEMIBOLD`] (headings) are Inter Medium and Semibold, or the desktop's UI font when it is chosen (egui has no synthetic bold).
use super::{gsetting, parse_font, run};
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// The family of button labels: Inter Medium (or the desktop's UI font).
pub const MEDIUM: &str = "medium";
/// The family of headings and section titles: Inter Semibold (or the desktop's UI font).
pub const SEMIBOLD: &str = "semibold";

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const PLEX_MONO: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf");

/// egui's bundled fonts, with Hack added as the last choice for the text too: the arrows (\u{2192}), the inch mark and the
/// triangles are in Hack and in no other bundled font, so without it they come out as an empty box wherever the first font
/// lacks them. The named families are the plain proportional list here.
pub fn default_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    if let Some(p) = fonts.families.get_mut(&FontFamily::Proportional) {
        if !p.iter().any(|n| n == "Hack") {
            p.push("Hack".into());
        }
    }
    name_families(&mut fonts, None, None);
    fonts
}

/// The bundled fonts first: Inter Regular for the interface, IBM Plex Mono for monospace, Inter Medium and Semibold for the
/// named families; then the fallbacks of [`default_fonts`].
pub fn bundled_fonts() -> FontDefinitions {
    let mut fonts = default_fonts();
    for (name, bytes) in [
        ("inter-regular", INTER_REGULAR),
        ("inter-medium", INTER_MEDIUM),
        ("inter-semibold", INTER_SEMIBOLD),
        ("plex-mono", PLEX_MONO),
    ] {
        fonts.font_data.insert(
            name.into(),
            std::sync::Arc::new(FontData::from_static(bytes)),
        );
    }
    first_in(&mut fonts, FontFamily::Proportional, "inter-regular");
    first_in(&mut fonts, FontFamily::Monospace, "plex-mono");
    name_families(&mut fonts, Some("inter-medium"), Some("inter-semibold"));
    fonts
}

/// The desktop's UI and monospace fonts first (found with `fc-match`), then the fallbacks of [`default_fonts`]: the font set
/// before the rebrand.
fn desktop_fonts() -> FontDefinitions {
    let mut fonts = default_fonts();
    let (ui_name, _) = parse_font(&gsetting("font-name").unwrap_or_else(|| "Cantarell 11".into()));
    let (mono_name, _) =
        parse_font(&gsetting("monospace-font-name").unwrap_or_else(|| "Monospace 11".into()));
    if let Some(bytes) = load_font(&ui_name) {
        fonts.font_data.insert(
            "system-ui".into(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        first_in(&mut fonts, FontFamily::Proportional, "system-ui");
    }
    if let Some(bytes) = load_font(&mono_name) {
        fonts.font_data.insert(
            "system-mono".into(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        first_in(&mut fonts, FontFamily::Monospace, "system-mono");
    }
    name_families(&mut fonts, None, None);
    fonts
}

/// Sets the interface's fonts: the bundled ones, or the desktop's with `desktop`. `PATIOCNC_FONTS=desktop|bundled` overrides
/// the choice (for screenshots).
pub fn apply_fonts(ctx: &egui::Context, desktop: bool) {
    let desktop = match std::env::var("PATIOCNC_FONTS").ok().as_deref() {
        Some("desktop") => true,
        Some("bundled") => false,
        _ => desktop,
    };
    ctx.set_fonts(if desktop {
        desktop_fonts()
    } else {
        bundled_fonts()
    });
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(FONTS_SET), true));
}

const FONTS_SET: &str = "patiocnc.theme.fonts_set";

/// Installs the bundled fonts unless [`apply_fonts`] already ran on `ctx`: the style names the [`MEDIUM`] and [`SEMIBOLD`]
/// families, and egui panics on a family it does not have (a context a test made, which never called `apply_fonts`).
pub(super) fn ensure_fonts(ctx: &egui::Context) {
    if !ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::unique(FONTS_SET))
            .unwrap_or(false)
    }) {
        apply_fonts(ctx, false);
    }
}

fn load_font(name: &str) -> Option<Vec<u8>> {
    let file = run("fc-match", &["-f", "%{file}", name])?;
    std::fs::read(file).ok()
}

fn first_in(fonts: &mut FontDefinitions, family: FontFamily, name: &str) {
    let list = fonts.families.entry(family).or_default();
    list.retain(|n| n != name);
    list.insert(0, name.into());
}

/// (Re)defines [`MEDIUM`] and [`SEMIBOLD`]: the given font first (if any), then the whole proportional list as fallback.
fn name_families(fonts: &mut FontDefinitions, medium: Option<&str>, semibold: Option<&str>) {
    let base = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, first) in [(MEDIUM, medium), (SEMIBOLD, semibold)] {
        let mut list: Vec<String> = first.map(str::to_owned).into_iter().collect();
        list.extend(base.iter().filter(|n| Some(n.as_str()) != first).cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_with(fonts: FontDefinitions) -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        let _ = crate::headless::run_pass(&ctx, Default::default(), |_| {});
        ctx
    }

    /// The symbols the source writes with `\u{…}` escapes or as characters of U+2000 and up.
    fn symbols_in_the_source() -> Vec<(char, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().and_then(|x| x.to_str()) != Some("rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let file = p.file_name().unwrap().to_string_lossy().into_owned();
                let mut chars: Vec<char> = text.chars().filter(|c| (*c as u32) >= 0x2000).collect();
                for part in text.split("\\u{").skip(1) {
                    if let Some(h) = part.split('}').next() {
                        if let Some(c) = u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                            chars.push(c);
                        }
                    }
                }
                out.extend(
                    chars
                        .into_iter()
                        .filter(|c| (*c as u32) >= 0x2000)
                        .map(|c| (c, file.clone())),
                );
            }
        }
        out
    }

    /// Every symbol the windows and menus write (arrows, triangles, quotes, the inch mark ...) can be drawn from the bundled
    /// fonts alone, with egui's set and with PatioCNC's (Inter and IBM Plex Mono first), in every family the interface uses,
    /// so it shows on a desktop whose own font lacks it too (the right-click menu once showed an empty box for a triangle).
    #[test]
    fn every_symbol_in_the_interface_can_be_drawn() {
        let symbols = symbols_in_the_source();
        for (set, fonts) in [("egui", default_fonts()), ("bundled", bundled_fonts())] {
            let ctx = ctx_with(fonts);
            let mut missing = std::collections::BTreeSet::new();
            for family in [
                FontFamily::Proportional,
                FontFamily::Monospace,
                FontFamily::Name(MEDIUM.into()),
                FontFamily::Name(SEMIBOLD.into()),
            ] {
                let id = egui::FontId::new(14.0, family);
                for (c, file) in &symbols {
                    if !ctx.fonts_mut(|f| f.has_glyphs(&id, &c.to_string())) {
                        missing.insert((*c, file.clone()));
                    }
                }
            }
            assert!(
                missing.is_empty(),
                "{set}: symbols no font can draw: {missing:?}"
            );
        }
    }

    /// Every Italian string of the interface can be drawn with the bundled fonts (the accented letters, the typographic quotes).
    #[test]
    fn every_italian_string_has_glyphs_in_the_bundled_fonts() {
        let it: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("../../../locales/it.json")).unwrap();
        let ctx = ctx_with(bundled_fonts());
        let id = egui::FontId::proportional(14.0);
        let mut missing = std::collections::BTreeSet::new();
        for v in it.values() {
            for c in v.chars().filter(|c| !c.is_control()) {
                if !ctx.fonts_mut(|f| f.has_glyphs(&id, &c.to_string())) {
                    missing.insert(c);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "letters the bundled fonts lack: {missing:?}"
        );
    }

    /// Inter is the first proportional font and IBM Plex Mono the first monospace font of the bundled set, and the named
    /// families start with the weights they are named for.
    /// The licence of each bundled font goes with every build: its OFL text (with the copyright line) is in
    /// `THIRD-PARTY-LICENSES.txt`, which the packages ship, and in the `about.hbs` template that regenerates it.
    #[test]
    fn the_font_licences_are_in_the_notices() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let read = |p: &str| {
            std::fs::read_to_string(root.join(p))
                .unwrap_or_default()
                .replace('\r', "")
        };
        for notices in ["THIRD-PARTY-LICENSES.txt", "about.hbs"] {
            let text = read(notices);
            for ofl in [
                "assets/fonts/Inter-OFL.txt",
                "assets/fonts/IBMPlexMono-OFL.txt",
            ] {
                let licence = read(ofl);
                assert!(!licence.is_empty(), "{ofl} is missing");
                assert!(
                    text.contains(licence.trim_end()),
                    "{notices} lacks the text of {ofl}"
                );
            }
        }
    }

    #[test]
    fn the_bundled_fonts_come_first() {
        let f = bundled_fonts();
        let first = |fam: FontFamily| f.families[&fam][0].clone();
        assert_eq!(first(FontFamily::Proportional), "inter-regular");
        assert_eq!(first(FontFamily::Monospace), "plex-mono");
        assert_eq!(first(FontFamily::Name(MEDIUM.into())), "inter-medium");
        assert_eq!(first(FontFamily::Name(SEMIBOLD.into())), "inter-semibold");
        // the fallbacks stay: egui's own fonts and Hack
        assert!(f.families[&FontFamily::Proportional]
            .iter()
            .any(|n| n == "Hack"));
        // and the desktop set defines the named families too, so styles that use them never fail
        let d = default_fonts();
        assert!(d.families.contains_key(&FontFamily::Name(MEDIUM.into())));
        assert!(d.families.contains_key(&FontFamily::Name(SEMIBOLD.into())));
    }
}
