//! Shapes and sizes come from the theme (`theme/style.rs`), as colours do (`lints/colour.rs`). This test reads the GUI's code,
//! test modules left out, and fails on:
//! * an icon drawn at a size of its own: every `paint_icon(…)` outside `icons.rs` takes one of the tiers of
//!   `crate::theme::icon` (`LARGE`, `MEDIUM`, `SMALL`, `INLINE` or `for_button(…)`), never a number;
//! * a corner radius written as a number (2 px or more) in `rect_filled`, `rect_stroke`, `rect`, `CornerRadius::same` or
//!   `.corner_radius(…)`: the interface uses `crate::theme::radius::{S, M, L}`. Square corners (0) and the sub-pixel details of
//!   icon art (under 2 px) are numbers on purpose. The drawing and the 3D view, and pictures of real things, keep their own
//!   shapes: [`ALLOWED`] lists them with how many and why.
//! * a slider added on its own: egui paints the rail in the control fill, which cannot be seen on the panels, so every
//!   `Slider::new(…)` goes through `crate::theme::components::slider`.
//! * a text field without its boundary: buttons have no outline with the PatioCNC colours, so every `egui::TextEdit` goes through
//!   `crate::theme::components::field`, which gives inputs theirs.

/// The files that may hold corner radii as numbers: how many, and why.
const ALLOWED: &[(&str, usize, &str)] = &[
    (
        "canvas/render.rs",
        2,
        "handles on the drawing, sized to the sheet",
    ),
    ("canvas/overlays/clamps.rs", 2, "clamps on the drawing"),
    (
        "canvas/overlays/badges.rs",
        2,
        "operation badges on the drawing, round at their size",
    ),
    (
        "canvas/overlays/toolpath.rs",
        1,
        "the toolpath's updating badge on the drawing",
    ),
    (
        "canvas/tools/measure.rs",
        1,
        "the measuring tape's label on the drawing",
    ),
    ("canvas/draw.rs", 1, "a mark on the drawing"),
    ("view3d.rs", 7, "labels and markers in the 3D preview"),
    ("startpt.rs", 1, "a start point's label on the drawing"),
    (
        "cutcues.rs",
        1,
        "a cut direction cue's label on the drawing",
    ),
    ("model3d.rs", 1, "the height map preview's frame"),
    ("picrelief.rs", 1, "the wood a relief is previewed on"),
    (
        "icons.rs",
        1,
        "a rounded frame in the art of an icon, scaled with it",
    ),
    (
        "checkui.rs",
        1,
        "a warning marker's label plate in the 3D preview",
    ),
    ("trace.rs", 3, "the marks drawn over a picture being traced"),
    ("panels/flutecard.rs", 2, "a picture of a cutter in wood"),
    ("setup.rs", 1, "picture of a wooden ruler"),
    (
        "setup/spec_card.rs",
        1,
        "picture of the work area, drawn to scale",
    ),
];

/// The end (exclusive) of the parenthesized group starting at `open` (a '('), skipping strings.
fn close_of(b: &[u8], open: usize) -> usize {
    let mut depth = 0i32;
    let mut i = open;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    b.len()
}

/// The top-level arguments of the call whose '(' is at `open`.
fn args_of(s: &str, open: usize) -> Vec<&str> {
    let end = close_of(s.as_bytes(), open);
    let inner = &s[open + 1..end.saturating_sub(1).max(open + 1)];
    let b = inner.as_bytes();
    let (mut out, mut depth, mut start, mut in_str, mut i) =
        (Vec::new(), 0i32, 0usize, false, 0usize);
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(inner[start..i].trim());
                    start = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    let last = inner[start..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

/// The value of a plain number literal (`3`, `4.0`, `6.0_f32`), else `None`.
fn number(arg: &str) -> Option<f32> {
    arg.trim_end_matches("_f32").parse::<f32>().ok()
}

/// The 1-based line of byte `at`.
fn line_of(s: &str, at: usize) -> usize {
    s[..at].matches('\n').count() + 1
}

/// Every call of `name` (with its '(' included, e.g. `"rect_filled("`): the line and the arguments.
fn calls<'a>(s: &'a str, name: &str) -> Vec<(usize, Vec<&'a str>)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = s[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        // a whole name: `rect(` must not match `allocate_rect(` or a definition
        let before = s[..at].chars().next_back();
        let starts_word = name.starts_with('.')
            || name.contains("::")
            || !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if !starts_word || s[..at].trim_end().ends_with("fn") {
            continue;
        }
        out.push((line_of(s, at), args_of(s, at + name.len() - 1)));
    }
    out
}

/// The lines of icons drawn at a size that is not a tier of `crate::theme::icon`.
fn untiered_icons(s: &str) -> Vec<usize> {
    calls(s, "paint_icon(")
        .into_iter()
        .filter(|(_, a)| a.len() == 5 && !a[4].contains("icon::"))
        .map(|(l, _)| l)
        .collect()
}

/// The lines of corner radii written as numbers of 2 px or more.
fn literal_radii(s: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    for (name, pos) in [
        ("rect_filled(", 1),
        ("rect_stroke(", 1),
        (".rect(", 1),
        ("CornerRadius::same(", 0),
        (".corner_radius(", 0),
    ] {
        for (l, a) in calls(s, name) {
            if a.get(pos).and_then(|r| number(r)).is_some_and(|r| r >= 2.0) {
                lines.push(l);
            }
        }
    }
    lines.sort_unstable();
    lines
}

fn gui_sources() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let rel = p
                    .strip_prefix(&root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                if super::is_test_file(&root, &rel) {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                out.push((rel, crate::lints::colour::without_tests(&text)));
            }
        }
    }
    out
}

#[test]
fn icons_use_the_theme_tiers() {
    let mut bad = Vec::new();
    for (rel, text) in gui_sources() {
        if rel.starts_with("theme/") || rel == "icons.rs" || rel == "lints/style.rs" {
            continue;
        }
        let found = untiered_icons(&text);
        if !found.is_empty() {
            bad.push(format!(
                "{rel}: icons at a size of their own on lines {found:?} (test modules left out); \
                 use crate::theme::icon::{{LARGE, MEDIUM, SMALL, INLINE}} or icon::for_button(side)"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn sliders_use_the_component() {
    let mut bad = Vec::new();
    for (rel, text) in gui_sources() {
        if rel.starts_with("theme/") || rel == "lints/style.rs" {
            continue;
        }
        let (sliders, wrapped) = (
            text.matches("Slider::new(").count(),
            text.matches("components::slider(").count(),
        );
        if sliders > wrapped {
            bad.push(format!(
                "{rel}: {sliders} slider(s), {wrapped} through crate::theme::components::slider (test modules left out); \
                 a bare egui slider's rail cannot be seen on the panels"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn text_fields_have_their_boundary() {
    let mut bad = Vec::new();
    for (rel, text) in gui_sources() {
        if rel.starts_with("theme/") || rel == "lints/style.rs" {
            continue;
        }
        let fields = text.matches("TextEdit::singleline(").count()
            + text.matches("TextEdit::multiline(").count();
        let wrapped = text.matches("components::field(").count();
        if fields > wrapped {
            bad.push(format!(
                "{rel}: {fields} text field(s), {wrapped} through crate::theme::components::field (test modules left out); \
                 without it a field has no boundary"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn corner_radii_come_from_the_theme() {
    let mut bad = Vec::new();
    let mut seen = Vec::new();
    for (rel, text) in gui_sources() {
        if rel.starts_with("theme/") || rel == "lints/style.rs" {
            continue;
        }
        let found = literal_radii(&text);
        let allowed = ALLOWED.iter().find(|a| a.0 == rel);
        let max = allowed.map_or(0, |a| a.1);
        if found.len() > max {
            bad.push(format!(
                "{rel}: {} corner radius/radii written as numbers, {max} allowed (lines {found:?}, test modules left out); \
                 use crate::theme::radius::{{S, M, L}}",
                found.len()
            ));
        }
        if allowed.is_some() {
            seen.push((rel, found.len()));
        }
    }
    for (rel, max, _) in ALLOWED {
        match seen.iter().find(|s| s.0 == *rel) {
            None => bad.push(format!("{rel} is in ALLOWED but is not a file of gui/src")),
            Some((_, n)) if n < max => bad.push(format!(
                "{rel} has {n} numeric radius/radii now: lower its count in ALLOWED to {n}"
            )),
            _ => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_lint_reads_calls_across_lines_and_nested_arguments() {
    let src = "p.rect_filled(r.shrink2(vec2(0.0, 1.0)), 4.0, c);\n\
               p.rect_filled(r, 0.0, c);\np.rect_stroke(r, 0.5, s);\n\
               p.rect(\n    r,\n    crate::theme::radius::M,\n    f,\n    s,\n);\n\
               let r = egui::CornerRadius::same(7.0);\nframe.corner_radius(12.0);\nui.allocate_rect(r, 9.0);\n\
               paint_icon(p, Icon::Add, c, fg, 0.6);\npaint_icon(p, Icon::Add, c, fg, crate::theme::icon::SMALL);\n\
               pub fn paint_icon(painter: &Painter, icon: Icon, c: Pos2, fg: Color32, s: f32) {}\n";
    assert_eq!(literal_radii(src), vec![1, 10, 11]);
    assert_eq!(untiered_icons(src), vec![13]);
}
