//! The interface's styling system: one [`Theme`] (light or dark, the colour choice, the desktop's accent and font size), the
//! colour tokens derived from it (`tokens.rs`), the fonts (`fonts.rs`), the viewport's functional colours (`viewport.rs`) and
//! [`apply_style`] (`style.rs`), which hands all of it to egui once. Widgets ask the theme or egui's `Visuals` for a role, never
//! for a literal colour (`crate::lints::colour` keeps it so).
//!
//! By default the interface wears the PatioCNC palette and the bundled Inter and IBM Plex Mono (decisions D6, D7). Preferences →
//! Appearance gives back the desktop's look: *Colours: Desktop* (the desktop's accent on grey surfaces) and *Use desktop fonts*.
//! The desktop's dark/light preference, accent colour and UI font size are read from GNOME's settings (gsettings), the
//! freedesktop portal and fontconfig; everywhere else, or when a setting can't be read, sensible defaults are used.
use eframe::egui::Color32;

pub mod components;
mod fonts;
mod mark;
mod style;
mod tokens;
mod viewport;

pub use fonts::apply_fonts;
pub use mark::{mark, mark_ink, mark_width, paint_mark};
#[cfg(test)]
pub use style::DEFAULT_FONT_SIZE;
pub use style::{
    apply_style, button, font, font_size, icon, radius, space, stroke, text_scale, tokens,
    type_scale, CONTROL_HEIGHT,
};
pub use tokens::{best_ink, ink_on, palette, status, Colours, Tokens};
#[cfg(test)]
pub use tokens::{contrast, TEXT_CONTRAST};
pub use viewport::op_color;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub dark: bool,
    /// The desktop's accent colour; the interface uses it only with [`Colours::Desktop`] (see [`Theme::accent`]).
    pub desktop_accent: Color32,
    /// UI font size in logical pixels.
    pub size: f32,
    /// Where the accent and the surfaces come from.
    pub colours: Colours,
}

impl Theme {
    /// Every colour role of the interface for this theme.
    pub fn tokens(&self) -> Tokens {
        Tokens::new(self.dark, self.colours, self.desktop_accent)
    }
    /// The accent: Petrol (light) or Jade (dark), or the desktop's with *Colours: Desktop*.
    pub fn accent(&self) -> Color32 {
        self.tokens().accent
    }
    /// The header bar, the status bar and the side panels.
    pub fn header(&self) -> Color32 {
        self.tokens().surface_panel
    }
    /// The drawing view and text fields.
    pub fn view(&self) -> Color32 {
        self.tokens().surface_sunken
    }
    /// Dialogs, menus and popovers.
    pub fn popover(&self) -> Color32 {
        self.tokens().surface_raised
    }
    pub fn text(&self) -> Color32 {
        self.tokens().text_primary
    }
}

#[cfg(not(test))]
pub(super) fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout)
        .trim()
        .trim_matches('\'')
        .to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Tests never ask the desktop: they get the defaults, as on a computer without GNOME, so they look the same on every PC and on CI,
/// and nothing is written to the real home folder (GLib's `gsettings` and `gdbus` create `~/.cache` there).
#[cfg(test)]
pub(super) fn run(_cmd: &str, _args: &[&str]) -> Option<String> {
    None
}

pub(super) fn gsetting(key: &str) -> Option<String> {
    run("gsettings", &["get", "org.gnome.desktop.interface", key])
}

fn gsetting_in(schema: &str, key: &str) -> Option<String> {
    run("gsettings", &["get", schema, key])
}

/// The desktop's dark/light choice. GNOME sets `color-scheme`; other desktops (Cinnamon, Xfce, KDE ...) often leave it at "default", which
/// means "no preference", not light: then the freedesktop settings portal, and last the name of the GTK theme (`Mint-Y-Dark-Aqua`), say.
fn desktop_dark() -> bool {
    let scheme = gsetting("color-scheme");
    if let Some(d) = decide(scheme.as_deref(), None, &[]) {
        return d;
    }
    let portal = run(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ],
    );
    let themes: Vec<String> = [
        ("org.cinnamon.desktop.interface", "gtk-theme"),
        ("org.gnome.desktop.interface", "gtk-theme"),
    ]
    .iter()
    .filter_map(|(s, k)| gsetting_in(s, k))
    .collect();
    match decide(scheme.as_deref(), portal.as_deref(), &themes) {
        Some(d) => d,
        // nothing readable at all (no gsettings): dark, as before; a desktop that answered but has no preference: light
        None => scheme.is_none() && portal.is_none() && themes.is_empty(),
    }
}

/// Dark (true), light (false) or no answer, from the `color-scheme` setting, the portal's reply (`(<<uint32 1>>,)`: 1 dark, 2 light,
/// 0 no preference) and the GTK theme names, in that order.
fn decide(scheme: Option<&str>, portal: Option<&str>, themes: &[String]) -> Option<bool> {
    if let Some(s) = scheme {
        if s.contains("dark") {
            return Some(true);
        }
        if s.contains("light") {
            return Some(false);
        }
    }
    if let Some(p) = portal {
        if let Some(i) = p.find("uint32 ") {
            match p[i + 7..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .as_str()
            {
                "1" => return Some(true),
                "2" => return Some(false),
                _ => {}
            }
        }
    }
    themes.first().map(|t| t.to_lowercase().contains("dark"))
}

/// "Cantarell 11" -> ("Cantarell", 11.0)
pub(super) fn parse_font(s: &str) -> (String, f32) {
    let mut parts: Vec<&str> = s.split_whitespace().collect();
    let size = parts.last().and_then(|p| p.parse::<f32>().ok());
    if size.is_some() {
        parts.pop();
    }
    (parts.join(" "), size.unwrap_or(11.0))
}

/// Desktop appearance settings read from the OS (`gsettings` / portal). Reading this runs
/// subprocesses and therefore belongs off the UI thread (once at startup, then on a `Job` from the
/// idle tick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desktop {
    pub dark: bool,
    pub accent: Color32,
    /// UI font size in logical pixels.
    pub size: f32,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            dark: true,
            accent: Color32::from_rgb(0x35, 0x84, 0xe4),
            size: 11.0 * 96.0 / 72.0,
        }
    }
}

/// Reads the desktop's dark/light preference, accent colour and UI font size from GNOME/portal.
/// Runs external processes on Linux; call once at startup and thereafter on a background `Job`.
pub fn read_desktop() -> Desktop {
    let dark = desktop_dark();
    let accent = match gsetting("accent-color").as_deref().unwrap_or("blue") {
        "teal" => Color32::from_rgb(0x21, 0x90, 0xa4),
        "green" => Color32::from_rgb(0x3a, 0x94, 0x4a),
        "yellow" => Color32::from_rgb(0xc8, 0x88, 0x00),
        "orange" => Color32::from_rgb(0xed, 0x5b, 0x00),
        "red" => Color32::from_rgb(0xe6, 0x2d, 0x42),
        "pink" => Color32::from_rgb(0xd5, 0x61, 0x99),
        "purple" => Color32::from_rgb(0x91, 0x41, 0xac),
        "slate" => Color32::from_rgb(0x6f, 0x83, 0x96),
        _ => Color32::from_rgb(0x35, 0x84, 0xe4),
    };
    let (_, pt) = parse_font(&gsetting("font-name").unwrap_or_default());
    let scale = gsetting("text-scaling-factor")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(1.0);
    Desktop {
        dark,
        accent,
        size: pt * scale * 96.0 / 72.0,
    }
}

/// Pure theme calculation for the Preferences choices (theme "light", "dark" or "system", and the colour choice) given the last
/// read [`Desktop`] settings. Runs no subprocesses. `PATIOCNC_THEME=light|dark` overrides `mode`, `PATIOCNC_COLOURS=patiocnc|desktop`
/// the colour choice and `PATIOCNC_FONT_SIZE=px` the desktop's font size (for screenshots).
pub fn for_mode(mode: &str, colours: Colours, desktop: &Desktop) -> Theme {
    let colours = match std::env::var("PATIOCNC_COLOURS").ok().as_deref() {
        Some(c) => Colours::parse(Some(c)),
        None => colours,
    };
    let mut t = for_mode_with_override(
        mode,
        colours,
        desktop,
        std::env::var("PATIOCNC_THEME").ok().as_deref(),
    );
    if let Some(px) = std::env::var("PATIOCNC_FONT_SIZE")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    {
        t.size = px;
    }
    t
}

fn for_mode_with_override(
    mode: &str,
    colours: Colours,
    desktop: &Desktop,
    env_override: Option<&str>,
) -> Theme {
    let forced = env_override.or(match mode {
        "light" | "dark" => Some(mode),
        _ => None,
    });
    let dark = match forced {
        Some(s) => s.contains("dark"),
        None => desktop.dark,
    };
    Theme {
        dark,
        desktop_accent: desktop.accent,
        size: desktop.size,
        colours,
    }
}

/// The theme the desktop asks for (convenience wrapper).
#[allow(dead_code)]
pub fn detect() -> Theme {
    for_mode("system", Colours::Brand, &read_desktop())
}

/// The theme for the Preferences choice, reading the desktop synchronously (convenience wrapper).
#[allow(dead_code)]
pub fn detect_mode(mode: &str) -> Theme {
    for_mode(mode, Colours::Brand, &read_desktop())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desktop that leaves `color-scheme` at "default" (Cinnamon, Xfce ...) is asked next: the portal, then the GTK theme's name.
    #[test]
    fn the_desktops_dark_choice_is_found_where_it_is_kept() {
        let t = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // GNOME: color-scheme decides
        assert_eq!(
            decide(Some("prefer-dark"), None, &t(&["Adwaita"])),
            Some(true)
        );
        assert_eq!(
            decide(Some("prefer-light"), Some("(<<uint32 1>>,)"), &[]),
            Some(false)
        );
        // "default" says nothing: the portal (1 dark, 2 light, 0 none), then the theme name
        assert_eq!(
            decide(Some("default"), Some("(<<uint32 1>>,)"), &[]),
            Some(true)
        );
        assert_eq!(
            decide(
                Some("default"),
                Some("(<<uint32 2>>,)"),
                &t(&["Mint-Y-Dark"])
            ),
            Some(false)
        );
        assert_eq!(
            decide(
                Some("default"),
                Some("(<<uint32 0>>,)"),
                &t(&["Mint-Y-Dark-Aqua"])
            ),
            Some(true)
        );
        assert_eq!(
            decide(Some("default"), None, &t(&["Mint-Y-Aqua", "Adwaita-dark"])),
            Some(false)
        );
        assert_eq!(
            decide(Some("default"), None, &t(&["Yaru-DARK"])),
            Some(true)
        );
        // nothing to go on
        assert_eq!(decide(Some("default"), None, &[]), None);
        assert_eq!(decide(None, Some("garbage"), &[]), None);
    }

    fn fmo(mode: &str, d: &Desktop, env: Option<&str>) -> Theme {
        for_mode_with_override(mode, Colours::Desktop, d, env)
    }

    #[test]
    fn for_mode_applies_mode_and_keeps_desktop_accent_and_size() {
        let d_light = Desktop {
            dark: false,
            accent: Color32::from_rgb(0x21, 0x90, 0xa4),
            size: 16.0,
        };
        let d_dark = Desktop {
            dark: true,
            accent: Color32::from_rgb(0x3a, 0x94, 0x4a),
            size: 13.5,
        };
        assert!(!fmo("system", &d_light, None).dark);
        assert!(fmo("dark", &d_light, None).dark);
        assert_eq!(fmo("dark", &d_light, None).desktop_accent, d_light.accent);
        assert_eq!(fmo("dark", &d_light, None).size, 16.0);
        assert!(fmo("system", &d_dark, None).dark);
        assert!(!fmo("light", &d_dark, None).dark);
        assert_eq!(fmo("light", &d_dark, None).desktop_accent, d_dark.accent);
        assert!(fmo("light", &d_dark, Some("dark")).dark);
        assert!(!fmo("dark", &d_dark, Some("light")).dark);
    }

    /// The colour choice decides the accent: the desktop's with *Desktop*, Petrol or Jade with PatioCNC's palette.
    #[test]
    fn the_colour_choice_decides_the_accent() {
        let d = Desktop {
            dark: false,
            accent: Color32::from_rgb(0x21, 0x90, 0xa4),
            size: 14.0,
        };
        let brand = for_mode_with_override("light", Colours::Brand, &d, None);
        let desk = for_mode_with_override("light", Colours::Desktop, &d, None);
        assert_eq!(brand.accent(), tokens::palette::PETROL);
        assert_eq!(desk.accent(), d.accent);
        assert_eq!(
            for_mode_with_override("dark", Colours::Brand, &d, None).accent(),
            tokens::palette::JADE
        );
    }
}
