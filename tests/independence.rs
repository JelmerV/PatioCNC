//! The independence rule (`docs/architecture/cam.md`): `verify`, `replay`, `crosscheck`, and the read-side `summary` inspect the final
//! G-code text on their own and share no code with `toolpath`, `post`, or the `patiocnc-core` facade, so a mistake in the generator or a
//! post cannot hide itself in the check or the 3D preview.
//!
//! Independence is enforced at two layers:
//! 1. **Compile-time crate boundary (`crates/patio-verify`)**: checked against `cargo metadata --format-version 1 --locked --offline` so
//!    `patio-verify` stays a zero-dependency leaf crate with no direct or transitive normal/build/dev edge to `patiocnc-core`,
//!    `patiocnc-gui`, or any generation/post/geometry crate, while `patiocnc-core` depends one-way on `patio-verify`.
//! 2. **Source-level lint**: scans every `.rs` file under `crates/patio-verify/src` and the core facade wrappers (`CORE_FACADES`) for any
//!    path into `crate::toolpath`, `crate::post`, root re-exports from them, or `patiocnc_core` inside `patio-verify`.

/// The independent verification crate source tree (scanned recursively, including unit tests).
const VERIFY_CRATE_SRC: &str = "crates/patio-verify/src";
/// Thin core facade modules that wrap or re-export `patio_verify` and must stay free of `toolpath` and `post`.
const CORE_FACADES: [&str; 7] = [
    "src/verify.rs",
    "src/replay.rs",
    "src/crosscheck.rs",
    "src/moves.rs",
    "src/program.rs",
    "src/motion.rs",
    "src/role.rs",
];
/// The modules they must not reach.
const FORBIDDEN: [&str; 2] = ["toolpath", "post"];
/// Crates that `patio-verify` must never reach directly or transitively (normal, build, or dev).
const FORBIDDEN_CRATES: [&str; 15] = [
    "patiocnc-core",
    "patiocnc-gui",
    "rhai",
    "toml",
    "i_overlay",
    "usvg",
    "ttf-parser",
    "visioncortex",
    "image",
    "boostvoronoi",
    "zip",
    "rayon",
    "serde",
    "serde_json",
    "sys-locale",
];

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `src` with its comments and the insides of its string and character literals turned into spaces, line breaks kept (so lines keep
/// their numbers), so that a path written in prose or in a message is not taken for code.
fn code_only(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let blank = |out: &mut String, ch: char| out.push(if ch == '\n' { '\n' } else { ' ' });
    let mut i = 0;
    while i < c.len() {
        let next = c.get(i + 1).copied();
        if c[i] == '/' && next == Some('/') {
            while i < c.len() && c[i] != '\n' {
                blank(&mut out, c[i]);
                i += 1;
            }
            continue;
        }
        if c[i] == '/' && next == Some('*') {
            let mut depth = 0;
            while i < c.len() {
                let two = (c[i], c.get(i + 1).copied());
                if two == ('/', Some('*')) {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                    continue;
                }
                if two == ('*', Some('/')) {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                    continue;
                }
                blank(&mut out, c[i]);
                i += 1;
            }
            continue;
        }
        // a raw string: r"…", r#"…"#, br"…"
        let starts_word =
            i == 0 || !ident(c[i - 1]) || (c[i - 1] == 'b' && (i < 2 || !ident(c[i - 2])));
        if c[i] == 'r' && starts_word {
            let mut j = i + 1;
            while c.get(j) == Some(&'#') {
                j += 1;
            }
            if c.get(j) == Some(&'"') {
                let hashes = j - i - 1;
                out.extend(&c[i..=j]);
                j += 1;
                while j < c.len()
                    && !(c[j] == '"' && (1..=hashes).all(|k| c.get(j + k) == Some(&'#')))
                {
                    blank(&mut out, c[j]);
                    j += 1;
                }
                out.extend(c.iter().skip(j).take(1 + hashes));
                i = j + 1 + hashes;
                continue;
            }
        }
        if c[i] == '"' {
            out.push('"');
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    blank(&mut out, c[i]);
                    i += 1;
                }
                if i < c.len() {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
            if i < c.len() {
                out.push('"');
                i += 1;
            }
            continue;
        }
        if c[i] == '\'' {
            // a character literal ('x', '"', '\n', '\'', '\u{2033}'); a lifetime ('a) has no closing quote after its first character
            let end = if next == Some('\\') {
                (i + 3..c.len()).find(|&j| c[j] == '\'')
            } else {
                Some(i + 2).filter(|&j| c.get(j) == Some(&'\''))
            };
            if let Some(end) = end {
                out.push('\'');
                for &ch in &c[i + 1..end] {
                    blank(&mut out, ch);
                }
                out.push('\'');
                i = end + 1;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// The top-level items of the `{…}` group whose `{` is at byte `open` of `code`: (byte position, first path segment).
fn group_items(code: &str, open: usize) -> Vec<(usize, String)> {
    let b = code.as_bytes();
    let (mut depth, mut items, mut start) = (0i32, Vec::new(), open + 1);
    let first = |from: usize, to: usize, items: &mut Vec<(usize, String)>| {
        let s = &code[from..to];
        let lead = s.len() - s.trim_start().len();
        let name: String = s.trim_start().chars().take_while(|&c| ident(c)).collect();
        if !name.is_empty() {
            items.push((from + lead, name));
        }
    };
    for (k, &ch) in b.iter().enumerate().skip(open) {
        match ch {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    first(start, k, &mut items);
                    break;
                }
            }
            b',' if depth == 1 => {
                first(start, k, &mut items);
                start = k + 1;
            }
            _ => {}
        }
    }
    items
}

/// Every path in `code` (already through `code_only`) that starts `crate::` or `super::` and goes on with one of `names`, directly or
/// as an item of a `{…}` group: (byte position, the name).
fn crate_paths(code: &str, names: &[String]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for prefix in ["crate", "super"] {
        let plen = prefix.len();
        let mut from = 0;
        while let Some(k) = code[from..].find(prefix) {
            let pos = from + k;
            from = pos + plen;
            if code[..pos].chars().next_back().is_some_and(ident)
                || code[pos + plen..].chars().next().is_some_and(ident)
            {
                continue;
            }
            let rest = &code[pos + plen..];
            let after = rest.trim_start();
            let Some(after) = after.strip_prefix("::") else {
                continue;
            };
            let lead = after.len() - after.trim_start().len();
            let at = code.len() - after.len() + lead;
            if code[at..].starts_with('{') {
                out.extend(
                    group_items(code, at)
                        .into_iter()
                        .filter(|(_, n)| names.contains(n)),
                );
            } else {
                let name: String = code[at..].chars().take_while(|&c| ident(c)).collect();
                if names.contains(&name) {
                    out.push((at, name));
                }
            }
        }
    }
    out.sort_by_key(|(pos, _)| *pos);
    out
}

/// The names `lib_rs` re-exports at the crate root from one of the `FORBIDDEN` modules (`pub use toolpath::{generate, Output};`).
fn root_reexports(lib_rs: &str) -> Vec<String> {
    let code = code_only(lib_rs);
    let mut names = Vec::new();
    for m in FORBIDDEN {
        for head in [format!("pub use {m}::"), format!("pub use crate::{m}::")] {
            let mut from = 0;
            while let Some(k) = code[from..].find(&head) {
                let at = from + k + head.len();
                from = at;
                if code[at..].starts_with('{') {
                    let end = at + code[at..].find('}').unwrap_or(code.len() - at);
                    for item in code[at + 1..end].split(',') {
                        // `a::b as c` is reached as `c`, `a::b` as `b`
                        let item = item.trim();
                        let name = item
                            .rsplit(" as ")
                            .next()
                            .unwrap_or(item)
                            .rsplit("::")
                            .next()
                            .unwrap_or("")
                            .trim();
                        if !name.is_empty() && name != "self" && name != "*" {
                            names.push(name.to_string());
                        }
                    }
                } else {
                    let item: String = code[at..]
                        .chars()
                        .take_while(|&c| ident(c) || c == ':' || c == ' ')
                        .collect();
                    let item = item.split(';').next().unwrap_or("").trim();
                    let name = item
                        .rsplit(" as ")
                        .next()
                        .unwrap_or(item)
                        .rsplit("::")
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !name.is_empty() {
                        names.push(name.to_string());
                    }
                }
            }
        }
    }
    names
}

/// Every place in `src` that reaches one of `FORBIDDEN` (or one of `reexports`): (line number, the line as written).
fn violations(src: &str, reexports: &[String]) -> Vec<(usize, String)> {
    let code = code_only(src);
    let names: Vec<String> = FORBIDDEN
        .iter()
        .map(|s| s.to_string())
        .chain(reexports.iter().cloned())
        .collect();
    let lines: Vec<&str> = src.lines().collect();
    let mut out: Vec<(usize, String)> = crate_paths(&code, &names)
        .into_iter()
        .map(|(pos, _)| {
            let n = code[..pos].matches('\n').count();
            (
                n + 1,
                lines.get(n).map_or(String::new(), |l| l.trim().to_string()),
            )
        })
        .collect();
    out.dedup();
    out
}

/// Every place in `src` where an external crate identifier `crate_name` appears in code (catching `use patiocnc_core`,
/// `patiocnc_core::...`, `extern crate patiocnc_core`, while ignoring comments, strings, and longer identifiers).
fn external_crate_violations(src: &str, crate_name: &str) -> Vec<(usize, String)> {
    let code = code_only(src);
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(k) = code[from..].find(crate_name) {
        let pos = from + k;
        from = pos + crate_name.len();
        if code[..pos].chars().next_back().is_some_and(ident)
            || code[from..].chars().next().is_some_and(ident)
        {
            continue;
        }
        let n = code[..pos].matches('\n').count();
        out.push((
            n + 1,
            lines.get(n).map_or(String::new(), |l| l.trim().to_string()),
        ));
    }
    out.dedup();
    out
}

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_readers_reach_neither_the_generator_nor_the_posts() {
    let reexports = root_reexports(&std::fs::read_to_string(root().join("src/lib.rs")).unwrap());
    let mut bad = Vec::new();

    let verify_dir = root().join(VERIFY_CRATE_SRC);
    assert!(
        verify_dir.is_dir(),
        "{VERIFY_CRATE_SRC}: not found (moved? update VERIFY_CRATE_SRC)"
    );
    let verify_files = rust_files(&verify_dir);
    assert!(
        verify_files.len() >= 10,
        "only {} files in {VERIFY_CRATE_SRC}: expected full patio-verify crate sources",
        verify_files.len()
    );
    for f in verify_files {
        let file = f.strip_prefix(root()).unwrap().display().to_string();
        let src = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(
            src.contains("fn ") || src.contains("struct ") || src.contains("pub mod "),
            "{file} holds no code: is {VERIFY_CRATE_SRC} out of date?"
        );
        for (line, text) in violations(&src, &reexports) {
            bad.push(format!("{file}:{line}: {text}"));
        }
        for (line, text) in external_crate_violations(&src, "patiocnc_core") {
            bad.push(format!("{file}:{line}: references patiocnc_core: {text}"));
        }
    }

    for facade in CORE_FACADES {
        let path = root().join(facade);
        assert!(
            path.is_file(),
            "{facade}: not found (renamed? update CORE_FACADES)"
        );
        for f in rust_files(&path) {
            let file = f.strip_prefix(root()).unwrap().display().to_string();
            let src = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(
                src.contains("fn ")
                    || src.contains("struct ")
                    || src.contains("pub use patio_verify::"),
                "{file} holds no code or re-export: is CORE_FACADES out of date?"
            );
            for (line, text) in violations(&src, &reexports) {
                bad.push(format!("{file}:{line}: {text}"));
            }
        }
    }

    assert!(bad.is_empty(),
        "these read the G-code text on their own and must share no code with `toolpath`, `post`, or `patiocnc_core` (docs/architecture/cam.md, the independence \
         rule); write what they need in `patio-verify`, or move plain data to a neutral module such as `moves`:\n{}", bad.join("\n"));
}

#[test]
fn the_lint_finds_a_path_into_the_generator_or_a_post() {
    let none: Vec<String> = Vec::new();
    let lines = |src: &str| {
        violations(src, &none)
            .into_iter()
            .map(|(n, _)| n)
            .collect::<Vec<_>>()
    };
    // the import this test was written for
    assert_eq!(violations("use crate::model::ProjectData;\nuse crate::toolpath::{stop_message, tool_label, zero_offsets, Move};\n", &none),
        vec![(2, "use crate::toolpath::{stop_message, tool_label, zero_offsets, Move};".to_string())]);
    assert_eq!(lines("use crate::post::text::comment_text;"), [1]);
    assert_eq!(lines("use crate::toolpath as tp;"), [1]);
    assert_eq!(lines("use crate::toolpath;"), [1]);
    assert_eq!(
        lines("fn f() {\n    let n = crate::toolpath::num(1.0);\n}"),
        [2],
        "a path written out in the code"
    );
    assert_eq!(
        lines("fn f() { let c = crate :: post :: caps(); }"),
        [1],
        "spaces around ::"
    );
    assert_eq!(
        lines("use crate::{model::Stock, toolpath::Move};"),
        [1],
        "an item of a group"
    );
    assert_eq!(
        lines("use crate::{\n    model::{Machine, Stock},\n    post,\n};"),
        [3],
        "the line of the item in a group over several lines"
    );
    assert_eq!(
        lines("use crate::toolpath::Move;\nfn f() { crate::post::x(); }"),
        [1, 2]
    );
    assert_eq!(
        lines("use super::toolpath::Move;\nfn f() { super::post::x(); }"),
        [1, 2],
        "super:: paths in top-level facade modules"
    );
}

#[test]
fn the_lint_passes_what_is_not_a_path_into_them() {
    let names: Vec<String> = vec!["generate".into(), "Output".into()];
    for ok in [
        "use crate::program::{Event, Xyz};\nuse crate::verify::{read, Fact};",
        "use crate::moves::Move;\nfn f() { crate::motion::retime(); }",
        "use crate::model::{Machine, Output};", // a name the root re-exports, but here under another module
        "use crate::postfix::A;\nuse crate::posts;\nuse crate::toolpaths::B;",
        "// use crate::toolpath::Move;\n/// see crate::post::stop_message\n//! crate::toolpath\nfn f() {}",
        "/* crate::toolpath::Move /* nested */ crate::post */ fn f() {}",
        "fn f() { let s = \"crate::toolpath::Move\"; let t = \"a \\\" crate::post\"; }",
        "fn f() { let s = r#\"crate::post \" crate::toolpath\"#; }",
        "fn f(c: char) -> bool { matches!(c, '\"' | '\\'' | '\\u{2033}') && g::<'static>() } use crate::model::Stock;",
        "struct S<'a> { t: &'a str } impl<'a> S<'a> {} use crate::i18n::tr;",
        "fn f() { mycrate::toolpath::x(); }",
    ] {
        assert!(violations(ok, &names).is_empty(), "{ok:?}: {:?}", violations(ok, &names));
    }
    // a string's quote inside a character literal does not hide the code after it
    assert_eq!(
        violations(
            "fn f(c: char) -> bool { c == '\"' }\nuse crate::post::A;",
            &names
        )
        .len(),
        1
    );
}

#[test]
fn the_names_the_root_re_exports_from_them_count_as_paths_into_them() {
    let lib = "pub mod toolpath;\npub use model::{ProjectFile, Units};\npub use toolpath::{generate, generate_with as gen2, Output};\npub use post::Dialect;\n// pub use toolpath::Hidden;\n";
    let names = root_reexports(lib);
    assert_eq!(names, ["generate", "gen2", "Output", "Dialect"]);
    assert_eq!(violations("use crate::Output;\nfn f() { crate::generate(&d, u); }\nuse crate::{Units, Dialect};\nuse crate::Units;", &names).len(), 3);
    // and the real crate root re-exports the generator's entry points
    let real = root_reexports(&std::fs::read_to_string(root().join("src/lib.rs")).unwrap());
    assert!(
        real.iter().any(|n| n == "generate") && real.iter().any(|n| n == "Output"),
        "{real:?}"
    );
}

/// The source files below `dir` (a file or a folder), recursively. A module file comes with the folder of the same name, so code moved
/// into a submodule stays checked: `src/verify.rs` also reads `src/verify/tests.rs`. Test files are read too, under the same rule.
fn rust_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    if dir.is_file() {
        let mut out = vec![dir.to_path_buf()];
        let folder = dir.with_extension("");
        if folder.is_dir() {
            out.extend(rust_files(&folder));
        }
        return out;
    }
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(rust_files(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    out
}

/// A reader's tests moved out of its file (`crates/patio-verify/src/verify/tests.rs`) are still read, so the rule covers the same code as before the move.
#[test]
fn a_readers_module_folder_is_read_with_its_file() {
    let files = rust_files(&root().join("crates/patio-verify/src/verify.rs"));
    assert!(
        files.contains(&root().join("crates/patio-verify/src/verify.rs")),
        "{files:?}"
    );
    assert!(
        files.contains(&root().join("crates/patio-verify/src/verify/tests.rs")),
        "{files:?}"
    );
}

/// Linked Parts and live arrays are expanded once, before generation (`expand::for_cutting`): the strategies, the posts and the readers
/// see plain shapes and never the Part, instance or array records, so a Part cuts exactly as its shapes would.
#[test]
fn the_strategies_posts_and_readers_never_see_parts_or_arrays() {
    let names: Vec<String> = ["parts", "arrays", "expand"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut bad = Vec::new();
    let mut n = 0;
    for dir in [
        "src/toolpath/strategy",
        "src/toolpath/dressup",
        "src/post",
        "src/verify.rs",
        "src/replay.rs",
        "src/crosscheck.rs",
        "src/moves.rs",
        "crates/patio-verify/src",
    ] {
        for f in rust_files(&root().join(dir)) {
            n += 1;
            let src = std::fs::read_to_string(&f).unwrap();
            let code = code_only(&src);
            let lines: Vec<&str> = src.lines().collect();
            for (pos, _) in crate_paths(&code, &names) {
                let k = code[..pos].matches('\n').count();
                bad.push(format!(
                    "{}:{}: {}",
                    f.strip_prefix(root()).unwrap().display(),
                    k + 1,
                    lines.get(k).map_or("", |l| l.trim())
                ));
            }
        }
    }
    assert!(n > 10, "only {n} files read: are the folders renamed?");
    assert!(bad.is_empty(), "these must work on the expanded project and never read parts, arrays or the expansion:\n{}", bad.join("\n"));
    assert_eq!(
        crate_paths(
            &code_only("use crate::{model::Loop, expand};\nfn f() { crate::parts::to_world(); }"),
            &names
        )
        .len(),
        2
    );
}

#[test]
fn the_lint_rejects_patiocnc_core_references_in_verify_crate() {
    let lines = |src: &str| {
        external_crate_violations(src, "patiocnc_core")
            .into_iter()
            .map(|(n, _)| n)
            .collect::<Vec<_>>()
    };
    assert_eq!(lines("use patiocnc_core::toolpath;"), [1]);
    assert_eq!(lines("use patiocnc_core;"), [1]);
    assert_eq!(lines("extern crate patiocnc_core;"), [1]);
    assert_eq!(
        lines("fn f() {\n    let _ = ::patiocnc_core::generate;\n}"),
        [2]
    );
    for ok in [
        "// patiocnc_core::toolpath\nfn f() {}",
        "//! ```compile_fail,E0432\n//! use patiocnc_core::toolpath;\n//! ```",
        "fn f() { let s = \"patiocnc_core::post\"; }",
        "fn patiocnc_core_helper() {} fn my_patiocnc_core() {}",
    ] {
        assert!(
            external_crate_violations(ok, "patiocnc_core").is_empty(),
            "{ok:?}"
        );
    }
}

/// Validates a `cargo metadata --format-version 1` JSON document against the compile-time
/// independence boundary of `patio-verify`:
/// - `patio-verify` and `patiocnc-core` must both be workspace members.
/// - `patiocnc-core` must depend one-way on `patio-verify`.
/// - `patio-verify` must have zero manifest dependencies (normal, build, or dev) and an empty
///   resolved dependency closure, reaching none of `FORBIDDEN_CRATES` directly or transitively.
fn check_metadata_graph(json: &str) -> Result<(), Vec<String>> {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    let meta: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => return Err(vec![format!("invalid cargo metadata JSON: {e}")]),
    };

    let mut errors = Vec::new();
    let Some(wm_arr) = meta["workspace_members"].as_array() else {
        return Err(vec![
            "cargo metadata missing `workspace_members` array".into()
        ]);
    };
    let workspace_members: BTreeSet<&str> = wm_arr.iter().filter_map(|v| v.as_str()).collect();

    let Some(pkg_arr) = meta["packages"].as_array() else {
        return Err(vec!["cargo metadata missing `packages` array".into()]);
    };
    let mut id_to_name: BTreeMap<&str, &str> = BTreeMap::new();
    let mut packages_by_name: BTreeMap<&str, &serde_json::Value> = BTreeMap::new();
    for pkg in pkg_arr {
        if let (Some(id), Some(name)) = (pkg["id"].as_str(), pkg["name"].as_str()) {
            id_to_name.insert(id, name);
            if workspace_members.contains(id) {
                packages_by_name.insert(name, pkg);
            }
        }
    }

    let Some(verify_pkg) = packages_by_name.get("patio-verify").copied() else {
        return Err(vec![
            "workspace member `patio-verify` not found in cargo metadata".into(),
        ]);
    };
    let verify_id = verify_pkg["id"].as_str().unwrap_or("");

    let Some(core_pkg) = packages_by_name.get("patiocnc-core").copied() else {
        return Err(vec![
            "workspace member `patiocnc-core` not found in cargo metadata".into(),
        ]);
    };
    let core_id = core_pkg["id"].as_str().unwrap_or("");

    // 1. Check declared manifest dependencies of `patio-verify` across ALL kinds (normal, build, dev).
    if let Some(deps) = verify_pkg["dependencies"].as_array() {
        for dep in deps {
            let name = dep["name"].as_str().unwrap_or("<unknown>");
            let kind = dep["kind"].as_str().unwrap_or("normal");
            if FORBIDDEN_CRATES.contains(&name) {
                errors.push(format!(
                    "patio-verify manifest declares forbidden {kind} dependency `{name}`"
                ));
            } else {
                errors.push(format!(
                    "patio-verify manifest declares unapproved {kind} dependency `{name}` (must stay zero-dependency)"
                ));
            }
        }
    } else {
        errors.push("patio-verify package entry missing `dependencies` array".into());
    }

    // 2. Build resolve graph adjacency map (`pkg_id -> Vec<(dep_id, kind)>`).
    let Some(nodes_arr) = meta["resolve"]["nodes"].as_array() else {
        errors.push("cargo metadata missing `resolve.nodes` array".into());
        return Err(errors);
    };
    let mut nodes: BTreeMap<&str, &serde_json::Value> = BTreeMap::new();
    for node in nodes_arr {
        if let Some(id) = node["id"].as_str() {
            nodes.insert(id, node);
        }
    }

    let Some(verify_node) = nodes.get(verify_id).copied() else {
        errors.push(format!(
            "resolve node for `patio-verify` ({verify_id}) missing from cargo metadata"
        ));
        return Err(errors);
    };
    if verify_node["deps"].as_array().is_none() || verify_node["dependencies"].as_array().is_none()
    {
        errors
            .push("resolve node for `patio-verify` missing `deps` or `dependencies` array".into());
    }

    let Some(core_node) = nodes.get(core_id).copied() else {
        errors.push(format!(
            "resolve node for `patiocnc-core` ({core_id}) missing from cargo metadata"
        ));
        return Err(errors);
    };

    // 3. Verify one-way normal edge `patiocnc-core -> patio-verify` (not dev/build-only).
    let core_uses_verify = if let Some(deps) = core_node["deps"].as_array() {
        deps.iter().any(|d| {
            d["pkg"].as_str() == Some(verify_id)
                && match d["dep_kinds"].as_array() {
                    Some(kinds) if !kinds.is_empty() => kinds.iter().any(|dk| dk["kind"].is_null()),
                    _ => true,
                }
        })
    } else {
        core_node["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|d| d.as_str() == Some(verify_id))
    };
    if !core_uses_verify {
        errors.push(
            "patiocnc-core does not have a normal dependency on patio-verify in resolve graph"
                .into(),
        );
    }

    // 4. Traverse full transitive dependency closure of `patio-verify` across normal, build, and dev edges.
    let node_edges = |node: &serde_json::Value| -> Vec<(String, String)> {
        let mut edges = Vec::new();
        for dep in node["deps"].as_array().into_iter().flatten() {
            let Some(pkg) = dep["pkg"].as_str() else {
                continue;
            };
            let kinds = dep["dep_kinds"].as_array();
            if kinds.is_none_or(|k| k.is_empty()) {
                edges.push((pkg.to_string(), "normal".to_string()));
            } else if let Some(kinds) = kinds {
                for dk in kinds {
                    let kind = dk["kind"].as_str().unwrap_or("normal");
                    edges.push((pkg.to_string(), kind.to_string()));
                }
            }
        }
        for dep in node["dependencies"].as_array().into_iter().flatten() {
            if let Some(pkg) = dep.as_str() {
                if !edges.iter().any(|(p, _)| p == pkg) {
                    edges.push((pkg.to_string(), "normal".to_string()));
                }
            }
        }
        edges
    };

    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<(String, Vec<String>)> = VecDeque::new();
    for (pkg, kind) in node_edges(verify_node) {
        let name = id_to_name
            .get(pkg.as_str())
            .copied()
            .unwrap_or(pkg.as_str());
        if FORBIDDEN_CRATES.contains(&name) {
            errors.push(format!(
                "patio-verify directly depends ({kind}) on forbidden crate `{name}`"
            ));
        } else {
            errors.push(format!(
                "patio-verify directly depends ({kind}) on `{name}` (must stay zero-dependency)"
            ));
        }
        if visited.insert(pkg.clone()) {
            let step = format!("{name}({kind})");
            queue.push_back((pkg, vec!["patio-verify".into(), step]));
        }
    }

    while let Some((curr, path)) = queue.pop_front() {
        let Some(node) = nodes.get(curr.as_str()).copied() else {
            continue;
        };
        for (next, kind) in node_edges(node) {
            let name = id_to_name
                .get(next.as_str())
                .copied()
                .unwrap_or(next.as_str());
            let mut next_path = path.clone();
            next_path.push(format!("{name}({kind})"));
            if FORBIDDEN_CRATES.contains(&name) {
                errors.push(format!(
                    "patio-verify transitively reaches forbidden crate `{name}` via {}",
                    next_path.join(" -> ")
                ));
            }
            if visited.insert(next.clone()) {
                queue.push_back((next, next_path));
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[test]
fn patio_verify_has_no_forbidden_or_external_dependencies() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--offline"])
        .current_dir(root())
        .output()
        .expect("failed to execute `cargo metadata`");
    assert!(
        output.status.success(),
        "`cargo metadata` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = String::from_utf8(output.stdout).expect("cargo metadata output must be UTF-8");
    if let Err(errors) = check_metadata_graph(&json) {
        panic!(
            "patio-verify dependency boundary violated:\n{}",
            errors.join("\n")
        );
    }
}

#[test]
fn metadata_graph_guard_rejects_forbidden_dependencies() {
    let make = |pv_manifest_deps: &str,
                pv_resolve_deps: &str,
                core_resolve_deps: &str,
                extra_pkgs: &str,
                extra_nodes: &str| {
        format!(
            r#"{{
              "workspace_members": ["pv-id", "core-id"],
              "packages": [
                {{"id": "pv-id", "name": "patio-verify", "dependencies": [{pv_manifest_deps}]}},
                {{"id": "core-id", "name": "patiocnc-core", "dependencies": [{{"name": "patio-verify", "kind": null}}]}}
                {extra_pkgs}
              ],
              "resolve": {{
                "nodes": [
                  {{"id": "pv-id", "dependencies": [], "deps": [{pv_resolve_deps}]}},
                  {{"id": "core-id", "dependencies": [], "deps": [{core_resolve_deps}]}}
                  {extra_nodes}
                ]
              }}
            }}"#
        )
    };
    let core_ok = r#"{"name": "patio_verify", "pkg": "pv-id", "dep_kinds": [{"kind": null}]}"#;

    // Valid baseline: zero-dep patio-verify, one-way patiocnc-core -> patio-verify.
    assert!(check_metadata_graph(&make("", "", core_ok, "", "")).is_ok());

    // 1. Direct normal dependency patio-verify -> patiocnc-core.
    let direct_core = make(
        r#"{"name": "patiocnc-core", "kind": null}"#,
        r#"{"name": "patiocnc_core", "pkg": "core-id", "dep_kinds": [{"kind": null}]}"#,
        core_ok,
        "",
        "",
    );
    let err = check_metadata_graph(&direct_core).unwrap_err().join("\n");
    assert!(err.contains("patiocnc-core"), "{err}");

    // 2. Transitive dependency patio-verify -> helper -> patiocnc-core.
    let transitive_core = make(
        r#"{"name": "helper", "kind": null}"#,
        r#"{"name": "helper", "pkg": "helper-id", "dep_kinds": [{"kind": null}]}"#,
        core_ok,
        r#", {"id": "helper-id", "name": "helper", "dependencies": [{"name": "patiocnc-core", "kind": null}]}"#,
        r#", {"id": "helper-id", "dependencies": ["core-id"], "deps": [{"name": "patiocnc_core", "pkg": "core-id", "dep_kinds": [{"kind": null}]}]}"#,
    );
    let err = check_metadata_graph(&transitive_core)
        .unwrap_err()
        .join("\n");
    assert!(
        err.contains("transitively reaches forbidden crate `patiocnc-core`"),
        "{err}"
    );

    // 3. Forbidden dev-dependency on patiocnc-core.
    let dev_core = make(
        r#"{"name": "patiocnc-core", "kind": "dev"}"#,
        r#"{"name": "patiocnc_core", "pkg": "core-id", "dep_kinds": [{"kind": "dev"}]}"#,
        core_ok,
        "",
        "",
    );
    let err = check_metadata_graph(&dev_core).unwrap_err().join("\n");
    assert!(
        err.contains("dev") && err.contains("patiocnc-core"),
        "{err}"
    );

    // 4. Forbidden build-dependency on rhai.
    let build_rhai = make(
        r#"{"name": "rhai", "kind": "build"}"#,
        r#"{"name": "rhai", "pkg": "rhai-id", "dep_kinds": [{"kind": "build"}]}"#,
        core_ok,
        r#", {"id": "rhai-id", "name": "rhai", "dependencies": []}"#,
        r#", {"id": "rhai-id", "dependencies": [], "deps": []}"#,
    );
    let err = check_metadata_graph(&build_rhai).unwrap_err().join("\n");
    assert!(err.contains("build") && err.contains("rhai"), "{err}");

    // 5. Forbidden post/geometry crates (toml, i_overlay).
    for crate_name in ["toml", "i_overlay"] {
        let forbidden = make(
            &format!(r#"{{"name": "{crate_name}", "kind": null}}"#),
            &format!(
                r#"{{"name": "{crate_name}", "pkg": "{crate_name}-id", "dep_kinds": [{{"kind": null}}]}}"#
            ),
            core_ok,
            &format!(
                r#", {{"id": "{crate_name}-id", "name": "{crate_name}", "dependencies": []}}"#
            ),
            &format!(r#", {{"id": "{crate_name}-id", "dependencies": [], "deps": []}}"#),
        );
        let err = check_metadata_graph(&forbidden).unwrap_err().join("\n");
        assert!(err.contains(crate_name), "{err}");
    }

    // 6. Arbitrary external dependency violates zero-dependency invariant.
    let arbitrary = make(
        r#"{"name": "some-helper", "kind": null}"#,
        r#"{"name": "some_helper", "pkg": "helper-id", "dep_kinds": [{"kind": null}]}"#,
        core_ok,
        r#", {"id": "helper-id", "name": "some-helper", "dependencies": []}"#,
        r#", {"id": "helper-id", "dependencies": [], "deps": []}"#,
    );
    let err = check_metadata_graph(&arbitrary).unwrap_err().join("\n");
    assert!(err.contains("zero-dependency"), "{err}");

    // 7. Missing or dev-only one-way edge patiocnc-core -> patio-verify.
    let missing_edge = make("", "", "", "", "");
    let err = check_metadata_graph(&missing_edge).unwrap_err().join("\n");
    assert!(err.contains("normal dependency on patio-verify"), "{err}");
    let dev_only_core = make(
        "",
        "",
        r#"{"name": "patio_verify", "pkg": "pv-id", "dep_kinds": [{"kind": "dev"}]}"#,
        "",
        "",
    );
    let err = check_metadata_graph(&dev_only_core).unwrap_err().join("\n");
    assert!(err.contains("normal dependency on patio-verify"), "{err}");

    // 8. Missing patio-verify workspace member.
    let missing_pkg = r#"{"workspace_members": ["core-id"], "packages": [{"id": "core-id", "name": "patiocnc-core", "dependencies": []}], "resolve": {"nodes": []}}"#;
    let err = check_metadata_graph(missing_pkg).unwrap_err().join("\n");
    assert!(err.contains("patio-verify"), "{err}");

    // 9. Manifest-only optional/target-gated dependency (not in resolve deps).
    let manifest_only = make(
        r#"{"name": "rhai", "kind": null, "optional": true, "target": "cfg(windows)"}"#,
        "",
        core_ok,
        "",
        "",
    );
    let err = check_metadata_graph(&manifest_only).unwrap_err().join("\n");
    assert!(
        err.contains("manifest declares forbidden normal dependency `rhai`"),
        "{err}"
    );

    // 10. Transitive cycle (patio-verify -> a -> b -> a) terminates cleanly and still rejects.
    let cyclic = make(
        r#"{"name": "crate-a", "kind": null}"#,
        r#"{"name": "crate_a", "pkg": "a-id", "dep_kinds": [{"kind": null}]}"#,
        core_ok,
        r#", {"id": "a-id", "name": "crate-a", "dependencies": []}, {"id": "b-id", "name": "crate-b", "dependencies": []}"#,
        r#", {"id": "a-id", "dependencies": ["b-id"], "deps": [{"name": "crate_b", "pkg": "b-id", "dep_kinds": [{"kind": null}]}]}, {"id": "b-id", "dependencies": ["a-id"], "deps": [{"name": "crate_a", "pkg": "a-id", "dep_kinds": [{"kind": null}]}]}"#,
    );
    let err = check_metadata_graph(&cyclic).unwrap_err().join("\n");
    assert!(
        err.contains("crate-a") && err.contains("zero-dependency"),
        "{err}"
    );

    // 11. Renamed forbidden dependency (`rename: "sneaky"`).
    let renamed = make(
        r#"{"name": "patiocnc-core", "rename": "sneaky", "kind": null}"#,
        r#"{"name": "sneaky", "pkg": "core-id", "dep_kinds": [{"kind": null}]}"#,
        core_ok,
        "",
        "",
    );
    let err = check_metadata_graph(&renamed).unwrap_err().join("\n");
    assert!(err.contains("patiocnc-core"), "{err}");

    // 12. Malformed JSON and truncated/non-array `dependencies` field fail closed.
    assert!(check_metadata_graph("{not valid json").is_err());
    let missing_deps_arr = r#"{
      "workspace_members": ["pv-id", "core-id"],
      "packages": [
        {"id": "pv-id", "name": "patio-verify"},
        {"id": "core-id", "name": "patiocnc-core", "dependencies": []}
      ],
      "resolve": {"nodes": [
        {"id": "pv-id", "dependencies": [], "deps": []},
        {"id": "core-id", "dependencies": [], "deps": [{"name": "patio_verify", "pkg": "pv-id", "dep_kinds": [{"kind": null}]}]}
      ]}
    }"#;
    let err = check_metadata_graph(missing_deps_arr)
        .unwrap_err()
        .join("\n");
    assert!(err.contains("missing `dependencies` array"), "{err}");
}
