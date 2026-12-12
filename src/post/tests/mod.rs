//! Tests of the post engine: the built-in packages (their whole text for each kind of event), the template rules
//! (each handler, word mode, number format, the motion group, `?` lines, filters, comment styles), every load error, the render
//! errors, the lint of the built-ins and the shipped TX-35 manifest.
use super::ToolNumbers;
use super::*;
use crate::model::Units;
use crate::program::{ArcTo, CommentKind, DwellWhy, Event, Meta, Program, ToolRef, Xyz};
use std::sync::LazyLock;

static MACHINE: LazyLock<Machine> = LazyLock::new(Machine::default);
static NO_PROPS: LazyLock<BTreeMap<String, PropValue>> = LazyLock::new(BTreeMap::new);
fn ctx() -> PostCtx<'static> {
    PostCtx {
        machine: &MACHINE,
        props: &NO_PROPS,
        safe_z: 5.0,
    }
}

fn render_with(p: &Package, prog: &Program) -> Rendered {
    p.render(prog, &ctx()).unwrap_or_else(|e| panic!("{e}"))
}
fn render(d: Dialect, prog: &Program) -> Rendered {
    render_with(builtin(d), prog)
}
/// Property values for a test (a machine's `post_props`).
fn props(kv: &[(&str, PropValue)]) -> BTreeMap<String, PropValue> {
    kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}
fn render_props(p: &Package, prog: &Program, props: &BTreeMap<String, PropValue>) -> Rendered {
    p.render(
        prog,
        &PostCtx {
            machine: &MACHINE,
            props,
            safe_z: 5.0,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
}
/// The built-in with arcs over the whole program (its `arcs` property on).
fn render_arcs(d: Dialect, prog: &Program) -> Rendered {
    render_props(builtin(d), prog, &props(&[(ARCS, PropValue::Bool(true))]))
}
/// The well-known properties, for a test package that wants them.
const MACHINE_PROPS: &str = "[properties]\nline_numbers = { type = \"bool\", default = false }\narcs = { type = \"bool\", default = false }\nstart_code = { type = \"text\", default = \"\" }\nend_code = { type = \"text\", default = \"\" }\n";
fn text(d: Dialect, prog: &Program) -> String {
    render(d, prog).lines.join("\n")
}

/// A package from a manifest body (after a 3-line [post] header, so the body starts on line 4).
fn pkg(body: &str) -> Package {
    Package::load(
        "t.toml",
        &format!("[post]\nformat_version = 1\nname = \"T\"\n{body}"),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}
fn load_err(body: &str) -> PostError {
    Package::load(
        "t.toml",
        &format!("[post]\nformat_version = 1\nname = \"T\"\n{body}"),
    )
    .unwrap_err()
}

fn tool(n: u16, name: &str) -> Event {
    Event::ToolChange {
        tool: Box::new(ToolRef {
            id: format!("t{n}"),
            name: name.into(),
            number: n,
            length_offset: None,
            from: crate::program::NumberFrom::FirstUse,
            dia: 3.175,
            shape: "flat".into(),
        }),
    }
}
fn c(text: &str, kind: CommentKind) -> Event {
    Event::Comment {
        text: text.into(),
        kind,
    }
}
fn rapid(x: Option<f64>, y: Option<f64>, z: Option<f64>) -> Event {
    Event::Rapid {
        to: Xyz::new(x, y, z),
    }
}
fn feed(x: Option<f64>, y: Option<f64>, z: Option<f64>, f: Option<f64>) -> Event {
    Event::Feed {
        to: Xyz::new(x, y, z),
        feed: f.unwrap_or(800.0),
        write_feed: f.is_some(),
    }
}
fn stop(m: &str) -> Event {
    Event::Stop {
        message: m.into(),
        optional: false,
    }
}

/// A small two-tool program as the generator would make it for the dialect's capabilities: a stop for the operator before the tool
/// change unless the controller changes tools, and stops instead of spindle commands when the operator runs the spindle.
fn program(d: Dialect, units: Units) -> Program {
    use CommentKind::*;
    let caps = builtin(d).caps();
    let manual = caps.tool_change == ToolChangeMode::Manual;
    let by_hand = caps.spindle == SpindleCtl::Manual;
    let mut ev = vec![
        c("PatioCNC - test", Info),
        c(
            "Stock 100 x 50 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface",
            Info,
        ),
        Event::Setup,
    ];
    let start_at = ev.len();
    ev.push(rapid(None, None, Some(5.0)));
    ev.push(tool(1, "1/8\u{2033} flat (end) mill"));
    ev.push(if by_hand {
        stop("Start the spindle at 18000 rpm, then resume")
    } else {
        Event::SpindleOn { rpm: 18000.0 }
    });
    if !by_hand {
        ev.push(Event::Dwell {
            seconds: 2.0,
            why: DwellWhy::SpinUp,
        });
    }
    ev.extend([
        c("Operation 1: outside, tool 3.175 mm", Operation),
        rapid(Some(10.0), Some(-2.5), None),
        rapid(None, None, Some(0.5)),
        feed(None, None, Some(0.0), Some(250.0)),
        c("Pass 1", Pass),
        feed(None, None, None, Some(800.0)),
        feed(Some(20.0), None, Some(-1.0), None),
        feed(Some(12.7), Some(0.0004), None, None),
        rapid(None, None, Some(5.0)),
    ]);
    if !by_hand {
        ev.push(Event::SpindleOff);
    }
    if manual {
        ev.push(stop("Change tool to 6 mm, then touch off Z0 and resume"));
    }
    ev.push(tool(2, "6 mm"));
    ev.push(Event::Dwell {
        seconds: 0.13,
        why: DwellWhy::Requested,
    });
    if !by_hand {
        ev.push(Event::SpindleOff);
    }
    ev.push(Event::ProgramEnd {
        park: Some(Xyz::new(Some(0.0), Some(0.0), None)),
    });
    Program {
        meta: Meta {
            units,
            wcs: caps.wcs_name(2),
            start_at,
            ..Meta::default()
        },
        events: ev,
    }
}

/// A program with a circle of short cuts (48 points, radius 10 around (30, 20)) between a lift and a plunge.
fn circle_program() -> (Program, usize) {
    let mut ev = vec![
        Event::Setup,
        rapid(None, None, Some(5.0)),
        rapid(Some(40.0), Some(20.0), None),
        feed(None, None, Some(-1.0), Some(200.0)),
    ];
    let first = ev.len();
    for i in 1..=48 {
        let a = i as f64 / 48.0 * std::f64::consts::TAU;
        ev.push(feed(
            Some(30.0 + 10.0 * a.cos()),
            Some(20.0 + 10.0 * a.sin()),
            None,
            if i == 1 { Some(800.0) } else { None },
        ));
    }
    ev.push(rapid(None, None, Some(5.0)));
    ev.push(Event::ProgramEnd {
        park: Some(Xyz::new(Some(0.0), Some(0.0), None)),
    });
    (
        Program {
            meta: Meta {
                start_at: 1,
                ..Meta::default()
            },
            events: ev,
        },
        first,
    )
}

/// A package with every handler of its own, VCarve TX-35 style: modal words, padded numbers, no spaces, modal G1, no comments.
fn tx_style() -> Package {
    pkg(r#"
[caps]
tool_change = "atc"
length_offset = true
dwell = "none"
comments = "none"
[format]
xyz = { decimals = 3, trim = false, length = true }
feed = { decimals = 1, trim = false, length = true }
rpm = { decimals = 0 }
[words]
X = { format = "xyz", modal = true }
Y = { format = "xyz", modal = true }
Z = { format = "xyz", modal = true }
I = { format = "xyz", incremental = true }
J = { format = "xyz", incremental = true }
F = { format = "feed", modal = true }
S = { format = "rpm" }
[modal]
motion = { codes = ["G0", "G1", "G2", "G3"], always = ["G0", "G2", "G3"] }
[templates]
on_open = "G21"
on_section = "(section {section.number}: {section.name})"
on_section_tool = """
M06T{tool.number}
G43H{tool.offset}
"""
on_section_end = "(end of {section.number})"
on_rapid = "{G}{X}{Y}{Z}"
on_linear = "{G}{X}{Y}{Z}{F}"
on_circular = "{G}{X}{Y}{I}{J}{F}"
on_dwell = "G4 {P}"
on_command = """
?spindle_on: {S}M03
?spindle_off: M5
?stop: M0
"""
on_comment = "({text})"
on_close = """
G0{Z:park}
G0{X:park}{Y:park}
M30
"""
"#)
}

mod builtins;
mod errors;
mod fitter;
mod generated;
mod modal;
mod properties;
mod readback;
mod scripts;
mod templates;
mod tx35;
