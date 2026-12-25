//! Every control that can be greyed out says why on hover. This test reads the window code and fails on a control that can be disabled
//! without a reason:
//! * `add_enabled(…)` / `add_enabled_ui(…)` must be followed (in the same chain of calls) by `on_disabled_hover_text(…)`;
//! * the menu's `item(ui, …, enabled)` must be `item_why` unless `enabled` is plainly `true`;
//! * `icon_button(…)` / `small_icon_button(…)` with an `enabled` that is not plainly `true` must be the `_why` variant.
//!
//! The reasons themselves come from `patiocnc_core::why` where the core decides the action.

/// The end (exclusive) of the parenthesized group starting at `open` (which is a '(').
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
        } else if c == b'"' {
            in_str = true;
        } else if c == b'(' || c == b'[' || c == b'{' {
            depth += 1;
        } else if c == b')' || c == b']' || c == b'}' {
            depth -= 1;
            if depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    b.len()
}

/// The names of the calls chained after position `at` (`.inner`, `.on_hover_text(…)`, …).
fn chain_after(b: &[u8], mut at: usize) -> Vec<String> {
    let mut names = Vec::new();
    loop {
        while at < b.len() && (b[at] as char).is_whitespace() {
            at += 1;
        }
        if at >= b.len() || b[at] != b'.' {
            break;
        }
        at += 1;
        let start = at;
        while at < b.len() && (b[at].is_ascii_alphanumeric() || b[at] == b'_') {
            at += 1;
        }
        names.push(String::from_utf8_lossy(&b[start..at]).to_string());
        if at < b.len() && b[at] == b'(' {
            at = close_of(b, at);
        }
    }
    names
}

/// The top-level arguments of the call whose '(' is at `open`.
fn args(b: &[u8], open: usize) -> Vec<String> {
    let end = close_of(b, open);
    let inner = &b[open + 1..end - 1];
    let (mut out, mut depth, mut cur, mut in_str) = (Vec::new(), 0i32, Vec::new(), false);
    let mut i = 0;
    while i < inner.len() {
        let c = inner[i];
        if in_str {
            if c == b'\\' {
                cur.push(c);
                i += 1;
                cur.push(inner[i]);
                i += 1;
                continue;
            }
            if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if b"([{".contains(&c) {
            depth += 1;
        } else if b")]}".contains(&c) {
            depth -= 1;
        } else if c == b',' && depth == 0 {
            out.push(String::from_utf8_lossy(&cur).trim().to_string());
            cur.clear();
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.is_empty() {
        out.push(String::from_utf8_lossy(&cur).trim().to_string());
    }
    out
}

/// Every place in `src` that can disable a control without a reason: (line, what).
pub fn missing_reasons(src: &str) -> Vec<(usize, String)> {
    let b = src.as_bytes();
    let line_of = |pos: usize| src[..pos].matches('\n').count() + 1;
    let mut out = Vec::new();
    let find = |pat: &str, f: &mut dyn FnMut(usize, usize)| {
        let mut from = 0;
        while let Some(k) = src[from..].find(pat) {
            let pos = from + k;
            from = pos + pat.len();
            // a whole name: not part of a longer identifier, not the definition itself
            let before = if pos == 0 { b' ' } else { b[pos - 1] };
            if before.is_ascii_alphanumeric() || before == b'_' {
                continue;
            }
            if src[..pos].ends_with("fn ") {
                continue;
            }
            f(pos, pos + pat.len() - 1);
        }
    };
    find("add_enabled(", &mut |pos, open| {
        let a = args(b, open);
        if a.first().is_some_and(|c| c == "true") {
            return;
        }
        let chain = chain_after(b, close_of(b, open));
        if !chain.iter().any(|n| n == "on_disabled_hover_text") {
            out.push((line_of(pos), "add_enabled".to_string()));
        }
    });
    // a block's own on_disabled_hover_text never shows (its response is the enabled parent's): it goes through widgets::why_ui
    find("add_enabled_ui(", &mut |pos, open| {
        let a = args(b, open);
        if a.first().is_some_and(|c| c == "true") {
            return;
        }
        let head = &src[pos.saturating_sub(60)..pos];
        if !head.contains("why_ui(") {
            out.push((line_of(pos), "add_enabled_ui".to_string()));
        }
    });
    find("item(", &mut |pos, open| {
        if !src[..pos].ends_with(' ') && !src[..pos].ends_with('(') && !src[..pos].ends_with('!') {
            return;
        }
        let a = args(b, open);
        if a.len() == 4 && a[0] == "ui" && a[3] != "true" {
            out.push((line_of(pos), format!("item(… {})", a[3])));
        }
    });
    for (pat, k) in [("icon_button(", 3), ("small_icon_button(", 2)] {
        find(pat, &mut |pos, open| {
            let a = args(b, open);
            if a.len() > k && a[0] == "ui" && a[k] != "true" {
                out.push((
                    line_of(pos),
                    format!("{}(… {})", pat.trim_end_matches('('), a[k]),
                ));
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lint_finds_a_disabled_control_without_a_reason() {
        assert_eq!(
            missing_reasons("ui.add_enabled(x, egui::Button::new(\"A\")).clicked();").len(),
            1
        );
        assert!(missing_reasons("ui.add_enabled(x, egui::Button::new(\"A\")).on_hover_text(\"t\").on_disabled_hover_text(why).clicked();").is_empty());
        assert_eq!(missing_reasons("ui.add_enabled_ui(x, |ui| { ui.label(\"(\"); }).response.on_disabled_hover_text(why);").len(), 1, "it never shows on a block");
        assert!(missing_reasons(
            "crate::widgets::why_ui(ui.add_enabled_ui(x, |ui| { ui.label(\"(\"); }), why);"
        )
        .is_empty());
        assert_eq!(
            missing_reasons("if item(ui, tr(\"Undo\"), \"Ctrl+Z\", can) {}").len(),
            1
        );
        assert!(missing_reasons("if item(ui, tr(\"Save\"), \"Ctrl+S\", true) {}").is_empty());
        assert_eq!(
            missing_reasons("small_icon_button(ui, Icon::Up, i > 0, tip)").len(),
            1
        );
        assert!(missing_reasons("small_icon_button(ui, Icon::Add, true, tip)").is_empty());
        assert_eq!(
            missing_reasons("icon_button(ui, Icon::Offset, open, !sel.is_empty(), tip)").len(),
            1
        );
        assert!(missing_reasons("icon_button_why(ui, Icon::Offset, open, why, tip)").is_empty());
    }

    #[test]
    fn the_reason_shows_over_a_greyed_out_block_and_button() {
        use eframe::egui;
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        let mut rects = Vec::new();
        let mut last = None;
        for (k, at) in [
            None,
            Some(egui::pos2(30.0, 20.0)),
            Some(egui::pos2(30.0, 20.0)),
            Some(egui::pos2(30.0, 20.0)),
            Some(egui::pos2(30.0, 38.0)),
            Some(egui::pos2(30.0, 38.0)),
            Some(egui::pos2(30.0, 38.0)),
        ]
        .into_iter()
        .enumerate()
        {
            // a move only when the pointer moves: every `PointerMoved` restarts egui's tooltip delay
            let events = at
                .filter(|p| k == 0 || Some(*p) != last)
                .map(|p| vec![egui::Event::PointerMoved(p)])
                .unwrap_or_default();
            last = at;
            let out = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 300.0),
                    )),
                    time: Some(k as f64),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let r = crate::widgets::why_ui(
                            ui.add_enabled_ui(false, |ui| ui.button("Block")),
                            Some("Because of the block"),
                        );
                        let b = ui
                            .add_enabled(false, egui::Button::new("Button"))
                            .on_disabled_hover_text("Because of the button");
                        rects = vec![r.response.rect, b.rect];
                    });
                },
            );
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
        }
        assert!(
            rects[0].contains(egui::pos2(30.0, 20.0)) && rects[1].contains(egui::pos2(30.0, 38.0)),
            "{rects:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Because of the block"),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Because of the button"),
            "{texts:?}"
        );
    }

    #[test]
    fn every_control_that_can_be_greyed_out_says_why() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        files.sort();
        let mut found = Vec::new();
        for f in files {
            let name = f.strip_prefix(&root).unwrap().display().to_string();
            // tests only, and this file's own examples
            if [
                "audit.rs",
                "fuzz.rs",
                "tips.rs",
                "perf.rs",
                "walkthrough.rs",
                "workspace_gates.rs",
                "lints/disabled.rs",
            ]
            .contains(&name.as_str())
                || crate::lints::is_test_file(&root, &name)
            {
                continue;
            }
            let src = std::fs::read_to_string(&f).unwrap();
            // the test modules of a file are not windows
            let body = src
                .find("#[cfg(test)]\nmod")
                .or_else(|| src.find("#[cfg(test)] mod"))
                .or_else(|| src.find("#[cfg(test)]\npub mod"))
                .map_or(src.as_str(), |k| &src[..k]);
            for (line, what) in missing_reasons(body) {
                found.push(format!("gui/src/{name}:{line}: {what}"));
            }
        }
        assert!(found.is_empty(), "{} greyed-out controls give no reason (add on_disabled_hover_text, item_why or the _why button):\n{}", found.len(), found.join("\n"));
    }
}
