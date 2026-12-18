//! The independence rule (`docs/architecture/cam.md`): `verify`, `replay` and `crosscheck` read the final G-code text and share no code with
//! `toolpath` or the posts, so a mistake in the generator or a post cannot hide itself in the check or the 3D preview. This test reads
//! their source and fails on any path into `crate::toolpath` or `crate::post`, naming the file and the line: in a `use` line, inside a
//! `use crate::{…}` group, or written out in the code (`crate::toolpath::num(…)`). The names the crate root re-exports from either module
//! (`crate::generate`, `crate::Output`, read from `src/lib.rs`) count as paths into it. Comments and the text of strings are not code.
//!
//! What they may use: `crosscheck` gets the program's events (`crate::program`) and reads with `verify`; `replay` builds the move record
//! from `moves`, which is checked here too, so that neutral module stays free of both.

/// The files that read the text on their own, and the neutral module they build on.
const READERS: [&str; 8] = [
    "crates/patio-verify/src/verify.rs",
    "crates/patio-verify/src/replay.rs",
    "crates/patio-verify/src/crosscheck.rs",
    "crates/patio-verify/src/moves.rs",
    "crates/patio-verify/src/summary.rs",
    // core's facades over them: inside core `crate::toolpath` exists, so here the scan has teeth
    "src/verify.rs",
    "src/replay.rs",
    "src/crosscheck.rs",
];
/// The modules they must not reach.
const FORBIDDEN: [&str; 2] = ["toolpath", "post"];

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

/// Every path in `code` (already through `code_only`) that starts `crate::` and goes on with one of `names`, directly or as an item
/// of a `crate::{…}` group: (byte position, the name).
fn crate_paths(code: &str, names: &[String]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(k) = code[from..].find("crate") {
        let pos = from + k;
        from = pos + 5;
        if code[..pos].chars().next_back().is_some_and(ident)
            || code[pos + 5..].chars().next().is_some_and(ident)
        {
            continue;
        }
        let rest = &code[pos + 5..];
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

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_readers_reach_neither_the_generator_nor_the_posts() {
    let reexports = root_reexports(&std::fs::read_to_string(root().join("src/lib.rs")).unwrap());
    let mut bad = Vec::new();
    for reader in READERS {
        let path = root().join(reader);
        assert!(
            path.is_file(),
            "{reader}: not found (renamed? update READERS)"
        );
        for f in rust_files(&path) {
            let file = f.strip_prefix(root()).unwrap().display().to_string();
            let src = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(
                src.contains("fn ") || src.contains("struct "),
                "{file} holds no code: is READERS out of date?"
            );
            for (line, text) in violations(&src, &reexports) {
                bad.push(format!("{file}:{line}: {text}"));
            }
        }
    }
    assert!(bad.is_empty(),
        "these read the G-code text on their own and must share no code with `toolpath` or the posts (docs/architecture/cam.md, the independence \
         rule); write what they need in the module itself, or move plain data to a neutral module such as `moves`:\n{}", bad.join("\n"));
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
/// into a submodule stays checked: `crates/patio-verify/src/verify.rs` also reads `crates/patio-verify/src/verify/tests.rs`. Test files are read too, under the same rule.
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
