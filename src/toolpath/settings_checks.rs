//! Source checks of the resolved operation settings (`crate::opsettings`, Ext 7b): who resolves them and which strategies read
//! only them.
use super::tests::test_module_start;

/// The strategies ported to resolved settings (Ext 7b: Draw, Drill) read an operation's settings, tool and job values only
/// through its resolved operation (`OpInput::resolved`, `opsettings::ResolvedOp`), never from its authored parameters.
#[test]
fn ported_strategies_read_only_resolved_settings() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath/strategy");
    let forbidden = ["o.p.", "params", "OpParams", "input.tools", "input.env"];
    let mut bad = Vec::new();
    for name in ["draw.rs", "drill.rs"] {
        let src = std::fs::read_to_string(dir.join(name)).expect("read source");
        let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
        assert!(
            code.contains("input.resolved()"),
            "{name} does not read its resolved settings"
        );
        for (i, line) in code.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("//") {
                continue;
            }
            for pat in forbidden {
                if t.contains(pat) {
                    bad.push(format!("{name}:{}: `{pat}` in `{t}`", i + 1));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a ported strategy reads past its resolved settings:\n{}",
        bad.join("\n")
    );
}

/// An operation's settings are resolved once per generation: only `input::resolve` calls `opsettings::resolve`, and only it
/// builds an `OpInput`, which every strategy reads them from.
#[test]
fn settings_are_resolved_once() {
    fn rs_files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for ent in std::fs::read_dir(d).expect("read dir") {
            let p = ent.expect("dir entry").path();
            if p.is_dir() {
                rs_files(&p, out);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&root.join("src"), &mut files);
    rs_files(&root.join("gui/src"), &mut files);
    let (mut calls, mut builds) = (Vec::new(), Vec::new());
    // this file is a test module: its patterns are not calls
    files.retain(|f| !f.ends_with("src/toolpath/settings_checks.rs"));
    for f in &files {
        let src = std::fs::read_to_string(f).expect("read source");
        let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
        let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
        for line in code.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
            let imports_resolve = line.starts_with("use ")
                && line.contains("opsettings::")
                && line
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .any(|w| w == "resolve");
            if line.contains("opsettings::resolve(") || imports_resolve {
                calls.push(rel.clone());
            }
            if line.contains("OpInput {")
                && !line.contains("struct OpInput")
                && !line.contains("impl")
            {
                builds.push(rel.clone());
            }
        }
    }
    assert!(files.len() > 50, "the sources were not found");
    assert_eq!(
        calls,
        ["src/toolpath/input.rs"],
        "who resolves operation settings"
    );
    assert_eq!(builds, ["src/toolpath/input.rs"], "who builds an OpInput");
}
