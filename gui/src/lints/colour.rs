//! Interface colours come from the theme (`theme/`): a role of the tokens or of egui's `Visuals`, never a literal colour. This
//! test reads the GUI's code and counts the literal colours (`Color32::from_rgb(0x…`, `from_rgba_*`, `from_gray` with numbers)
//! of every file outside `theme/`, test modules left out. A file may keep the literals [`ALLOWED`] lists, each with its
//! reason: functional colours of the drawing and the 3D view (kept apart from branding on purpose), pictures of real
//! things, and flags. A new literal anywhere else, or one more in a listed file, fails with the place to fix.

/// The files that may hold literal colours: how many, and why.
const ALLOWED: &[(&str, usize, &str)] = &[
    (
        "canvas/render.rs",
        5,
        "the drawing's functional colours: a crossing selection box, a backdrop's frame and handles",
    ),
    (
        "canvas/overlays/clamps.rs",
        5,
        "clamps on the drawing: the keep-out red, lit when the toolpath runs into one",
    ),
    ("canvas/overlays/tabs.rs", 2, "the white edge of a holding tab on the drawing"),
    (
        "canvas/overlays/sheet.rs",
        2,
        "the machine's work area on the drawing, in both modes",
    ),
    (
        "canvas/overlays/badges.rs",
        2,
        "the ink of an operation badge, dark or white on the operation's colour",
    ),
    (
        "canvas/overlays/cleanup.rs",
        4,
        "loose ends (red, amber when they can be joined) and Simplify's kept and dropped points",
    ),
    (
        "view3d.rs",
        19,
        "the 3D preview's functional colours: cuts, rapids, the tool, markers and their white outlines",
    ),
    (
        "view3d/cutter.rs",
        7,
        "the tool in the 3D preview: its steel, the red of a clamp in its way, the dot at a small tip, the holder",
    ),
    ("canvas/rulers.rs", 2, "the guide lines on the drawing"),
    ("canvas/tools/measure.rs", 2, "the measuring tape on the drawing"),
    ("canvas/tools/node.rs", 1, "the white of an unselected point being edited"),
    (
        "canvas/tools/trim.rs",
        3,
        "the trim and extend preview on the drawing: the piece that goes, the run-on",
    ),
    (
        "checkui.rs",
        8,
        "the sign of a finding in the 3D preview: its red, orange and white, and its label on a dark plate",
    ),
    (
        "trace.rs",
        3,
        "the region and the traced outline drawn over a picture",
    ),
    ("picrelief.rs", 1, "the wood a relief is previewed on"),
    ("panels/flutecard.rs", 4, "a picture of a cutter in wood"),
    (
        "setup.rs",
        3,
        "a picture of a wooden ruler and a sheet of wood",
    ),
    ("widgets.rs", 19, "the language flags"),
    (
        "startpt.rs",
        1,
        "a start point on the drawing: white on the light sheet",
    ),
    (
        "cutcues.rs",
        1,
        "the white start dot of a cut direction cue on the drawing",
    ),
    (
        "colorpick.rs",
        2,
        "the black and white rings of the colour picker's handle, seen on any colour",
    ),
    ("model3d.rs", 1, "the empty pixels of a height map preview"),
];

/// `s` without the bodies of `#[cfg(test)] mod … { … }` blocks.
pub(crate) fn without_tests(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("#[cfg(test)]") {
        let after = rest[at + "#[cfg(test)]".len()..].trim_start();
        let is_mod = after.starts_with("mod ") && {
            let line = after.lines().next().unwrap_or("");
            line.trim_end().ends_with('{')
        };
        out.push_str(&rest[..at]);
        if !is_mod {
            out.push_str("#[cfg(test)]");
            rest = &rest[at + "#[cfg(test)]".len()..];
            continue;
        }
        let open = at + rest[at..].find('{').unwrap_or(0);
        let mut depth = 0usize;
        let mut end = rest.len();
        for (i, c) in rest[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The lines (1-based, in the text given) of literal colours in `s`: a colour built from numbers (also when the numbers are on
/// the next line), and egui's named colours (`Color32::WHITE`, `RED`, …) except `TRANSPARENT` and where the colour is never
/// seen: the colour a text is laid out with only to measure it (`layout_no_wrap`), and the white tint that draws a picture as
/// it is (`.image(`).
fn literal_colours(s: &str) -> Vec<usize> {
    let line_of = |at: usize| s[..at].matches('\n').count() + 1;
    let mut lines = Vec::new();
    for f in [
        "Color32::from_rgb(",
        "Color32::from_rgba_unmultiplied(",
        "Color32::from_rgba_premultiplied(",
        "Color32::from_gray(",
        "Color32::from_hex(",
    ] {
        let mut from = 0;
        while let Some(i) = s[from..].find(f) {
            let at = from + i;
            let arg = s[at + f.len()..].trim_start();
            if arg.starts_with(|c: char| c.is_ascii_digit() || c == '"') {
                lines.push(line_of(at));
            }
            from = at + f.len();
        }
    }
    let mut from = 0;
    while let Some(i) = s[from..].find("Color32::") {
        let at = from + i;
        let name: String = s[at + "Color32::".len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        from = at + "Color32::".len();
        let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c == '_');
        if !named || name == "TRANSPARENT" || name == "PLACEHOLDER" {
            continue;
        }
        // the statement so far (a call may span lines): from the last `;`, `{` or `}` before the colour
        let stmt = &s[s[..at].rfind([';', '{', '}']).map_or(0, |i| i + 1)..at];
        if stmt.contains("layout_no_wrap(") || stmt.contains(".image(") {
            continue;
        }
        lines.push(line_of(at));
    }
    lines.sort_unstable();
    lines
}

#[test]
fn interface_colours_come_from_the_theme() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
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
                files.push(p);
            }
        }
    }
    let mut bad = Vec::new();
    let mut seen = Vec::new();
    for p in files {
        let rel = p
            .strip_prefix(&root)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if rel.starts_with("theme/") || rel == "lints/colour.rs" || super::is_test_file(&root, &rel)
        {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let found = literal_colours(&without_tests(&text));
        let allowed = ALLOWED.iter().find(|a| a.0 == rel);
        let max = allowed.map_or(0, |a| a.1);
        if found.len() > max {
            bad.push(format!(
                "{rel}: {} literal colour(s), {max} allowed (lines {:?} with test modules left out); use a theme role \
                 (`crate::theme::tokens(ctx)`, `ui.visuals()`, `crate::theme::status`)",
                found.len(),
                found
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
                "{rel} has {n} literal colour(s) now: lower its count in ALLOWED to {n}"
            )),
            _ => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_lint_sees_literals_and_skips_tests_and_computed_colours() {
    let src = "let a = Color32::from_rgb(0x12, 3, 4);\nlet b = Color32::from_rgb(c.r(), 0, 0);\n\
               #[cfg(test)]\nmod tests {\n    fn f() { let c = Color32::from_gray(9); }\n}\nlet d = Color32::from_gray(7);\n";
    let found = literal_colours(&without_tests(src));
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0], 1);
}

/// Numbers on the next line, and named colours, count too; a colour used only to measure text or to draw a picture untinted,
/// and `TRANSPARENT`, do not.
#[test]
fn the_lint_sees_split_calls_and_named_colours() {
    let src = "let a = Color32::from_rgba_unmultiplied(\n    160,\n    0, 0, 9,\n);\n\
               let w = Color32::WHITE;\nlet r = egui::Color32::RED;\nlet t = Color32::TRANSPARENT;\n\
               let g = f.layout_no_wrap(s, font, Color32::WHITE);\npainter.image(id, r, uv, Color32::WHITE);\n\
               let h = Color32::from_hex(\"#fff\");\nlet k = theme.tokens().accent;\n\
               let m = p.layout_no_wrap(\n    s,\n    Color32::WHITE,\n);\n";
    assert_eq!(literal_colours(src), vec![1, 5, 6, 10]);
}
