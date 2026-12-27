//! The text of whole programs from `toolpath::generate`, dialect by dialect.
use crate::model::*;
use crate::post::Dialect;
use crate::post::PropValue;
use crate::toolpath::generate;

/// The project on a machine with this built-in post.
fn on(d: &mut ProjectData, post: Dialect) {
    d.machine.get_or_insert_with(Machine::default).post = Some(post.post_ref());
}
fn set(d: &mut ProjectData, key: &str, v: PropValue) {
    let m = d.machine.get_or_insert_with(Machine::default);
    crate::machines::set_prop(m, key, v);
}

fn drill_project(depth: f64, pass: Option<f64>) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    d.loops.clear();
    d.loops.push(crate::shapes::new_circle(
        [100.0, 20.0],
        1.5,
        crate::ids::OperationId::from_wire(1),
    ));
    d.loops.push(crate::shapes::new_circle(
        [10.0, 10.0],
        1.5,
        crate::ids::OperationId::from_wire(1),
    ));
    d.loops.push(crate::shapes::new_circle(
        [12.0, 30.0],
        1.5,
        crate::ids::OperationId::from_wire(1),
    ));
    d.ops.clear();
    let mut p = crate::shapes::default_op_params(&d.tools[0].id);
    p.kind = crate::opkind::OpKind::Drill;
    p.depth = depth;
    p.pass_depth = pass;
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        p,
    });
    d
}

#[test]
fn line_numbers_are_optional() {
    let mut d = drill_project(3.0, None);
    let plain = generate(&d, Units::Metric).unwrap();
    assert!(!plain.lines[0].starts_with('N') && !plain.numbered);
    set(&mut d, crate::post::LINE_NUMBERS, PropValue::Bool(true));
    let n = generate(&d, Units::Metric).unwrap();
    assert!(n.numbered);
    assert_eq!(n.lines.len(), plain.lines.len());
    assert_eq!(n.lines[0], format!("N10 {}", plain.lines[0]));
    assert!(n.lines[n.lines.len() - 1].starts_with(&format!("N{} M2", n.lines.len() * 10)));
    // same moves and time either way
    assert_eq!(n.moves.len(), plain.moves.len());
    // the setting survives a save and load, with the machine
    let j = serde_json::to_string(&d).unwrap();
    assert!(
        serde_json::from_str::<ProjectData>(&j).unwrap().numbered()
            && j.contains("\"post_props\":{\"line_numbers\":true}"),
        "{j}"
    );
}

#[test]
fn the_machines_own_start_and_end_code_is_added() {
    let mut d = drill_project(3.0, None);
    let plain = generate(&d, Units::Metric).unwrap();
    set(
        &mut d,
        crate::post::START_CODE,
        PropValue::Text("M3 S8000\n\n  G4 P2  \n".into()),
    );
    set(
        &mut d,
        crate::post::END_CODE,
        PropValue::Text("G53 G0 X0 Y200".into()),
    );
    let o = generate(&d, Units::Metric).unwrap();
    assert_eq!(o.lines.len(), plain.lines.len() + 3);
    // after the setup lines, before the first tool; the end block just before the final M2
    let i = o.lines.iter().position(|l| l == "M3 S8000").unwrap();
    assert_eq!(o.lines[i + 1], "G4 P2");
    assert_eq!(&o.lines[..i], &plain.lines[..i]);
    let n = o.lines.len();
    assert_eq!(
        &o.lines[n - 3..],
        &[
            "G0 X0 Y0".to_string(),
            "G53 G0 X0 Y200".to_string(),
            "M2".to_string()
        ][..]
    );
    // the moves and the time do not change, and the notes say so
    assert_eq!(o.moves.len(), plain.moves.len());
    assert!(o
        .notes
        .iter()
        .any(|x| x.contains("2 start lines") && x.contains("1 end line")));
    // line numbers cover them too
    set(&mut d, crate::post::LINE_NUMBERS, PropValue::Bool(true));
    let nn = generate(&d, Units::Metric).unwrap();
    assert!(nn.lines[i].ends_with("M3 S8000") && nn.lines[i].starts_with('N'));
    // an empty box adds nothing
    set(&mut d, crate::post::LINE_NUMBERS, PropValue::Bool(false));
    set(
        &mut d,
        crate::post::START_CODE,
        PropValue::Text("  \n".into()),
    );
    set(
        &mut d,
        crate::post::END_CODE,
        PropValue::Text(String::new()),
    );
    assert_eq!(generate(&d, Units::Metric).unwrap().lines, plain.lines);
    // saved with the machine, as its post's properties
    let j = serde_json::to_string(d.machine.as_ref().unwrap()).unwrap();
    assert!(
        !j.contains("end_code")
            && j.contains("\"start_code\":\"  \\n\"")
            && !j.contains("startCode"),
        "{j}"
    );
}

#[test]
fn mach_dialect_has_its_own_header_tool_changes_and_end() {
    let mut d = drill_project(3.0, None);
    // a second operation with a different tool
    let t2 = d.tools[1].id.clone();
    let mut p = crate::shapes::default_op_params(&t2);
    p.kind = crate::opkind::OpKind::Drill;
    p.depth = 3.0;
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(2).unwrap(),
        p,
    });
    d.loops.push(crate::shapes::new_circle(
        [80.0, 40.0],
        1.0,
        crate::ids::OperationId::from_wire(2),
    ));
    let grbl = generate(&d, Units::Metric).unwrap();
    assert!(
        grbl.gcode().contains("M0 ; Change tool")
            && grbl.lines.last().unwrap() == "M2"
            && !grbl.gcode().contains("M6")
    );

    on(&mut d, Dialect::Mach);
    let o = generate(&d, Units::Metric).unwrap();
    let g = o.gcode();
    assert!(o.lines[0].contains("Mach3"));
    assert!(g.contains("G21 G90 G17 G94") && g.contains("G40 G49 G80") && g.contains("\nG54"));
    let m6: Vec<&String> = o.lines.iter().filter(|l| l.contains("M6")).collect();
    assert_eq!(m6.len(), 2, "{m6:?}");
    assert!(m6[0].starts_with("T1 M6") && m6[1].starts_with("T2 M6"));
    assert!(m6.iter().all(|l| l.is_ascii()), "{m6:?}");
    assert!(!g.contains("M0"));
    // the spindle starts after the first tool is in
    let (i6, i3) = (
        o.lines.iter().position(|l| l.starts_with("T1")).unwrap(),
        o.lines.iter().position(|l| l.starts_with("M3")).unwrap(),
    );
    assert!(i6 < i3);
    assert_eq!(o.lines.last().unwrap(), "M30");
    // the same moves as the GRBL output, but for its lift after the change by hand and the way down from the changer after both M6
    assert_eq!(o.moves.len() + 1, grbl.moves.len() + 2);
    let j = serde_json::to_string(&d).unwrap();
    assert_eq!(
        serde_json::from_str::<ProjectData>(&j).unwrap().post_name(),
        "Mach3 / LinuxCNC"
    );
}

#[test]
fn marlin_output_has_no_spindle_words_and_asks_the_operator() {
    let mut d = drill_project(3.0, None);
    let t2 = d.tools[1].id.clone();
    let mut p = crate::shapes::default_op_params(&t2);
    p.kind = crate::opkind::OpKind::Drill;
    p.depth = 3.0;
    d.ops.push(Operation {
        name: String::new(),
        id: crate::ids::OperationId::from_wire(2).unwrap(),
        p,
    });
    d.loops.push(crate::shapes::new_circle(
        [80.0, 40.0],
        1.0,
        crate::ids::OperationId::from_wire(2),
    ));
    let grbl = generate(&d, Units::Metric).unwrap();
    on(&mut d, Dialect::Marlin);
    let o = generate(&d, Units::Metric).unwrap();
    assert!(o.lines[0].contains("Marlin"), "{}", o.lines[0]);
    for bad in ["M3", "M5", "M2", "M30", "M6", "G54", "G17", "G94", "G4 "] {
        assert!(
            !o.lines.iter().any(|l| l.contains(bad)),
            "{bad} in {:?}",
            o.lines
                .iter()
                .filter(|l| l.contains(bad))
                .collect::<Vec<_>>()
        );
    }
    assert!(
        o.lines
            .iter()
            .all(|l| l.starts_with("; ") || !(l.contains('(') || l.contains(')'))),
        "a bracket comment is left"
    );
    let stops: Vec<&String> = o.lines.iter().filter(|l| l.starts_with("M0 ")).collect();
    assert!(
        stops.iter().any(|l| l.contains("Start the spindle at")),
        "{stops:?}"
    );
    assert!(
        stops
            .iter()
            .any(|l| l.contains("Stop the spindle and change tool")),
        "{stops:?}"
    );
    assert!(
        stops.last().unwrap().contains("Stop the spindle"),
        "{stops:?}"
    );
    // a message is plain text with no letter touching a number
    assert!(
        stops
            .iter()
            .all(|l| !l.contains(';') && !l.contains("Z0") && l.is_ascii()),
        "{stops:?}"
    );
    // the same moves as GRBL, and the checker and the preview read it without complaint
    assert_eq!(o.moves.len(), grbl.moves.len());
    assert!(
        !o.notes.iter().any(|n| n.contains("spindle")),
        "{:?}",
        o.notes
    );
    let r = crate::replay::replay(&o.lines, &d);
    assert!(r.info.iter().any(
        |i| matches!(&i.kind, crate::replay::Kind::Stop(m) if m.starts_with("Start the spindle"))
    ));
    assert!(r
        .info
        .iter()
        .any(|i| matches!(&i.kind, crate::replay::Kind::Tool(_))));
    assert_eq!((d.wcs_count(), d.dwell_p_seconds()), (1, 0.001));
    // numbered lines keep working
    set(&mut d, crate::post::LINE_NUMBERS, PropValue::Bool(true));
    let n = generate(&d, Units::Metric).unwrap();
    assert!(n.lines.iter().all(|l| l.starts_with('N')));
    assert_eq!(
        serde_json::from_str::<ProjectData>(&serde_json::to_string(&d).unwrap())
            .unwrap()
            .post_name(),
        "Marlin (no spindle control)"
    );
}

/// The same job with controller-safe ASCII and with pasted operator text must
/// produce exactly the same blocks, including the drill order and every depth.
#[test]
fn operator_text_keeps_numbers_and_never_changes_motion() {
    let mut seed = 0x4012_6d89_u32;
    for _ in 0..32 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let mut d = drill_project(1.0 + f64::from(seed % 800) / 100., Some(1.));
        on(&mut d, Dialect::Grbl);
        d.loops.rotate_left((seed % 3) as usize);
        let n = 1 + seed % 50;
        let mut run = |start: &str, end: &str, pause: String| {
            set(
                &mut d,
                crate::post::START_CODE,
                PropValue::Text(start.into()),
            );
            set(&mut d, crate::post::END_CODE, PropValue::Text(end.into()));
            d.ops[0].p.pause = Some(pause);
            generate(&d, Units::Metric).unwrap().program_text()
        };
        let expected = run(
            "M8 (Mist {on})",
            "M9 (Mist {off})",
            format!("Z-{n} mm for 5-10 s"),
        );
        let actual = run(
            "M8 (Mist! {on})",
            "M9 (Mist {off!})",
            format!("Z−{n} mm for 5–10 s!"),
        );
        assert!(actual.contains(&format!("Z-{n} mm for 5-10 s")));
        assert_eq!(actual, expected);
    }
}
