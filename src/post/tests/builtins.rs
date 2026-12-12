//! The built-in packages: their whole text for each kind of event, arcs and stops, loading, capabilities and references.
use super::*;

#[test]
fn grbl_metric() {
    let want = "\
(PatioCNC - test)
(Stock 100 x 50 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94 G56
G0 Z5
(Tool: 1/8in flat -end- mill)
M3 S18000
G4 P2
(Operation 1: outside, tool 3.175 mm)
G0 X10 Y-2.5
G0 Z0.5
G1 Z0 F250
(Pass 1)
G1 F800
G1 X20 Z-1
G1 X12.7 Y0
G0 Z5
M5
M0 ; Change tool to 6 mm, then touch off Z0 and resume
(Tool: 6 mm)
G4 P0.13
M5
G0 X0 Y0
M2";
    for d in [Dialect::Grbl, Dialect::GrblHal, Dialect::FluidNc] {
        assert_eq!(text(d, &program(d, Units::Metric)), want, "{d:?}");
    }
}

#[test]
fn grbl_imperial() {
    let t = text(Dialect::Grbl, &program(Dialect::Grbl, Units::Imperial));
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines[2], "G20 G90 G17 G94 G56");
    assert_eq!(lines[3], "G0 Z0.1969");
    // 4 decimals, feeds with 2, and a value that rounds to nothing is written as 0
    assert_eq!(
        &lines[8..15],
        &[
            "G0 X0.3937 Y-0.0984",
            "G0 Z0.0197",
            "G1 Z0 F9.84",
            "(Pass 1)",
            "G1 F31.5",
            "G1 X0.7874 Z-0.0394",
            "G1 X0.5 Y0"
        ]
    );
    assert_eq!(&lines[lines.len() - 2..], &["G0 X0 Y0", "M2"]);
    // comment and message texts are not converted: they are final text
    assert!(
        t.contains("(Operation 1: outside, tool 3.175 mm)")
            && t.contains("M0 ; Change tool to 6 mm,")
    );
}

#[test]
fn mach_metric() {
    let want = "\
(PatioCNC - test)
(Stock 100 x 50 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94
G40 G49 G80
G56
G0 Z5
T1 M6 (Tool 1: 1/8in flat -end- mill)
M3 S18000
G4 P2
(Operation 1: outside, tool 3.175 mm)
G0 X10 Y-2.5
G0 Z0.5
G1 Z0 F250
(Pass 1)
G1 F800
G1 X20 Z-1
G1 X12.7 Y0
G0 Z5
M5
T2 M6 (Tool 2: 6 mm)
G4 P0.13
M5
G0 X0 Y0
M30";
    assert_eq!(
        text(Dialect::Mach, &program(Dialect::Mach, Units::Metric)),
        want
    );
    let i = text(Dialect::Mach, &program(Dialect::Mach, Units::Imperial));
    assert!(
        i.starts_with("(PatioCNC - test)\n(Stock 100 x 50 x 12 mm;")
            && i.contains("\nG20 G90 G17 G94\nG40 G49 G80\nG56\nG0 Z0.1969\n"),
        "{i}"
    );
    // a stop on Mach3 has its message in brackets
    let mut p = program(Dialect::Mach, Units::Metric);
    p.events.insert(
        p.events.len() - 1,
        stop("Operation 1 done: resume when ready"),
    );
    assert!(text(Dialect::Mach, &p).contains("\nM0 (Operation 1 done: resume when ready)\n"));
}

#[test]
fn marlin_metric() {
    let want = "\
; PatioCNC - test
; Stock 100 x 50 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
G0 Z5
; Tool: 1/8in flat -end- mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 1: outside, tool 3.175 mm
G0 X10 Y-2.5
G0 Z0.5
G1 Z0 F250
; Pass 1
G1 F800
G1 X20 Z-1
G1 X12.7 Y0
G0 Z5
M0 Change tool to 6 mm, then touch off Z 0 and resume
; Tool: 6 mm
G4 P130
G0 X0 Y0
; End of program";
    assert_eq!(
        text(Dialect::Marlin, &program(Dialect::Marlin, Units::Metric)),
        want
    );
    assert!(
        text(Dialect::Marlin, &program(Dialect::Marlin, Units::Imperial))
            .contains("\nG20 G90\n; Marlin: jog")
    );
}

#[test]
fn numbers_and_the_machines_own_code_in_every_dialect() {
    for d in Dialect::ALL {
        for units in [Units::Metric, Units::Imperial] {
            let plain = render(d, &program(d, units));
            let p = program(d, units);
            let code = props(&[
                (
                    START_CODE,
                    PropValue::Text("(start: dust shoe)\n  M8  \n\n".into()),
                ),
                (END_CODE, PropValue::Text("M9".into())),
            ]);
            let r = render_props(builtin(d), &p, &code);
            assert_eq!((r.start_lines, r.end_lines, r.numbered), (2, 1, false));
            // after the setup, before the first lift; the end code just before the last line
            let at = plain
                .lines
                .iter()
                .position(|l| l.starts_with("G0 Z"))
                .unwrap();
            let n = plain.lines.len();
            assert_eq!(r.lines.len(), n + 3);
            assert_eq!(&r.lines[..at], &plain.lines[..at], "{d:?}");
            let start = if d == Dialect::Marlin {
                "; start: dust shoe"
            } else {
                "(start: dust shoe)"
            };
            assert_eq!(
                &r.lines[at..at + 3],
                &[start.to_string(), "M8".into(), plain.lines[at].clone()],
                "{d:?}"
            );
            assert_eq!(
                &r.lines[n + 1..],
                &["M9".to_string(), plain.lines[n - 1].clone()],
                "{d:?}"
            );
            assert_eq!(&r.source[at..at + 2], &[None, None]);
            assert_eq!(r.source[n + 1], None);
            assert_eq!(r.source[at + 2], Some(p.meta.start_at));
            // line numbers come last and cover everything
            let mut code = code.clone();
            code.insert(LINE_NUMBERS.into(), PropValue::Bool(true));
            let num = render_props(builtin(d), &p, &code);
            assert!(num.numbered);
            assert_eq!(num.lines.len(), r.lines.len());
            for (i, (a, b)) in num.lines.iter().zip(&r.lines).enumerate() {
                assert_eq!(*a, format!("N{} {}", (i + 1) * 10, b));
            }
            assert_eq!(num.source, r.source);
        }
    }
}

#[test]
fn every_line_has_its_event() {
    for d in Dialect::ALL {
        let p = program(d, Units::Metric);
        let r = render(d, &p);
        assert_eq!(r.lines.len(), r.source.len());
        assert!(r.source.windows(2).all(|w| w[0] <= w[1]), "{d:?}: in order");
        // every event writes at least one line, and the setup block and the end say so for all of theirs
        let mut seen: Vec<usize> = r.source.iter().map(|s| s.unwrap()).collect();
        seen.dedup();
        assert_eq!(seen, (0..p.events.len()).collect::<Vec<_>>(), "{d:?}");
        let setup = p.events.iter().position(|e| *e == Event::Setup).unwrap();
        let n = r.source.iter().filter(|s| **s == Some(setup)).count();
        assert_eq!(
            n,
            match d {
                Dialect::Mach | Dialect::Marlin => 3,
                _ => 1,
            },
            "{d:?}"
        );
        assert_eq!(
            r.source
                .iter()
                .filter(|s| **s == Some(p.events.len() - 1))
                .count(),
            2,
            "{d:?}: park and end"
        );
        assert_eq!(
            (r.extension.as_str(), r.line_ending),
            ("nc", LineEnding::Lf)
        );
    }
}

/// The program as text with no arcs at all (what `arcs::text::fit_arcs` reads).
fn base(d: Dialect, p: &Program) -> Rendered {
    let mut q = p.clone();
    q.meta.troch.clear();
    render(d, &q)
}

#[test]
fn a_fitted_arc_comes_from_the_first_event_of_its_run() {
    let (p, first) = circle_program();
    let r = render_arcs(Dialect::Grbl, &p);
    let plain = base(Dialect::Grbl, &p).lines;
    assert_eq!(
        r.lines,
        crate::arcs::text::fit_arcs(&plain, 3, 1.0).0,
        "the same text as fitting the lines"
    );
    assert!(r.arcs >= 2 && r.troch_arcs == 0, "{} arcs", r.arcs);
    let arcs: Vec<usize> = (0..r.lines.len())
        .filter(|&i| r.lines[i].starts_with("G2 ") || r.lines[i].starts_with("G3 "))
        .collect();
    assert_eq!(arcs.len(), r.arcs);
    // the first arc starts the circle: its source is the first cut of the circle, and its feed is that cut's
    assert_eq!(r.source[arcs[0]], Some(first));
    assert!(r.lines[arcs[0]].ends_with(" F800"), "{}", r.lines[arcs[0]]);
    // each later arc comes from an event further along the circle; the lines around keep their own events
    assert!(arcs.windows(2).all(|w| r.source[w[0]] < r.source[w[1]]));
    assert!(r.source[*arcs.last().unwrap()].unwrap() < first + 48);
    let after = arcs.last().unwrap() + 1;
    assert_eq!(
        (r.lines[after].as_str(), r.source[after]),
        ("G0 Z5", Some(first + 48))
    );
    assert_eq!(
        r.source[..arcs[0]].to_vec(),
        vec![Some(0), Some(1), Some(2), Some(3)]
    );
    // in inches too
    let mut pi = p.clone();
    pi.meta.units = Units::Imperial;
    assert_eq!(
        render_arcs(Dialect::Grbl, &pi).lines,
        crate::arcs::text::fit_arcs(&base(Dialect::Grbl, &pi).lines, 4, 25.4).0
    );
}

#[test]
fn only_the_trochoidal_ranges_are_fitted_without_arcs() {
    let (mut p, first) = circle_program();
    let plain = render(Dialect::Grbl, &p);
    assert!(
        plain
            .lines
            .iter()
            .all(|l| !l.starts_with("G3 ") && !l.starts_with("G2 "))
            && plain.troch_arcs == 0
    );
    // the range starts a few events before the loops, so the fitter knows where the tool is
    p.meta.troch = vec![(first - 2, first + 48)];
    let r = render(Dialect::Grbl, &p);
    assert!(r.troch_arcs >= 2 && r.arcs == 0);
    // (the GRBL setup is one line, so event i is line i up to the end)
    let base_lines = plain.lines.clone();
    let (fitted, _) = crate::arcs::text::fit_arcs(&base_lines[first - 2..first + 48], 3, 1.0);
    assert_eq!(&r.lines[first - 2..first - 2 + fitted.len()], &fitted[..]);
    assert_eq!(&r.lines[..first - 2], &base_lines[..first - 2]);
    assert_eq!(
        &r.lines[first - 2 + fitted.len()..],
        &base_lines[first + 48..]
    );
    assert!(r.source.windows(2).all(|w| w[0] <= w[1]));
    // a range that holds no arc changes nothing
    p.meta.troch = vec![(0, 3)];
    assert_eq!(render(Dialect::Grbl, &p), plain);
    // a range that starts right at the loops knows where the tool is from the moves before it: the same text as the range that starts
    // before them (`a_range_starts_from_where_the_program_has_the_tool`)
    p.meta.troch = vec![(first, first + 48)];
    assert_eq!(render(Dialect::Grbl, &p).lines, r.lines);
}

#[test]
fn operation_markers_write_nothing_and_do_not_break_a_run() {
    let (mut p, first) = circle_program();
    let r0 = render_arcs(Dialect::Grbl, &p);
    // markers in the middle of the circle: no line, and the same arcs
    p.events
        .insert(first + 10, Event::OperationEnd { index: 0 });
    p.events.insert(
        first + 11,
        Event::OperationStart {
            index: 1,
            name: "pocket".into(),
        },
    );
    let r = render_arcs(Dialect::Grbl, &p);
    assert_eq!(r.lines, r0.lines);
    assert_eq!(r.arcs, r0.arcs);
}

#[test]
fn stops_are_read_back() {
    let mut p = Program {
        meta: Meta::default(),
        events: vec![stop("Change tool"), stop("Set Z0 (here); then go")],
    };
    for d in Dialect::ALL {
        let r = render(d, &p);
        assert_eq!(stop_message(&r.lines[0]), Some("Change tool"), "{d:?}");
        let want = if d == Dialect::Marlin {
            "Set Z 0 here then go"
        } else {
            "Set Z0 (here); then go"
        };
        assert_eq!(
            stop_message(&r.lines[1]).map(|m| m.trim_end_matches(')')),
            Some(want.trim_end_matches(')')),
            "{d:?}: {}",
            r.lines[1]
        );
    }
    assert_eq!(render(Dialect::Grbl, &p).lines[0], "M0 ; Change tool");
    assert_eq!(render(Dialect::Mach, &p).lines[0], "M0 (Change tool)");
    assert_eq!(render(Dialect::Marlin, &p).lines[0], "M0 Change tool");
    // a message the plain filter empties still writes its stop, with the space after M0 (as Marlin's stop always did)
    p.events = vec![stop(";;;")];
    assert_eq!(render(Dialect::Marlin, &p).lines, vec!["M0 ".to_string()]);
    assert_eq!(stop_message("M0"), None);
    assert_eq!(
        number_lines(vec!["G21".into(), "M2".into()]),
        vec!["N10 G21".to_string(), "N20 M2".to_string()]
    );
}

// ---------- the built-ins: lint ----------

#[test]
fn every_builtin_loads_and_renders_the_test_program() {
    for d in Dialect::ALL {
        let p = builtin(d);
        // loading checked every template against the known words, variables, flags and properties
        let again = Package::load("again", d.source()).unwrap();
        assert_eq!((again.name(), again.caps()), (p.name(), p.caps()));
        assert_eq!(p.name(), d.name());
        assert_eq!(p.file(), format!("builtin:{}/post.toml", d.key()));
        assert!(p.is_builtin() && !again.is_builtin());
        // the well-known properties, with their titles and defaults
        assert_eq!(
            p.properties()
                .iter()
                .map(|q| (q.key.as_str(), q.kind.clone(), q.default.clone()))
                .collect::<Vec<_>>(),
            vec![
                (ARCS, PropKind::Bool, PropValue::Bool(false)),
                (END_CODE, PropKind::Text, PropValue::Text(String::new())),
                (LINE_NUMBERS, PropKind::Bool, PropValue::Bool(false)),
                (START_CODE, PropKind::Text, PropValue::Text(String::new()))
            ],
            "{d:?}"
        );
        assert!(
            p.properties().iter().all(|q| q.title.len() > q.key.len()),
            "{d:?}: titles"
        );
        for units in [Units::Metric, Units::Imperial] {
            let mut prog = test_program(p.caps());
            prog.meta.units = units;
            let r = p
                .render(&prog, &ctx())
                .unwrap_or_else(|e| panic!("{d:?}: {e}"));
            assert!(
                r.notes.is_empty()
                    && r.lines.len() == r.source.len()
                    && r.lines.len() > prog.events.len() / 2,
                "{d:?}"
            );
            assert!(
                r.lines.iter().any(|l| l.starts_with("G3 X")),
                "{d:?}: the arc"
            );
            assert!(
                r.lines.iter().all(|l| l.is_ascii() && !l.trim().is_empty()),
                "{d:?}"
            );
            assert_eq!(
                r.lines.iter().filter(|l| l.starts_with("M0 ")).count(),
                if p.caps().spindle == SpindleCtl::Manual {
                    5
                } else if p.caps().tool_change == ToolChangeMode::Manual {
                    2
                } else {
                    1
                },
                "{d:?}"
            );
        }
    }
}

#[test]
fn the_builtins_capabilities() {
    let caps = |d| builtin(d).caps().clone();
    for d in [Dialect::Grbl, Dialect::GrblHal, Dialect::FluidNc] {
        assert_eq!(caps(d), Caps::default(), "{d:?}");
    }
    // Mach3 / LinuxCNC changes tools itself but numbers them by first use (`tool_numbers = "first_use"` in its manifest)
    assert_eq!(
        caps(Dialect::Mach),
        Caps {
            tool_change: ToolChangeMode::Atc,
            tool_numbers: ToolNumbers::FirstUse,
            wcs_count: 9,
            ..Caps::default()
        }
    );
    assert_eq!(
        caps(Dialect::Marlin),
        Caps {
            spindle: SpindleCtl::Manual,
            dwell: DwellUnit::Milliseconds,
            comments: CommentStyle::Semicolon,
            wcs_count: 1,
            ..Caps::default()
        }
    );
    // the work offset of a project is its machine's post's
    for d in Dialect::ALL {
        for wcs in 0..10u8 {
            let mut p = crate::shapes::blank_project().data;
            p.job.wcs = wcs;
            p.machine = Some(Machine {
                post: Some(d.post_ref()),
                ..Machine::default()
            });
            assert_eq!(builtin(d).caps().wcs_name(wcs), p.wcs_name(), "{d:?} {wcs}");
            assert_eq!(p.wcs_count(), builtin(d).caps().wcs_count as usize);
        }
    }
    assert_eq!(caps(Dialect::Mach).wcs_name(6), "G59.1");
    assert_eq!(caps(Dialect::Grbl).wcs_name(6), "G54");
    assert_eq!(caps(Dialect::Marlin).wcs_name(2), "G54");
}

#[test]
fn a_builtin_is_named_by_its_reference_only() {
    let names: Vec<(&str, &str)> = Dialect::ALL.iter().map(|d| (d.key(), d.name())).collect();
    assert_eq!(
        names,
        [
            ("grbl", "GRBL"),
            ("grblhal", "grblHAL"),
            ("fluidnc", "FluidNC"),
            ("mach", "Mach3 / LinuxCNC"),
            ("marlin", "Marlin (no spindle control)")
        ]
    );
    for d in Dialect::ALL {
        assert_eq!(
            (Dialect::from_ref(&d.post_ref()), Dialect::from_key(d.key())),
            (Some(d), Some(d))
        );
    }
    for v in ["", "mach", "grbl", "builtin:", "builtin:fanuc", "local"] {
        assert_eq!(Dialect::from_ref(v), None, "{v}");
    }
}
