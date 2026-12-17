//! `patio-gcode`: a PatioCNC project written as G-code with its machine's post, from the command line; and `--check-post`, which lints
//! a post package and prints the test program it writes. Errors go to stderr with exit code 1 (2 for a wrong command line), and no
//! file is written then.
#![deny(clippy::unwrap_used, clippy::expect_used)]
use patiocnc_core::pieces::{file_suffix, generate_parts};
use patiocnc_core::{load_project_with_report, machines, Units};
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: patio-gcode <project.json> [--machine <folder>] [--imperial] [-o <out>]
       patio-gcode --check-post <folder | post.toml | builtin:<name>> [--imperial]

Writes a PatioCNC project (or a PutiaCNC one) as G-code with its machine's post: the built-in the project's machine names, or the machine's own post
(carried in the project). --machine uses the machine in that folder (machine.json, and post.toml for a post of its own) instead of
the project's. -o out.nc writes the file (without an extension, the post's: out -> out.nc); without -o the G-code goes to stdout.
A project with inlay plugs on a separate piece writes one file per piece (out.nc, out-plug.nc).

--check-post loads a post (a machine folder, a folder with post.toml, a post.toml, or builtin:grbl, grblhal, fluidnc, mach,
marlin), prints what it found to stderr and the test program it writes to stdout; a post that does not load prints the file, the
line and the fix, and exits with 1.";

fn fail(msg: &str, code: i32) -> ! {
    eprintln!("{msg}");
    std::process::exit(code)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!("{USAGE}");
        std::process::exit(if args.is_empty() { 2 } else { 0 });
    }
    let mut units = Units::Metric;
    let (mut out_path, mut input, mut machine, mut check): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = (None, None, None, None);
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
        if input.is_some() || machine.is_some() || out_path.is_some() {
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
                println!("{}", r.program.join("\n"));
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
    let parts =
        generate_parts(&proj.data, units).unwrap_or_else(|e| fail(&format!("error: {e}"), 1));
    if parts.len() > 1 && out_path.is_none() {
        fail(&format!("error: this project has inlay plugs on a separate piece of stock, so it makes {} files; give -o out.nc (the others get -plug before the extension)", parts.len()), 2);
    }
    // every file's name and text first: nothing is written unless all of them are ready
    let mut files: Vec<(PathBuf, String)> = vec![];
    for (i, part) in parts.iter().enumerate() {
        let o = &part.out;
        for n in &o.notes {
            eprintln!("note: {n}");
        }
        eprintln!(
            "{} lines, cutting {:.1} mm, estimated {:.1} min",
            o.lines.len(),
            o.cut_len_mm,
            o.time_min
        );
        if let Some(p) = &out_path {
            let p = o.file_path(Path::new(p));
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = match p.extension() {
                Some(e) => format!("{stem}{}.{}", file_suffix(&parts, i), e.to_string_lossy()),
                None => format!("{stem}{}", file_suffix(&parts, i)),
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
        let _ = std::io::stdout().write_all(text.as_bytes());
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
