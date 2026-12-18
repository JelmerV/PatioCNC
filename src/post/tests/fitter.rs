//! The arc fitter takes its position from the program, never from the text.
use super::*;

/// After a stop whose message has X and Y words, a circle of cuts that starts where the tool already is (no XY move in between): the
/// fitter starts from the program's position, not from "X10 Y2" in the stop's text. The golden case
/// `arc-start-after-stop` shows the same through the generator.
#[test]
fn the_fitter_takes_no_position_from_the_text_of_a_stop_or_a_tool_line() {
    let (base, first) = circle_program();
    // the circle starts at (40, 20), where the rapid before the plunge put the tool; put a stop with X/Y words after the plunge
    let mut p = base.clone();
    p.events.insert(first, stop("move X10 Y2 away"));
    let on = props(&[(ARCS, PropValue::Bool(true))]);
    for d in [Dialect::Grbl, Dialect::Mach] {
        let r = render_props(builtin(d), &p, &on);
        // the same arcs as without the stop: the run starts at (40, 20)
        let arcs = |r: &Rendered| {
            r.lines
                .iter()
                .filter(|l| l.starts_with("G2 ") || l.starts_with("G3 "))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            arcs(&r),
            arcs(&render_props(builtin(d), &base, &on)),
            "{d:?}"
        );
        assert!(
            r.lines.iter().any(|l| l.contains("X10 Y2")),
            "{d:?}: the message is in the text, and not read as the position"
        );
    }
    // a Mach3 tool line with X and Y words in the tool's name: no position either
    let mut t = base.clone();
    t.events.insert(first, tool(1, "X5 Y-3 cutter"));
    let r = render_props(builtin(Dialect::Mach), &t, &on);
    assert!(r
        .lines
        .contains(&"T1 M6 (Tool 1: X5 Y-3 cutter)".to_string()));
    assert_eq!(
        r.arcs,
        render_props(builtin(Dialect::Mach), &base, &on).arcs
    );
}

/// A trochoidal range that starts with its cuts: the fitter knows where the tool is from the moves before the range, so the first
/// cut can start an arc.
#[test]
fn a_range_starts_from_where_the_program_has_the_tool() {
    let (mut p, first) = circle_program();
    p.meta.troch = vec![(first, first + 48)];
    let r = render(Dialect::Grbl, &p);
    let i = r.lines.iter().position(|l| l == "G1 Z-1 F200").unwrap();
    assert!(
        r.lines[i + 1].starts_with("G3 ") && r.lines[i + 1].ends_with(" F800"),
        "the first cut starts the first arc: {:?}",
        &r.lines[i..i + 3]
    );
    assert_eq!(r.source[i + 1], Some(first));
    // the same arcs as a range that starts before the rapid to the circle
    let mut q = p.clone();
    q.meta.troch = vec![(first - 2, first + 48)];
    assert_eq!(render(Dialect::Grbl, &q).lines, r.lines);
}

/// A render asked to stop (the generator's cancellation) gives up with an error at its next look, in the arc plan as in the
/// text, every few thousand events; one never asked writes exactly what `render` does.
#[test]
fn a_render_gives_up_when_asked_and_otherwise_writes_the_same_text() {
    let (base, first) = circle_program();
    // 200 circles: about ten thousand events, so the engine looks more than once in each loop
    let mut p = base.clone();
    let circle = base.events[first - 1..first + 48].to_vec();
    for _ in 0..200 {
        p.events.splice(first..first, circle.iter().cloned());
    }
    let on = props(&[(ARCS, PropValue::Bool(true))]);
    let ctx = PostCtx {
        machine: &MACHINE,
        props: &on,
        safe_z: 5.0,
    };
    let pkg = builtin(Dialect::Grbl);
    let whole = render_props(pkg, &p, &on);
    let looks = std::cell::Cell::new(0);
    let never = pkg
        .render_until(&p, &ctx, None, &|| {
            looks.set(looks.get() + 1);
            false
        })
        .unwrap();
    assert_eq!(never.lines, whole.lines);
    assert_eq!(never.source, whole.source);
    // the arc plan looks once every few thousand events, and so does the writing of the text
    let all = looks.get();
    assert!(all >= 4, "{all} looks");
    // stopped at any of them
    for after in 0..all {
        let looks = std::cell::Cell::new(0);
        let stop = || {
            looks.set(looks.get() + 1);
            looks.get() > after
        };
        assert!(
            pkg.render_until(&p, &ctx, None, &stop).is_err(),
            "stopped after {after} looks"
        );
        assert_eq!(looks.get(), after + 1);
    }
}
