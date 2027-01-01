//! `patio-gcode`: a PatioCNC project written as G-code with its machine's post, from the command line; and `--check-post`, which lints
//! a post package and prints the test program it writes. Errors go to stderr with exit code 1 (2 for a wrong command line), and no
//! file is written then. `patio-gcode inspect` and `validate` report on a project as JSON (`patiocnc_core::inspect`, described in
//! docs/reference/cli-json.md) and write no file. `patio-gcode usage` reads usage bundles people sent (see docs/engineering/usage-reports.md).
#![deny(clippy::unwrap_used, clippy::expect_used)]
use patiocnc_core::checks::job;
use patiocnc_core::inspect::{self, Command};
use patiocnc_core::sheets::{self, file_suffix};
use patiocnc_core::unit_text::{in_units, tool_names};
use patiocnc_core::{load_project_with_report, machines, Units};
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: patio-gcode <project.json> [--machine <folder>] [--imperial] [--sheet <n>] [-o <out>]
       patio-gcode --check-post <folder | post.toml | builtin:<name>> [--imperial]
       patio-gcode inspect <project.json> [--machine <folder>]
       patio-gcode validate <project.json> [--machine <folder>] [--imperial]
       patio-gcode usage <bundle.zip>... [--csv <folder>] [--actions <file>]

Writes a PatioCNC project (or a PutiaCNC one) as G-code with its machine's post: the built-in the project's machine names, or the machine's own post
(carried in the project). --machine uses the machine in that folder (machine.json, and post.toml for a post of its own) instead of
the project's. -o out.nc writes the file (without an extension, the post's: out -> out.nc); without -o the G-code goes to stdout.
A project with several sheets writes one file per sheet (out-sheet-1.nc, out-sheet-2-plug.nc); --sheet 2 makes only that one.

--check-post loads a post (a machine folder, a folder with post.toml, a post.toml, or builtin:grbl, grblhal, fluidnc, mach,
marlin), prints what it found to stderr and the test program it writes to stdout; a post that does not load prints the file, the
line and the fix, and exits with 1.

inspect prints what a project holds as JSON on stdout: its shapes, operations, tools and the problems found without making a
toolpath. validate also makes every program, in memory, and checks it. Neither writes a file. Exit code 0: the report is there (for
validate: and it holds no error); 1: the project cannot be read; 3: validate found an error. The fields: docs/reference/cli-json.md.

usage reads usage bundles (Help > Usage data > Save bundle in the app), joins them by install and prints the standard
reports; --csv writes each report as <folder>/<report>.csv instead. --actions names every action of the app, one per line,
so the ones nobody ran are listed too. A file that is not a usage bundle stops it with exit code 1.";

fn fail(msg: &str, code: i32) -> ! {
    eprintln!("{msg}");
    std::process::exit(code)
}

/// A truncated program or report must never look like a successful export.
fn write_stdout(what: &str, write: impl FnOnce(&mut dyn Write) -> std::io::Result<()>) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = write(&mut out).and_then(|()| out.flush()) {
        fail(&format!("error: cannot write {what}: {e}"), 1);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!("{USAGE}");
        std::process::exit(if args.is_empty() { 2 } else { 0 });
    }
    if args[0] == "usage" {
        usage_reports(&args[1..]);
        return;
    }
    if let Some(command) = match args[0].as_str() {
        "inspect" => Some(Command::Inspect),
        "validate" => Some(Command::Validate),
        _ => None,
    } {
        report(command, &args[1..]);
    }
    let mut units = Units::Metric;
    let (mut out_path, mut input, mut machine, mut check): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = (None, None, None, None);
    let mut sheet: Option<usize> = None;
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| {
            args.get(i + 1)
                .cloned()
                .unwrap_or_else(|| fail(&format!("{} needs a value\n\n{USAGE}", args[i]), 2))
        };
        match args[i].as_str() {
            "--imperial" => units = Units::Imperial,
            "-o" => {
                out_path = Some(value(i));
                i += 1;
            }
            "--machine" => {
                machine = Some(value(i));
                i += 1;
            }
            "--sheet" => {
                let n = value(i).parse().ok().filter(|n| *n > 0);
                sheet = Some(n.unwrap_or_else(|| {
                    fail(&format!("--sheet needs a number from 1\n\n{USAGE}"), 2)
                }));
                i += 1;
            }
            "--check-post" => {
                check = Some(value(i));
                i += 1;
            }
            a if a.starts_with('-') && a.len() > 1 => {
                fail(&format!("Unknown option {a}\n\n{USAGE}"), 2)
            }
            a if input.is_none() => input = Some(a.to_string()),
            a => fail(&format!("One project at a time: {a}\n\n{USAGE}"), 2),
        }
        i += 1;
    }

    if let Some(target) = check {
        if input.is_some() || machine.is_some() || out_path.is_some() || sheet.is_some() {
            fail(
                &format!("--check-post takes only a post (and --imperial)\n\n{USAGE}"),
                2,
            );
        }
        match patiocnc_core::post::check::check_post(&target, units) {
            Ok(r) => {
                for l in &r.summary {
                    eprintln!("{l}");
                }
                for n in &r.notes {
                    eprintln!("note: {n}");
                }
                write_stdout("the test program", |out| {
                    writeln!(out, "{}", r.program.join("\n"))
                });
            }
            Err(e) => fail(&format!("error: {e}"), 1),
        }
        return;
    }

    let input = input.unwrap_or_else(|| fail(&format!("No project file given.\n\n{USAGE}"), 2));
    let text = std::fs::read_to_string(&input)
        .unwrap_or_else(|e| fail(&format!("error: cannot read {input}: {e}"), 1));
    let (mut proj, load_notes) =
        load_project_with_report(&text).unwrap_or_else(|e| fail(&format!("error: {e}"), 1));
    for n in &load_notes {
        eprintln!("note: {n}");
    }
    match &machine {
        // the machine in that folder instead of the project's copy, as choosing it in the app does
        Some(dir) => {
            let (m, notes) = machines::read_folder(Path::new(dir), dir)
                .unwrap_or_else(|e| fail(&format!("error: {e}"), 1));
            for n in notes {
                eprintln!("note: {n}");
            }
            machines::apply_to_project(&mut proj.data, &m);
        }
        // the project's copy of a machine's own post is used; say so when the installed machine has another one. A project of a
        // version before 0.8.0 has a machine copy that cannot export: the note says so, and the export below fails naming its post value
        None => {
            if let Some(n) = machines::old_machine_note(&proj.data) {
                eprintln!("note: {n}");
            }
            if let (Some(copy), Some(installed)) = (
                &proj.data.machine,
                machines::config_dir().and_then(|c| machines::installed(&c)),
            ) {
                if let Some(n) = machines::installed_post_note(copy, &installed) {
                    eprintln!("note: {n}");
                }
            }
        }
    }
    if let Some(why) = patiocnc_core::why::relief_out_of_date(&proj.data) {
        fail(&format!("error: {}", patiocnc_core::i18n::tr(why)), 1);
    }
    let parts = match sheet {
        None => {
            sheets::generate(&proj.data, units).unwrap_or_else(|e| fail(&format!("error: {e}"), 1))
        }
        Some(n) => {
            let count = sheets::all(&proj.data).len();
            if n > count {
                fail(
                    &format!("error: there is no sheet {n}: this project has {count}"),
                    2,
                );
            }
            let made = sheets::generate_sheet(&proj.data, n - 1, units)
                .unwrap_or_else(|e| fail(&format!("error: {e}"), 1));
            vec![made.unwrap_or_else(|| fail(&format!("error: nothing is cut from sheet {n}"), 1))]
        }
    };
    if parts.len() > 1 && out_path.is_none() {
        fail(&format!("error: this project has several sheets, so it makes {} files; give -o out.nc (each gets its sheet before the extension, as in out-sheet-2.nc), or one of them with --sheet", parts.len()), 2);
    }
    let names = tool_names(&proj.data.tools);
    let warnings = job::warnings(&proj.data, &parts);
    for n in job::news(
        parts.iter().map(|p| &p.out),
        warnings.iter().map(|(_, f)| f),
    ) {
        eprintln!("note: {}", in_units(&n.to_string(), units, &names));
    }
    for (_, f) in &warnings {
        let said = job::sentence(&proj.data, f, units, &names);
        eprintln!("warning: {said}");
    }
    // every file's name and text first: nothing is written unless all of them are ready
    let mut files: Vec<(PathBuf, String)> = vec![];
    for part in &parts {
        let o = &part.out;
        // which of several sheets the line below is about
        if sheets::several(&proj.data) {
            eprint!("{}: ", sheets::numbered(&proj.data, part.index));
        }
        eprintln!(
            "{} lines, cutting {:.1} {}, estimated {:.1} min",
            o.lines.len(),
            o.cut_len_mm / units.factor(),
            units.name(),
            o.time_min
        );
        if let Some(p) = &out_path {
            let p = o.file_path(Path::new(p));
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = match p.extension() {
                Some(e) => format!(
                    "{stem}{}.{}",
                    file_suffix(&proj.data, part.index),
                    e.to_string_lossy()
                ),
                None => format!("{stem}{}", file_suffix(&proj.data, part.index)),
            };
            files.push((p.with_file_name(name), o.program_text()));
        }
    }
    if out_path.is_none() {
        let o = &parts[0].out;
        let mut text = o.program_text();
        // an LF file ends without a newline; on a terminal the last line gets one
        if o.line_ending == patiocnc_core::post::LineEnding::Lf {
            text.push('\n');
        }
        write_stdout("G-code", |out| out.write_all(text.as_bytes()));
        return;
    }
    for (path, text) in &files {
        patiocnc_core::persist::write_atomic(path, text.as_bytes())
            .unwrap_or_else(|e| fail(&format!("error: cannot write {}: {e}", path.display()), 1));
        if files.len() > 1 {
            eprintln!("wrote {}", path.display());
        }
    }
}

/// `patio-gcode inspect` and `patio-gcode validate`: the JSON report on stdout, and its exit code.
fn report(command: Command, args: &[String]) -> ! {
    let (mut file, mut machine, mut units) = (None, None, Units::Metric);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--machine" => {
                machine = Some(
                    it.next()
                        .unwrap_or_else(|| fail(&format!("--machine needs a value\n\n{USAGE}"), 2)),
                )
            }
            // the report is in millimetres whatever the project's units; only a program has output units
            "--imperial" if command == Command::Validate => units = Units::Imperial,
            _ if a.starts_with('-') => fail(&format!("Unknown option {a}\n\n{USAGE}"), 2),
            _ if file.is_none() => file = Some(a),
            _ => fail(&format!("One project at a time: {a}\n\n{USAGE}"), 2),
        }
    }
    let file = file.unwrap_or_else(|| fail(&format!("No project file given.\n\n{USAGE}"), 2));
    let report = inspect::run(&inspect::Request {
        command,
        file,
        machine: machine.map(String::as_str),
        units,
    });
    let text = report
        .json()
        .unwrap_or_else(|e| fail(&format!("error: {e}"), 1));
    write_stdout("the report", |out| out.write_all(text.as_bytes()));
    std::process::exit(report.exit_code())
}

/// `patio-gcode usage`: the reports of the usage bundles named in `args`.
fn usage_reports(args: &[String]) {
    use patiocnc_core::usage::report;
    let (mut files, mut csv, mut actions) = (Vec::new(), None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--csv" => {
                csv = Some(
                    it.next()
                        .unwrap_or_else(|| fail(&format!("--csv needs a folder\n\n{USAGE}"), 2)),
                )
            }
            "--actions" => {
                actions = Some(
                    it.next()
                        .unwrap_or_else(|| fail(&format!("--actions needs a file\n\n{USAGE}"), 2)),
                )
            }
            _ if a.starts_with('-') => fail(&format!("unknown option {a}\n\n{USAGE}"), 2),
            _ => files.push(a),
        }
    }
    if files.is_empty() {
        fail(&format!("usage needs at least one bundle\n\n{USAGE}"), 2);
    }
    let read: Vec<(&str, Vec<u8>)> = files
        .iter()
        .map(|f| {
            // a file larger than any bundle is refused before it is read into memory
            let size = std::fs::metadata(f).map_or(0, |m| m.len());
            if size > patiocnc_core::usage::bundle::MAX_READ {
                fail(&format!("{f}: larger than a usage bundle can be"), 1);
            }
            let bytes = std::fs::read(f).unwrap_or_else(|e| fail(&format!("{f}: {e}"), 1));
            (f.as_str(), bytes)
        })
        .collect();
    let loaded = report::load(read.iter().map(|(f, b)| (*f, b.as_slice())))
        .unwrap_or_else(|e| fail(&e.to_string(), 1));
    let known = actions
        .map(|f| std::fs::read_to_string(f).unwrap_or_else(|e| fail(&format!("{f}: {e}"), 1)))
        .unwrap_or_default();
    let known: Vec<&str> = known.lines().collect();
    let tables = report::reports(&loaded, &known);
    match csv {
        Some(dir) => {
            let dir = Path::new(dir);
            std::fs::create_dir_all(dir)
                .unwrap_or_else(|e| fail(&format!("{}: {e}", dir.display()), 1));
            for t in &tables {
                let path = dir.join(format!("{}.csv", t.name.replace(' ', "_")));
                patiocnc_core::persist::write_atomic(&path, t.csv().as_bytes())
                    .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display()), 1));
            }
            eprintln!("{} reports written to {}", tables.len(), dir.display());
        }
        None => write_stdout("the usage reports", |out| {
            for table in &tables {
                writeln!(out, "{}", table.text())?;
            }
            Ok(())
        }),
    }
}
