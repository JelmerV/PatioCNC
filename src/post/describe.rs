//! What a post means for the person, in words: its capabilities in one line for the machine manager ([`caps_summary`]), and
//! what to know before saving a program written with it, for the export window ([`export_info`]).
use super::{
    ArcSupport, CommentStyle, DwellUnit, LineEnding, Package, Post, SpindleCtl, ToolChangeMode,
};
use crate::i18n::{tr, tr_f};
use crate::model::ProjectData;
use crate::program::{NumberFrom, ToolRef};
use crate::toolpath::Output;
use std::collections::BTreeSet;

/// "CRLF" or "LF".
pub fn line_ending_name(e: LineEnding) -> &'static str {
    match e {
        LineEnding::Lf => "LF",
        LineEnding::Crlf => "CRLF",
    }
}

/// The capabilities of a post in one line, as the machine manager shows them: how tools change (`ATC`, with `G43 H` when the post writes
/// length offsets), a spindle run by hand, the arcs, a dwell that is not in seconds, no comments, the units it writes and its files.
/// E.g. "ATC, G43 H, XY arcs, no dwell, no comments, mm, CRLF .nc" for the TX-35.
pub fn caps_summary(p: &Package) -> String {
    let c = p.caps();
    let mut parts: Vec<String> = vec![match c.tool_change {
        ToolChangeMode::Atc => tr("ATC").into(),
        ToolChangeMode::Manual => tr("manual tool change").into(),
    }];
    if c.length_offset {
        parts.push("G43 H".into());
    }
    if c.spindle == SpindleCtl::Manual {
        parts.push(tr("spindle by hand").into());
    }
    parts.push(match c.arcs {
        ArcSupport::Xy => tr("XY arcs").into(),
        ArcSupport::Helical => tr("helical arcs").into(),
        ArcSupport::None => tr("no arcs").into(),
    });
    match c.dwell {
        DwellUnit::Milliseconds => parts.push(tr("G4 in ms").into()),
        DwellUnit::None => parts.push(tr("no dwell").into()),
        DwellUnit::Seconds => {}
    }
    if c.comments == CommentStyle::None {
        parts.push(tr("no comments").into());
    }
    parts.push(if p.writes_inches() {
        tr("mm and inches").into()
    } else {
        "mm".into()
    });
    let ext = if p.extension().is_empty() {
        tr("no extension").to_string()
    } else {
        format!(".{}", p.extension())
    };
    parts.push(format!("{} {ext}", line_ending_name(p.line_ending())));
    parts.join(", ")
}

/// What the export window shows about the post before the file is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportInfo {
    pub post_name: String,
    /// The file extension without the dot ("" = none).
    pub extension: String,
    pub line_ending: LineEnding,
    /// What to know or check before running the program, one sentence each.
    pub warnings: Vec<String>,
}

/// The rack slots used by the generated programs, in numerical order, including any differing length offset register.
fn slots(tools: &[&ToolRef], with_h: bool) -> String {
    let slots: BTreeSet<_> = tools
        .iter()
        .map(|tool| {
            let offset = tool.offset();
            (
                tool.number,
                (with_h && offset != tool.number).then_some(offset),
            )
        })
        .collect();
    slots
        .into_iter()
        .map(|(number, offset)| match offset {
            Some(offset) => format!("T{number}/H{offset}"),
            None => format!("T{number}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the export window says about the project's post before saving: its name, extension and line ending, and the warnings its
/// capabilities call for (no arcs; a tool changer: check the rack and the measured offsets, with the slots the program uses; a spindle run
/// by hand; no comments), and, for a tool changer whose tools are numbered by first use, that multiple files are numbered individually.
/// `outs`: the program of each sheet (as they are exported); `split`: the program is written as several files.
pub fn export_info(
    data: &ProjectData,
    outs: &[&Output],
    split: bool,
) -> Result<ExportInfo, String> {
    let post = super::for_machine(&data.machine_or_default())?;
    let c = post.caps();
    let mut warnings: Vec<String> = vec![];
    if c.arcs == ArcSupport::None {
        warnings.push(tr("This post has no arcs: circles and rounded corners are written as short straight moves.").into());
    }
    if c.tool_change == ToolChangeMode::Atc {
        let tools: Vec<_> = outs
            .iter()
            .flat_map(|out| out.program.tools_used())
            .map(|used| used.tool)
            .collect();
        let s = slots(&tools, c.length_offset);
        let what = if c.length_offset {
            tr("slots and measured length offsets")
        } else {
            tr("slots")
        };
        warnings.push(if s.is_empty() {
            tr_f(
                "Tool changer: check the tool rack's {what} on the machine before you run it.",
                &[("what", &what)],
            )
        } else {
            tr_f(
                "Check the tool rack's {what} before running ({slots}).",
                &[("what", &what), ("slots", &s)],
            )
        });
        // Split files and separate pieces are generated individually and can reuse first-use numbers.
        if (split || outs.len() > 1) && tools.iter().any(|tool| tool.from == NumberFrom::FirstUse) {
            warnings.push(tr("Some tools have no rack slot and are numbered by first use, and each file is numbered on its own: a tool can have another number in each file. Give them slots in the tool rack to keep one number.").into());
        }
    }
    if c.spindle == SpindleCtl::Manual {
        warnings.push(tr("This post does not run the spindle: the program stops for you to start and stop it.").into());
    }
    if c.comments == CommentStyle::None {
        warnings.push(tr("This post writes no comments: the file has no summary at the top, and a pause shows no message on the controller.").into());
    }
    Ok(ExportInfo {
        post_name: post.name().to_string(),
        extension: post.extension().to_string(),
        line_ending: post.line_ending(),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Units;
    use crate::post::{builtin, Dialect};
    use std::path::Path;

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }
    fn tx35() -> Package {
        Package::load(
            "tx35/post.toml",
            &std::fs::read_to_string(root().join("examples/machines/tx35/post.toml")).unwrap(),
        )
        .unwrap()
    }
    fn project(rel: &str) -> ProjectData {
        crate::load_project(&std::fs::read_to_string(root().join(rel)).unwrap())
            .unwrap()
            .data
    }

    #[test]
    fn the_capabilities_in_one_line() {
        assert_eq!(
            caps_summary(builtin(Dialect::Grbl)),
            "manual tool change, XY arcs, mm and inches, LF .nc"
        );
        assert_eq!(
            caps_summary(builtin(Dialect::GrblHal)),
            "manual tool change, XY arcs, mm and inches, LF .nc"
        );
        assert_eq!(
            caps_summary(builtin(Dialect::FluidNc)),
            "manual tool change, XY arcs, mm and inches, LF .nc"
        );
        assert_eq!(
            caps_summary(builtin(Dialect::Mach)),
            "ATC, XY arcs, mm and inches, LF .nc"
        );
        assert_eq!(
            caps_summary(builtin(Dialect::Marlin)),
            "manual tool change, spindle by hand, XY arcs, G4 in ms, mm and inches, LF .nc"
        );
        assert_eq!(
            caps_summary(&tx35()),
            "ATC, G43 H, XY arcs, no dwell, no comments, mm, CRLF .nc"
        );
        let src = Dialect::Grbl
            .source()
            .replace("arcs = \"xy\"", "arcs = \"none\"")
            .replace("extension = \"nc\"", "extension = \"\"");
        assert_eq!(
            caps_summary(&Package::load("p", &src).unwrap()),
            "manual tool change, no arcs, mm, LF no extension"
        );
    }

    #[test]
    fn the_rack_warning_lists_every_used_slot_once_in_numeric_order() {
        let mut d = project("tests/data/hardware_m0_aircut.project.json");
        d.machine = Some(
            project("tests/data/rack_two_tools.project.json")
                .machine
                .unwrap(),
        );
        d.machine.as_mut().unwrap().tool_table.clear();
        d.ops[1].p.tool.clone_from(&d.tools[1].id);
        for (op, number) in d.ops.iter().zip([12, 9, 10]) {
            d.tools
                .iter_mut()
                .find(|t| t.id == op.p.tool)
                .unwrap()
                .number = Some(number);
        }
        let mut repeated = d.ops[0].clone();
        repeated.id = crate::ids::OperationId::from_wire(4).unwrap();
        for shape in d.loops.iter_mut().filter(|l| l.uses_operation(d.ops[0].id)) {
            shape.add_operation(repeated.id);
        }
        d.ops.push(repeated);

        let out = crate::generate(&d, Units::Metric).unwrap();
        let expected = ["T12", "T9", "T10", "T12"];
        let changes: Vec<_> = out
            .lines
            .iter()
            .filter_map(|line| line.split_once(" M6").map(|(t, _)| t))
            .collect();
        assert_eq!(changes, expected);
        let info = export_info(&d, &[&out], false).unwrap();
        assert_eq!(
            info.warnings,
            ["Check the tool rack's slots before running (T9, T10, T12)."]
        );
    }

    #[test]
    fn the_export_window_warns_about_what_the_post_cannot_do() {
        // the TX-35: the slots and offsets the G-code writes, no comments
        let mut d = project("tests/data/tx35_two_tools.project.json");
        let slot = d
            .machine
            .as_mut()
            .unwrap()
            .tool_table
            .iter_mut()
            .find(|t| t.number == 11)
            .unwrap();
        slot.length_offset = Some(21);
        let parts = crate::sheets::generate(&d, Units::Metric).unwrap();
        let i = export_info(&d, &[&parts[0].out], false).unwrap();
        assert_eq!(
            (i.post_name.as_str(), i.extension.as_str(), i.line_ending),
            ("TX-35 ATC", "nc", LineEnding::Crlf)
        );
        assert!(
            i.warnings
                .iter()
                .any(|w| w.contains("measured length offsets") && w.ends_with("(T10, T11/H21).")),
            "{:?}",
            i.warnings
        );
        assert!(
            i.warnings.iter().any(|w| w.contains("no comments")),
            "{:?}",
            i.warnings
        );
        assert_eq!(i.warnings.len(), 2, "{:?}", i.warnings);
        // rack slots are the same in every file: no note about numbers per file
        assert_eq!(
            export_info(&d, &[&parts[0].out], true)
                .unwrap()
                .warnings
                .len(),
            2
        );
        // a GRBL job: nothing to warn about
        let g = project("tests/data/two_ops_toolchange.project.json");
        let out = crate::generate(&g, Units::Metric).unwrap();
        let i = export_info(&g, &[&out], true).unwrap();
        assert_eq!(
            (i.post_name.as_str(), i.line_ending, i.warnings.len()),
            ("GRBL", LineEnding::Lf, 0),
            "{:?}",
            i.warnings
        );
        // Mach3 numbered by first use: the slots (no H), and in a split export the numbers per file
        let mut m = project("tests/data/rack_two_tools.project.json");
        m.machine.as_mut().unwrap().tool_table.clear();
        let out = crate::generate(&m, Units::Metric).unwrap();
        let one = export_info(&m, &[&out], false).unwrap();
        assert_eq!(
            one.warnings,
            ["Check the tool rack's slots before running (T1, T2)."]
        );
        let split = export_info(&m, &[&out], true).unwrap();
        assert!(
            split
                .warnings
                .iter()
                .any(|w| w.contains("numbered by first use")),
            "{:?}",
            split.warnings
        );
        let files =
            crate::split::generate_files(&m, Units::Metric, crate::split::Split::PerOperation)
                .unwrap();
        let outputs: Vec<_> = files.iter().map(|file| &file.out).collect();
        let multiple = export_info(&m, &outputs, false).unwrap();
        assert!(
            multiple.warnings.iter().any(|w| w.ends_with("(T1).")),
            "{:?}",
            multiple.warnings
        );
        assert!(
            multiple
                .warnings
                .iter()
                .any(|w| w.contains("numbered by first use")),
            "{:?}",
            multiple.warnings
        );
        // Marlin runs no spindle; a post with no arcs says so
        let mut mar = g.clone();
        mar.machine.as_mut().unwrap().post = Some("builtin:marlin".into());
        let out = crate::generate(&mar, Units::Metric).unwrap();
        assert!(export_info(&mar, &[&out], false)
            .unwrap()
            .warnings
            .iter()
            .any(|w| w.contains("does not run the spindle")));
        let mut none = g.clone();
        let src = Dialect::Grbl
            .source()
            .replace("arcs = \"xy\"", "arcs = \"none\"");
        let mm = none.machine.as_mut().unwrap();
        mm.post = Some("local".into());
        mm.post_package = Some(crate::model::PostPackage::new(
            "machines/x",
            [("post.toml".to_string(), src)].into(),
        ));
        let out = crate::generate(&none, Units::Metric).unwrap();
        assert!(export_info(&none, &[&out], false)
            .unwrap()
            .warnings
            .iter()
            .any(|w| w.contains("no arcs")));
        // a post that does not load: the reason, as the export gives it
        none.machine.as_mut().unwrap().post_package = None;
        assert!(export_info(&none, &[&out], false)
            .unwrap_err()
            .contains("carries no copy"));
    }
}
