//! `patio-gcode` as a person runs it: `--machine <folder>`, `-o` with and without an extension, the post's line ending,
//! `--check-post`, and the errors: on stderr, exit code 1, and no file written.
use patiocnc_core::machines::{machine_json, MACHINE_JSON};
use patiocnc_core::model::Machine;
use patiocnc_core::post::{Dialect, Post};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::common::vcarve_clamps;

#[test]
fn malformed_vcarve_clamp_cannot_hide_a_valid_obstruction() {
    let mut f = vcarve_clamps::project(false);
    vcarve_clamps::block_entry(&mut f);
    assert_vcarve_clamp_refusal(&f, "entry-clamp", "clamp 1");
    vcarve_clamps::append_invalid(&mut f);
    assert_vcarve_clamp_refusal(&f, "mixed-clamps", "clamp 2");
}

#[test]
fn a_clamp_crossing_a_vbit_cut_blocks_cli_export() {
    let mut f = vcarve_clamps::project(false);
    vcarve_clamps::block_lateral_cut(&mut f, false);
    assert_vcarve_clamp_refusal(&f, "vbit-cut-clamp", "clamp 1 during V-bit machining");
}

#[test]
fn a_clamp_crossing_a_flat_clearing_cut_blocks_cli_export() {
    let mut f = vcarve_clamps::project(true);
    vcarve_clamps::block_lateral_cut(&mut f, true);
    assert_vcarve_clamp_refusal(&f, "flat-cut-clamp", "clamp 1 during flat clearing");
}

fn assert_vcarve_clamp_refusal(
    f: &patiocnc_core::model::ProjectFile,
    name: &str,
    diagnostic: &str,
) {
    let dir = temp(name);
    let input = dir.join("input.project.json");
    let output = dir.join("out.nc");
    fs::write(&input, patiocnc_core::save_project(f).unwrap()).unwrap();
    let args = [input.to_str().unwrap(), "-o", output.to_str().unwrap()];
    let result = run(&args, &dir);
    let error = stderr(&result);
    assert_eq!(result.status.code(), Some(1), "{error}");
    assert!(error.contains(diagnostic), "{error}");
    assert!(!output.exists());
    assert!(result.stdout.is_empty());
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn project(name: &str) -> String {
    root()
        .join("tests/data")
        .join(format!("{name}.project.json"))
        .display()
        .to_string()
}

/// A fresh, empty folder of its own for one test.
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patio-cli-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Runs the CLI with an empty config dir of its own (nothing from the machine running the tests).
fn run(args: &[&str], cfg: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .args(args)
        .env("PATIOCNC_CONFIG_DIR", cfg)
        .output()
        .unwrap()
}
fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[cfg(target_os = "linux")]
#[test]
fn failed_stdout_is_an_export_error() {
    let cfg = temp("full-stdout");
    let input = project("outside_holes");
    for args in [vec![input.as_str()], vec!["--check-post", "builtin:grbl"]] {
        let result = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
            .args(&args)
            .env("PATIOCNC_CONFIG_DIR", &cfg)
            .stdout(
                fs::OpenOptions::new()
                    .write(true)
                    .open("/dev/full")
                    .unwrap(),
            )
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(1),
            "{args:?}: {}",
            stderr(&result)
        );
        assert!(
            stderr(&result).contains("cannot write"),
            "{}",
            stderr(&result)
        );
    }
    fs::remove_dir_all(cfg).unwrap();
}

fn files_in(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// A machine folder: the project's own machine with this post, and these post files.
fn machine_folder(dir: &Path, project_file: &str, post: &str, files: &[(&str, &str)]) {
    fs::create_dir_all(dir).unwrap();
    let d = patiocnc_core::load_project(&fs::read_to_string(project_file).unwrap())
        .unwrap()
        .data;
    let mut m = Machine {
        post: Some(post.into()),
        ..d.machine.unwrap_or_default()
    };
    // a machine folder without a safe Z is refused
    m.safe = m.safe.or(Some(d.job.safe));
    fs::write(dir.join(MACHINE_JSON), machine_json(&m)).unwrap();
    for (n, t) in files {
        fs::write(dir.join(n), t).unwrap();
    }
}

#[test]
fn invalid_defaults_and_extensions_fail_lint_and_export_without_writing() {
    let t = temp("invalid-default-extension");
    let folder = t.join("machine");
    let out = t.join("out");
    fs::create_dir_all(&out).unwrap();
    let multiline = Dialect::Grbl
        .source()
        .replace("comments = \"paren\"", "comments = \"semicolon\"")
        .replace(
            "[properties]",
            "[properties]\nnote = { type = \"text\", default = \"hello\\nG0 X999\" }",
        )
        .replace(
            "on_section_tool = \"(Tool: {tool.name|comment})\"",
            "on_section_tool = \"({prop.note})\"",
        );
    let bad_extension = Dialect::Grbl
        .source()
        .replace("extension = \"nc\"", "extension = \"../tap\"");
    for (src, problem) in [
        (&multiline, "`note` has more than one line"),
        (&bad_extension, "extension must be a file suffix"),
    ] {
        machine_folder(
            &folder,
            &project("outside_holes"),
            "local",
            &[("post.toml", src)],
        );
        for args in [
            vec!["--check-post".to_string(), folder.display().to_string()],
            vec![
                project("outside_holes"),
                "--machine".into(),
                folder.display().to_string(),
                "-o".into(),
                out.join("job").display().to_string(),
            ],
        ] {
            let o = run(&args.iter().map(String::as_str).collect::<Vec<_>>(), &t);
            assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
            assert!(stderr(&o).contains(problem), "{}", stderr(&o));
            assert!(
                o.stdout.is_empty() && files_in(&out).is_empty(),
                "no program or file on failure"
            );
        }
    }
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn exported_summary_obeys_the_posts_comment_style_and_line_ending() {
    let t = temp("comment-style");
    let folder = t.join("machine");
    for style in ["none", "semicolon"] {
        let src = Dialect::Grbl
            .source()
            .replace("comments = \"paren\"", &format!("comments = \"{style}\""))
            .replace("line_ending = \"lf\"", "line_ending = \"crlf\"");
        machine_folder(
            &folder,
            &project("outside_holes"),
            "local",
            &[("post.toml", &src)],
        );
        let path = t.join(format!("{style}.nc"));
        let o = run(
            &[
                &project("outside_holes"),
                "--machine",
                folder.to_str().unwrap(),
                "-o",
                path.to_str().unwrap(),
            ],
            &t,
        );
        assert!(o.status.success(), "{}", stderr(&o));
        let text = fs::read_to_string(path).unwrap();
        assert!(
            !text.contains(['(', ')']),
            "{style}: no parenthesized header"
        );
        assert!(text.ends_with("\r\n") && !text.replace("\r\n", "").contains(['\r', '\n']));
        assert_eq!(
            text.starts_with("; Summary, written by PatioCNC\r\n"),
            style == "semicolon"
        );
        if style == "none" {
            assert!(!text.contains("Summary") && !text.contains(';'));
        }
    }
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn a_copy_of_a_built_in_as_the_machines_own_post_writes_the_same_bytes() {
    let t = temp("same");
    let cfg = t.join("cfg");
    fs::create_dir_all(&cfg).unwrap();
    for name in ["two_ops_toolchange", "pocket_island", "rack_two_tools"] {
        let p = project(name);
        let builtin = run(
            &[
                &p,
                "-o",
                t.join(format!("{name}-builtin.nc")).to_str().unwrap(),
            ],
            &cfg,
        );
        assert!(builtin.status.success(), "{}", stderr(&builtin));
        // the project's machine with its own post: a copy of the built-in it uses
        let d = patiocnc_core::load_project(&fs::read_to_string(&p).unwrap())
            .unwrap()
            .data;
        let key = patiocnc_core::post::machine::choice(
            d.machine.as_ref().and_then(|m| m.post.as_deref()),
        );
        let src = match key {
            patiocnc_core::post::machine::PostChoice::Builtin(d) => d.source(),
            _ => unreachable!(),
        };
        let folder = t.join(format!("{name}-machine"));
        machine_folder(&folder, &p, "local", &[("post.toml", src)]);
        let local = run(
            &[
                &p,
                "--machine",
                folder.to_str().unwrap(),
                "-o",
                t.join(format!("{name}-local.nc")).to_str().unwrap(),
            ],
            &cfg,
        );
        assert!(local.status.success(), "{}", stderr(&local));
        assert_eq!(
            fs::read(t.join(format!("{name}-local.nc"))).unwrap(),
            fs::read(t.join(format!("{name}-builtin.nc"))).unwrap(),
            "{name}"
        );
        assert_eq!(stderr(&local), stderr(&builtin), "{name}: the same notes");
    }
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn a_missing_or_broken_post_stops_with_its_reason_and_writes_nothing() {
    let t = temp("missing");
    let out = t.join("out");
    fs::create_dir_all(&out).unwrap();
    // a project whose machine has its own post, but the project carries no copy of it
    let mut p: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project("two_ops_toolchange")).unwrap()).unwrap();
    p["data"]["machine"]["post"] = "local".into();
    let pf = t.join("local.project.json");
    fs::write(&pf, p.to_string()).unwrap();
    let o = run(
        &[
            pf.to_str().unwrap(),
            "-o",
            out.join("job.nc").to_str().unwrap(),
        ],
        &t,
    );
    assert_eq!(o.status.code(), Some(1));
    let e = stderr(&o);
    assert!(
        e.starts_with("error: machine \"My CNC machine\" uses its own post")
            && e.contains("carries no copy")
            && e.contains("--machine"),
        "{e}"
    );
    assert!(
        o.stdout.is_empty() && files_in(&out).is_empty(),
        "no file written"
    );
    // --machine on a folder whose post does not load: the machine, the folder, the file, the line and the fix
    let folder = t.join("tx35");
    machine_folder(
        &folder,
        &project("two_ops_toolchange"),
        "local",
        &[(
            "post.toml",
            "[post]\nformat_version = 1\nname = \"TX\"\n[caps]\narcs = \"spiral\"\n",
        )],
    );
    let o = run(
        &[
            &project("two_ops_toolchange"),
            "--machine",
            folder.to_str().unwrap(),
            "-o",
            out.join("job.nc").to_str().unwrap(),
        ],
        &t,
    );
    assert_eq!(o.status.code(), Some(1));
    let e = stderr(&o);
    assert!(
        e.contains(&format!(
            "machine \"My CNC machine\" (folder {}): its post does not load: {}/post.toml:5:",
            folder.display(),
            folder.display()
        )) && e.contains("unknown variant"),
        "{e}"
    );
    assert!(files_in(&out).is_empty());
    // a folder with its own post but no post.toml: noted when read, an error at the export
    let empty = t.join("empty");
    machine_folder(&empty, &project("two_ops_toolchange"), "local", &[]);
    let o = run(
        &[
            &project("two_ops_toolchange"),
            "--machine",
            empty.to_str().unwrap(),
            "-o",
            out.join("job.nc").to_str().unwrap(),
        ],
        &t,
    );
    let e = stderr(&o);
    assert!(
        o.status.code() == Some(1) && e.contains("has no post.toml") && e.contains("error: "),
        "{e}"
    );
    assert!(files_in(&out).is_empty());
    // not a machine folder, not a project, a wrong option
    let o = run(
        &[
            &project("two_ops_toolchange"),
            "--machine",
            out.to_str().unwrap(),
        ],
        &t,
    );
    assert!(
        o.status.code() == Some(1) && stderr(&o).contains("no machine.json"),
        "{}",
        stderr(&o)
    );
    let o = run(&[t.join("nope.json").to_str().unwrap()], &t);
    assert!(
        o.status.code() == Some(1) && stderr(&o).starts_with("error: cannot read"),
        "{}",
        stderr(&o)
    );
    assert_eq!(
        run(&[&project("two_ops_toolchange"), "--frobnicate"], &t)
            .status
            .code(),
        Some(2)
    );
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn the_file_gets_the_posts_extension_and_line_ending() {
    let t = temp("ending");
    // -o without an extension: the post's (a built-in: .nc), with the same bytes as -o job.nc
    let o = run(
        &[
            &project("two_ops_toolchange"),
            "-o",
            t.join("job").to_str().unwrap(),
        ],
        &t,
    );
    assert!(o.status.success(), "{}", stderr(&o));
    let lf = fs::read_to_string(t.join("job.nc")).unwrap();
    assert!(
        !lf.contains('\r')
            && !lf.ends_with('\n')
            && lf.starts_with("(Summary, written by PatioCNC)")
    );
    // stdout: the same text with a newline for the terminal
    let o = run(&[&project("two_ops_toolchange")], &t);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).into_owned(),
        format!("{lf}\n")
    );
    // a post with its own extension and CRLF: every line ends with CRLF, the summary header included
    let src = Dialect::Grbl
        .source()
        .replace("extension = \"nc\"", "extension = \"tap\"")
        .replace("line_ending = \"lf\"", "line_ending = \"crlf\"");
    let folder = t.join("crlf");
    machine_folder(
        &folder,
        &project("two_ops_toolchange"),
        "local",
        &[("post.toml", &src)],
    );
    let o = run(
        &[
            &project("two_ops_toolchange"),
            "--machine",
            folder.to_str().unwrap(),
            "-o",
            t.join("job2").to_str().unwrap(),
        ],
        &t,
    );
    assert!(o.status.success(), "{}", stderr(&o));
    let crlf = fs::read_to_string(t.join("job2.tap")).unwrap();
    assert!(
        crlf.ends_with("M2\r\n")
            && !crlf.replace("\r\n", "").contains('\n')
            && !crlf.replace("\r\n", "").contains('\r'),
        "CRLF on every line"
    );
    assert_eq!(
        crlf,
        lf.lines().map(|l| format!("{l}\r\n")).collect::<String>(),
        "the same lines"
    );
    // an extension given is kept
    let o = run(
        &[
            &project("two_ops_toolchange"),
            "--machine",
            folder.to_str().unwrap(),
            "-o",
            t.join("job3.gcode").to_str().unwrap(),
        ],
        &t,
    );
    assert!(o.status.success() && t.join("job3.gcode").exists());
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn check_post_prints_the_test_program_or_where_the_post_is_wrong() {
    let t = temp("check");
    for d in Dialect::ALL {
        let o = run(&["--check-post", &d.post_ref()], &t);
        assert!(o.status.success(), "{}", stderr(&o));
        let r = patiocnc_core::post::check::check_post(&d.post_ref(), patiocnc_core::Units::Metric)
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&o.stdout).into_owned(),
            format!("{}\n", r.program.join("\n")),
            "{d:?}"
        );
        assert!(
            stderr(&o).starts_with(patiocnc_core::post::builtin(d).name()),
            "{}",
            stderr(&o)
        );
        assert!(run(&["--check-post", &d.post_ref(), "--imperial"], &t)
            .status
            .success());
    }
    // the GRBL test program of docs/posts/authoring.md
    let doc = fs::read_to_string(root().join("docs/posts/authoring.md")).unwrap();
    let o = run(&["--check-post", "builtin:grbl"], &t);
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(
        doc.contains(&format!("```\n{text}```")),
        "docs/posts/authoring.md shows what --check-post builtin:grbl writes:\n{text}"
    );
    // a broken package: the file, the line and the fix, exit 1, nothing on stdout
    let broken = t.join("broken");
    fs::create_dir_all(&broken).unwrap();
    let manifest = broken.join("post.toml");
    fs::write(
        &manifest,
        "[post]\nformat_version = 1\nname = \"B\"\n[templates]\non_dwell = \"G4 P{P}\"\n",
    )
    .unwrap();
    for target in [&broken, &manifest] {
        let o = run(&["--check-post", target.to_str().unwrap()], &t);
        let e = stderr(&o);
        assert_eq!(o.status.code(), Some(1));
        assert!(
            e.contains(&format!("{}:5:", manifest.display())) && e.contains("write {P}"),
            "{e}"
        );
        assert!(o.stdout.is_empty());
    }
    // a machine folder: its own post with the machine's property values (a mistyped one is named)
    let folder = t.join("machine");
    let mut m = Machine {
        name: "Shop".into(),
        post: Some("local".into()),
        ..Machine::default()
    };
    m.post_props.insert(
        "line_numbers".into(),
        patiocnc_core::post::PropValue::Bool(true),
    );
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(MACHINE_JSON), machine_json(&m)).unwrap();
    fs::write(folder.join("post.toml"), Dialect::Grbl.source()).unwrap();
    let o = run(&["--check-post", folder.to_str().unwrap()], &t);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(String::from_utf8_lossy(&o.stdout)
        .into_owned()
        .starts_with("N10 (PatioCNC - test program)"));
    assert!(
        stderr(&o).contains("property line_numbers = false, the machine's: true"),
        "{}",
        stderr(&o)
    );
    m.post_props.insert(
        "line_numbres".into(),
        patiocnc_core::post::PropValue::Bool(true),
    );
    fs::write(folder.join(MACHINE_JSON), machine_json(&m)).unwrap();
    let o = run(&["--check-post", folder.to_str().unwrap()], &t);
    assert!(
        o.status.code() == Some(1)
            && stderr(&o).contains("`line_numbres` is not a property of the post \"GRBL\""),
        "{}",
        stderr(&o)
    );
    // a user post writes mm only
    let o = run(
        &[
            "--check-post",
            broken.parent().unwrap().join("machine").to_str().unwrap(),
            "--imperial",
        ],
        &t,
    );
    assert!(
        o.status.code() == Some(1) && stderr(&o).contains("millimetres only"),
        "{}",
        stderr(&o)
    );
    assert_eq!(
        run(&["--check-post", "builtin:fanuc"], &t).status.code(),
        Some(1)
    );
    let _ = fs::remove_dir_all(&t);
}

/// The length of the cut and the clamp in the way are said in the units of the program, each once.
#[test]
fn what_the_export_says_is_in_the_units_of_the_program() {
    let t = temp("said-in-units");
    let mut f =
        patiocnc_core::load_project(&fs::read_to_string(project("two_ops_toolchange")).unwrap())
            .unwrap();
    let [x0, y0, ..] = patiocnc_core::shapes::bbox(&f.data.loops[0]).unwrap();
    f.data.clamps = vec![patiocnc_core::model::Clamp {
        x: x0,
        y: y0,
        w: 10.0,
        h: 10.0,
        height: 30.0,
    }];
    let input = t.join("clamp.project.json");
    fs::write(&input, patiocnc_core::save_project(&f).unwrap()).unwrap();
    let said = |units: Option<&str>| {
        let mut args = vec![input.to_str().unwrap()];
        args.extend(units);
        stderr(&run(&args, &t))
    };
    let cut = |all: &str, unit: &str| -> f64 {
        let line = all
            .lines()
            .find(|l| l.contains(" lines, cutting "))
            .unwrap();
        let after = line.split_once("cutting ").unwrap().1;
        let (v, rest) = after.split_once(' ').unwrap();
        assert!(rest.starts_with(&format!("{unit}, ")), "{line}");
        v.parse().unwrap()
    };
    let (mm, inch) = (said(None), said(Some("--imperial")));
    assert!((cut(&mm, "mm") / 25.4 - cut(&inch, "in")).abs() < 0.1);
    let clamp = mm.lines().find(|l| l.contains("runs into")).unwrap();
    assert!(
        clamp.contains(") runs into clamp 1. Move the clamp"),
        "{clamp}"
    );
    assert!(!clamp.contains("hits"), "{clamp}");
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn a_projects_copy_that_differs_from_the_installed_post_is_noted() {
    let t = temp("installed");
    let cfg = t.join("cfg");
    // the installed machine has its own post (a GRBL copy named "Shop A")
    let src = |name: &str| {
        Dialect::Grbl
            .source()
            .replace("name = \"GRBL\"", &format!("name = \"{name}\""))
    };
    let mut m = Machine {
        name: "Shop".into(),
        post: Some("local".into()),
        ..Machine::default()
    };
    m.id = "shop".into();
    let dir = cfg.join("machines/shop");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(MACHINE_JSON), machine_json(&m)).unwrap();
    fs::write(dir.join("post.toml"), src("Shop A")).unwrap();
    // the project carries another version ("Shop B")
    let mut d =
        patiocnc_core::load_project(&fs::read_to_string(project("two_ops_toolchange")).unwrap())
            .unwrap();
    let mut copy = m.clone();
    copy.post_package = Some(patiocnc_core::model::PostPackage::new(
        "machines/shop",
        [("post.toml".to_string(), src("Shop B"))].into(),
    ));
    patiocnc_core::machines::apply_to_project(&mut d.data, &copy);
    let pf = t.join("p.project.json");
    fs::write(&pf, patiocnc_core::save_project(&d).unwrap()).unwrap();
    let o = run(
        &[
            pf.to_str().unwrap(),
            "-o",
            t.join("job.nc").to_str().unwrap(),
        ],
        &cfg,
    );
    assert!(o.status.success(), "{}", stderr(&o));
    let e = stderr(&o);
    assert!(
        e.contains("note: machine \"Shop\": this project's copy of its post")
            && e.contains("machines/shop"),
        "{e}"
    );
    assert!(
        fs::read_to_string(t.join("job.nc"))
            .unwrap()
            .contains("(PatioCNC - Shop B)"),
        "the project's copy is used"
    );
    // An installed built-in can retain exactly the files in the project's local copy: that is still a different selected post.
    fs::write(dir.join("post.toml"), src("Shop B")).unwrap();
    m.post = Some("builtin:mach".into());
    fs::write(dir.join(MACHINE_JSON), machine_json(&m)).unwrap();
    let o = run(
        &[
            pf.to_str().unwrap(),
            "-o",
            t.join("job-after-switch.nc").to_str().unwrap(),
        ],
        &cfg,
    );
    assert!(
        o.status.success() && stderr(&o).contains("post builtin:mach, hash none"),
        "{}",
        stderr(&o)
    );
    assert_eq!(
        fs::read(t.join("job.nc")).unwrap(),
        fs::read(t.join("job-after-switch.nc")).unwrap(),
        "the project's local post is still used"
    );
    let _ = fs::remove_dir_all(&t);
    let _ = patiocnc_core::post::builtin(Dialect::Grbl).name();
}

#[test]
fn an_old_project_says_so_and_writes_nothing_until_a_machine_is_given() {
    let cfg = temp("old-project");
    let old = root()
        .join("tests/fixtures/old-project/rack_two_tools-v0.7.6.project.json")
        .display()
        .to_string();
    let out = cfg.join("out.nc");
    let o = run(&[&old, "-o", out.to_str().unwrap()], &cfg);
    let e = stderr(&o);
    assert_eq!(o.status.code(), Some(1), "{e}");
    assert!(e.contains("note: This project was made with an older version of PutiaCNC: choose its machine again"), "{e}");
    assert!(
        e.contains("error: ") && e.contains("its post \"mach\" is not a post of this PatioCNC"),
        "{e}"
    );
    assert!(!out.exists(), "nothing written");
    // the upstream app's GRBL project ("post": ""): the same, never GRBL by default
    let grbl = root()
        .join("tests/fixtures/old-project/slow_inlay-v0.7.0.project.json")
        .display()
        .to_string();
    let o = run(&[&grbl], &cfg);
    assert!(
        o.status.code() == Some(1)
            && o.stdout.is_empty()
            && stderr(&o).contains("its post \"\" is not a post"),
        "{}",
        stderr(&o)
    );
    // with a machine folder it exports: the same bytes as the current project on that machine
    let dir = cfg.join("mach");
    machine_folder(&dir, &project("rack_two_tools"), "builtin:mach", &[]);
    let o = run(
        &[
            &old,
            "--machine",
            dir.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        &cfg,
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(!stderr(&o).contains("older version"));
    let cur = cfg.join("cur.nc");
    assert_eq!(
        run(
            &[
                &project("rack_two_tools"),
                "--machine",
                dir.to_str().unwrap(),
                "-o",
                cur.to_str().unwrap()
            ],
            &cfg
        )
        .status
        .code(),
        Some(0)
    );
    assert_eq!(fs::read(&out).unwrap(), fs::read(&cur).unwrap());
    let _ = fs::remove_dir_all(&cfg);
}

#[test]
fn scripted_post_travels_with_the_machine_archive_and_project() {
    use patiocnc_core::{load_project, machines, post::check::check_machine, save_project, Units};

    let t = temp("rhai-snapshot");
    let folder = t.join("machine");
    let config = t.join("config");
    let input = project("two_ops_toolchange");
    let script = r#"
fn on_open(event, ctx) {
    block("{units} G90 G17 G94 {wcs}");
    comment("script from snapshot");
    warning("script rendered");
}
"#;
    let manifest = Dialect::Grbl.source();
    machine_folder(
        &folder,
        &input,
        "local",
        &[("post.toml", manifest), ("post.rhai", script)],
    );
    let script_path = folder.join("post.rhai");
    let label = folder.to_str().unwrap();
    let (machine, _) = machines::read_folder(&folder, label).unwrap();
    let archive = machines::export_folder(&folder).unwrap();
    let mut list = machines::Machines::default();
    let preview = machines::preview_import(&archive, &list).unwrap();
    assert!(
        preview.post_error.is_none() && preview.files.iter().any(|f| f == "post.rhai"),
        "{preview:?}"
    );
    let imported = machines::Store::none()
        .import(&mut list, &archive, "scripted")
        .unwrap();
    let restored = list.get(&imported.id).unwrap().clone();
    assert_eq!(
        restored.post_package.as_ref().unwrap().hash,
        machine.post_package.as_ref().unwrap().hash
    );

    // Check the machine folder, standalone package folder, and path to the manifest.
    let package = t.join("package");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("post.toml"), manifest).unwrap();
    fs::write(package.join("post.rhai"), script).unwrap();
    for target in [&folder, &package, &package.join("post.toml")] {
        let o = run(&["--check-post", target.to_str().unwrap()], &config);
        assert!(o.status.success(), "{}", stderr(&o));
        assert!(String::from_utf8_lossy(&o.stdout).contains("(script from snapshot)"));
        assert!(stderr(&o).contains("note: script rendered"));
    }
    let from_folder = run(&[&input, "--machine", label], &config);
    assert!(from_folder.status.success(), "{}", stderr(&from_folder));
    assert!(String::from_utf8_lossy(&from_folder.stdout).contains("(script from snapshot)"));
    assert!(stderr(&from_folder).contains("note: script rendered"));

    let broken = "\nfn on_open(event) {}";
    fs::write(&script_path, broken).unwrap();
    let err = machines::export_folder(&folder).unwrap_err();
    assert!(err.contains("post.rhai:2"), "{err}");
    let bad_archive = machines::zip_files(
        &[
            (MACHINE_JSON.into(), machine_json(&machine)),
            ("post.toml".into(), manifest.into()),
            ("post.rhai".into(), broken.into()),
        ]
        .into(),
    )
    .unwrap();
    let preview = machines::preview_import(&bad_archive, &machines::Machines::default()).unwrap();
    assert!(preview.post_error.unwrap().contains("post.rhai:2"));
    let bad = machines::Store::none()
        .import(&mut list, &bad_archive, "broken")
        .unwrap();
    assert!(
        bad.notes
            .iter()
            .any(|n| n.contains("post.rhai:2") && n.contains("Fix post.rhai")),
        "{bad:?}"
    );
    let o = run(&["--check-post", label], &config);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(stderr(&o).contains("post.rhai:2") && o.stdout.is_empty());

    fs::remove_dir_all(&folder).unwrap();
    let checked = check_machine(&restored, label, Units::Metric).unwrap();
    assert!(checked
        .program
        .iter()
        .any(|l| l == "(script from snapshot)"));
    let mut proj = load_project(&fs::read_to_string(&input).unwrap()).unwrap();
    machines::apply_to_project(&mut proj.data, &restored);
    let packaged = t.join("snapshot.project.json");
    fs::write(&packaged, save_project(&proj).unwrap()).unwrap();
    let from_project = run(&[packaged.to_str().unwrap()], &config);
    assert!(from_project.status.success(), "{}", stderr(&from_project));
    assert_eq!(from_project.stdout, from_folder.stdout);
    assert_eq!(stderr(&from_project), stderr(&from_folder));

    // The script is covered by the same snapshot hash as the manifest.
    proj.data
        .machine
        .as_mut()
        .unwrap()
        .post_package
        .as_mut()
        .unwrap()
        .files
        .insert("post.rhai".into(), broken.into());
    fs::write(&packaged, save_project(&proj).unwrap()).unwrap();
    let o = run(&[packaged.to_str().unwrap()], &config);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(stderr(&o).contains("no longer match their hash") && o.stdout.is_empty());
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn scripted_export_failure_keeps_stdout_and_destination_clear() {
    let t = temp("rhai-render-error");
    let folder = t.join("machine");
    let out = t.join("out");
    fs::create_dir(&out).unwrap();
    let input = project("two_ops_toolchange");
    let script = r#"fn on_close(event, ctx) {
    block("G0 {X:park} {Y:park}");
    error("program end rejected by script");
}"#;
    machine_folder(
        &folder,
        &input,
        "local",
        &[("post.toml", Dialect::Grbl.source()), ("post.rhai", script)],
    );
    let args = [&input, "--machine", folder.to_str().unwrap()];
    let path = out.join("job.nc");

    for args in [
        args.to_vec(),
        [&args[..], &["-o", path.to_str().unwrap()]].concat(),
    ] {
        let o = run(&args, &t);
        assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
        assert!(
            stderr(&o).contains("post.rhai:3: on_close")
                && stderr(&o).contains("program end rejected"),
            "{}",
            stderr(&o)
        );
        assert!(o.stdout.is_empty() && files_in(&out).is_empty());
    }

    fs::write(&path, "a prior export").unwrap();
    let o = run(&[&args[..], &["-o", path.to_str().unwrap()]].concat(), &t);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(fs::read_to_string(path).unwrap(), "a prior export");
    let _ = fs::remove_dir_all(&t);
}

#[test]
fn scripted_gcode_goes_through_the_independent_move_and_atc_checks() {
    let t = temp("rhai-read-back");
    let folder = t.join("machine");
    let path = t.join("job.nc");
    let tx35 = fs::read_to_string(root().join("examples/machines/tx35/post.toml")).unwrap();
    for (input, manifest, script, problem) in [
        (
            "two_ops_toolchange",
            Dialect::Grbl.source(),
            r#"fn on_linear(event, ctx) { block("G1 X999"); }"#,
            "the post does not write the program's moves",
        ),
        (
            "tx35_two_tools",
            &tx35,
            r#"fn on_section_tool(event, ctx) { block("M06T{tool.number}"); }"#,
            "with no G43 H11",
        ),
    ] {
        let input = project(input);
        machine_folder(
            &folder,
            &input,
            "local",
            &[("post.toml", manifest), ("post.rhai", script)],
        );
        let o = run(
            &[
                &input,
                "--machine",
                folder.to_str().unwrap(),
                "-o",
                path.to_str().unwrap(),
            ],
            &t,
        );
        assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
        assert!(stderr(&o).contains(problem), "{}", stderr(&o));
        assert!(o.stdout.is_empty() && !path.exists());
    }
    let _ = fs::remove_dir_all(&t);
}

/// A relief built from one circle and a 3D relief operation that carves it.
pub(crate) fn relief_from_a_circle() -> (
    patiocnc_core::document::Document,
    patiocnc_core::selection::Selection,
) {
    use patiocnc_core::commands::{regen, scripted};
    let mut f = patiocnc_core::shapes::blank_project();
    f.data.loops = vec![patiocnc_core::shapes::new_circle([40.0, 40.0], 8.0, None)];
    patiocnc_core::ids::normalize(&mut f.data);
    let sel: patiocnc_core::selection::Selection = f.data.loops.iter().map(|l| l.id).collect();
    let mut doc = patiocnc_core::document::Document::new(f, String::new());
    regen::build_relief(&mut doc, &sel, &Default::default())
        .unwrap()
        .value
        .unwrap();
    scripted::run(&mut doc, None, |d| {
        let p = patiocnc_core::shapes::new_op_params(
            d,
            &Default::default(),
            patiocnc_core::opkind::OpKind::Relief,
        );
        let id = patiocnc_core::ids::OperationId::from_wire(d.oid + 1).unwrap();
        d.ops.push(patiocnc_core::model::Operation {
            id,
            name: String::new(),
            p,
        });
    })
    .unwrap();
    (doc, sel)
}

#[test]
fn a_carved_relief_out_of_date_with_its_shapes_blocks_cli_export() {
    let (mut doc, sel) = relief_from_a_circle();
    let dir = temp("relief-out-of-date");
    let input = dir.join("input.project.json");
    let output = dir.join("out.nc");
    let args = [input.to_str().unwrap(), "-o", output.to_str().unwrap()];
    // up to date: the relief does not hold the export
    fs::write(&input, patiocnc_core::save_project(doc.file()).unwrap()).unwrap();
    let result = run(&args, &dir);
    assert!(result.status.success(), "{}", stderr(&result));
    assert!(output.exists());
    fs::remove_file(&output).unwrap();
    // its shape moved since it was built
    patiocnc_core::commands::translate_selection(&mut doc, &sel, 5.0, 0.0).unwrap();
    fs::write(&input, patiocnc_core::save_project(doc.file()).unwrap()).unwrap();
    let result = run(&args, &dir);
    let error = stderr(&result);
    assert_eq!(result.status.code(), Some(1), "{error}");
    assert!(
        error.contains("The relief was built from shapes that have changed since"),
        "{error}"
    );
    assert!(!output.exists());
    assert!(result.stdout.is_empty());
    // kept as it is: export goes on
    patiocnc_core::commands::regen::keep_relief_as_built(&mut doc).unwrap();
    fs::write(&input, patiocnc_core::save_project(doc.file()).unwrap()).unwrap();
    let result = run(&args, &dir);
    assert!(result.status.success(), "{}", stderr(&result));
    assert!(output.exists());
}

/// A loose shape with one operation and a Part with another: the program holds both, as if the Part were drawn as shapes.
#[test]
fn a_project_with_loose_shapes_and_a_part_is_written_whole() {
    use patiocnc_core::opkind::OpKind;
    use patiocnc_core::selection::Selection;
    use patiocnc_core::shapes::{add_operation, blank_project, new_rect};
    let t = temp("part-and-loose");
    let mut f = blank_project();
    let d = &mut f.data;
    (d.stock.w, d.stock.h, d.stock.t) = (400.0, 250.0, 12.0);
    d.loops = vec![
        new_rect([30.0, 30.0], [70.0, 70.0], 0.0, None),
        new_rect([120.0, 30.0], [160.0, 70.0], 0.0, None),
        new_rect([200.0, 40.0], [250.0, 60.0], 0.0, None),
    ];
    patiocnc_core::ids::normalize(d);
    let loose = Selection::from([d.loops[0].id]);
    let pocketed = Selection::from([d.loops[1].id, d.loops[2].id]);
    add_operation(d, &loose, OpKind::Outside).unwrap();
    add_operation(d, &pocketed, OpKind::Pocket).unwrap();
    let write = |f: &patiocnc_core::model::ProjectFile, name: &str| {
        let input = t.join(format!("{name}.patio"));
        fs::write(&input, patiocnc_core::save_project(f).unwrap()).unwrap();
        let out = t.join(format!("{name}.nc"));
        let o = run(&[input.to_str().unwrap(), "-o", out.to_str().unwrap()], &t);
        assert!(o.status.success(), "{}", stderr(&o));
        fs::read_to_string(out).unwrap()
    };
    let shapes = write(&f, "shapes");
    patiocnc_core::parts::make_part(&mut f.data, &pocketed, "Pockets").unwrap();
    assert_eq!((f.data.loops.len(), f.data.instances.len()), (1, 1));
    let part = write(&f, "part");
    assert!(part == shapes, "{part}");
    for op in ["Operation 1", "Operation 2"] {
        assert!(part.contains(op), "{op}: {part}");
    }
    let _ = fs::remove_dir_all(&t);
}
