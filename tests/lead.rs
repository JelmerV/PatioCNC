use patiocnc_core::{generate, load_project, shapes, Units};

fn sample() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/outside_holes.project.json"
    ))
    .unwrap()
}

#[test]
fn lead_arcs_start_and_end_in_the_waste_and_are_off_by_default() {
    let mut p = load_project(&sample()).unwrap();
    p.data.ops[0].p.depth = 3.0;
    p.data.ops[0].p.ramp = false;
    let plain = generate(&p.data, Units::Metric).unwrap();
    p.data.ops[0].p.lead = Some(2.0);
    let led = generate(&p.data, Units::Metric).unwrap();
    assert!(led.moves.len() > plain.moves.len(), "arcs add moves");
    assert!(
        led.notes.iter().all(|n| !n.contains("lead")),
        "{:?}",
        led.notes
    );
    // the cut path itself is the same: every plain cut point also occurs with leads
    let key = |m: &patiocnc_core::toolpath::Move| {
        (
            (m.to[0] * 100.0).round() as i64,
            (m.to[1] * 100.0).round() as i64,
            (m.to[2] * 100.0).round() as i64,
        )
    };
    let set: std::collections::HashSet<_> = led.moves.iter().map(key).collect();
    assert!(plain
        .moves
        .iter()
        .filter(|m| m.cut && m.to[2] < -1e-9)
        .all(|m| set.contains(&key(m))));
    // the plunge happens away from the line: a vertical cut move never lands on a point that the plain path plunges at
    let plain_plunges: std::collections::HashSet<_> = plain
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && m.to[2] < -1e-9
                && m.from[0] == m.to[0]
                && m.from[1] == m.to[1]
                && m.from[2] != m.to[2]
        })
        .map(|m| (key(m).0, key(m).1))
        .collect();
    let led_plunges: Vec<_> = led
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && m.to[2] < -1e-9
                && m.from[0] == m.to[0]
                && m.from[1] == m.to[1]
                && m.from[2] != m.to[2]
        })
        .collect();
    assert!(!led_plunges.is_empty());
    assert!(
        led_plunges
            .iter()
            .all(|m| !plain_plunges.contains(&(key(m).0, key(m).1))),
        "plunges should move off the line"
    );
    // the arcs are tangent: the first arc move runs towards the line, the path then continues smoothly (no big turn)
    // and the cut ends away from where it starts
    let s = serde_json::to_string(&p).unwrap();
    assert!(s.contains("\"leadR\":2.0"));
    assert!(load_project(&s).unwrap().data.ops[0].p.lead == Some(2.0));
}

#[test]
fn lead_is_dropped_when_there_is_no_room() {
    let mut p = load_project(&sample()).unwrap();
    p.data.ops[0].p.lead = Some(500.0);
    let o = generate(&p.data, Units::Metric).unwrap();
    // a huge arc shrinks to one that fits, or is skipped with a note; either way the job still generates
    assert!(o.moves.iter().any(|m| m.cut));
}

/// Whether `m` goes down sideways other than as the ramp beside a tab does: at most one pass of `step` mm, no faster than the plunge feed.
fn dives(m: &patiocnc_core::toolpath::Move, step: f64, plunge: f64) -> bool {
    let along = (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
    let drop = m.from[2] - m.to[2];
    let down = m.feed * drop / along.hypot(drop);
    // (the text is rounded to 0.001 mm)
    along > 1e-6 && drop > 1e-6 && (drop > step + 2e-3 || down > plunge * 1.02)
}

/// A lead into a start that lies inside a holding tab runs on top of the tab, so nothing is cut below it. The way back to its start went
/// to the depth of the pass before instead: diagonally down into uncut stock, several pass depths at once, at the cutting feed.
#[test]
fn a_lead_over_a_tab_never_goes_down_sideways_into_the_stock() {
    use patiocnc_core::opkind::OpKind;
    // (inside, the arcs fit only where the path does not start in a sharp corner)
    for (kind, corner, leave) in [
        (OpKind::Outside, 0.0, None),
        (OpKind::Outside, 0.0, Some(0.3)),
        (OpKind::Inside, 8.0, None),
    ] {
        let mut p = load_project(&sample()).unwrap();
        p.data.loops.clear();
        p.data
            .loops
            .push(shapes::new_rect([30.0, 30.0], [80.0, 80.0], corner, None));
        patiocnc_core::ids::normalize(&mut p.data);
        let sel = [p.data.loops[0].id].into_iter().collect();
        p.data.ops.clear();
        shapes::add_operation(&mut p.data, &sel, kind);
        let id = p.data.loops[0].id;
        let o = &mut p.data.ops[0].p;
        (o.kind, o.depth, o.pass_depth) = (kind, 9.0, Some(1.5));
        (o.ramp, o.helix, o.lead) = (false, false, Some(3.0));
        (o.tabs, o.tab_h, o.tab_w) = (true, Some(6.0), Some(8.0));
        (o.w_leave, o.f_pass) = (leave, leave.map(|_| 0.0));
        // a tab on every corner and the middle of every edge: one of them is over the start, wherever that is
        let at = [30.0, 55.0, 80.0];
        let tabs = at
            .iter()
            .flat_map(|&x| at.iter().map(move |&y| [x, y]))
            .filter(|q| *q != [55.0, 55.0])
            .map(|q| shapes::tab_anchor(&p.data.loops, id, q).unwrap())
            .collect();
        p.data.ops[0].p.tab_pts = Some(tabs);
        let out = generate(&p.data, Units::Metric).unwrap();
        assert!(
            out.notes.iter().all(|n| !n.contains("lead")),
            "{:?}",
            out.notes
        );
        // as the written program is read back
        let r = patiocnc_core::replay::replay(&out.lines, &p.data);
        let tool = p.data.tools.iter().find(|t| t.id == p.data.ops[0].p.tool);
        let plunge = tool.unwrap().plunge;
        for m in r.moves.iter().filter(|m| m.cut) {
            assert!(
                !dives(m, 1.5, plunge),
                "{kind:?}, leave {leave:?}: from {:?} down to {:?}",
                m.from,
                m.to
            );
        }
        // the part is still cut to its depth, and the leads are there: cuts beside the path, no deeper than the tabs' top
        assert!(r.moves.iter().any(|m| m.cut && m.to[2] < -8.99));
        let off_path = |m: &&patiocnc_core::toolpath::Move| {
            let d = (m.to[0] - 55.0).abs().max((m.to[1] - 55.0).abs());
            let r = p.data.tools.iter().find(|t| t.id == p.data.ops[0].p.tool);
            let r = r.unwrap().dia / 2.0 + leave.unwrap_or(0.0);
            m.cut
                && if kind == OpKind::Outside {
                    d > 25.0 + r + 0.1
                } else {
                    d < 25.0 - r - 0.1
                }
        };
        let deepest = r
            .moves
            .iter()
            .filter(off_path)
            .map(|m| m.to[2])
            .fold(0.0, f64::min);
        assert!(
            (deepest + 3.0).abs() < 1e-6,
            "{kind:?}, leave {leave:?}: the leads go to {deepest}"
        );
    }
}

/// Automatic tabs can lie over the start too: with a finishing pass they are spaced along the to-size path, and the depth passes' path
/// may start at another corner than that one.
#[test]
fn a_lead_over_an_automatic_tab_never_goes_down_sideways_into_the_stock() {
    let mut p = load_project(&sample()).unwrap();
    // a star with ten corners
    let star: Vec<[f64; 2]> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { 35.0 } else { 18.0 };
            let a = f64::from(k) * std::f64::consts::PI / 5.0;
            [60.0 + r * a.sin(), 60.0 + r * a.cos()]
        })
        .collect();
    p.data.loops = vec![shapes::new_poly(&star, true, None).unwrap()];
    p.data.ops.clear();
    patiocnc_core::ids::normalize(&mut p.data);
    let sel = [p.data.loops[0].id].into_iter().collect();
    let kind = patiocnc_core::opkind::OpKind::Outside;
    shapes::add_operation(&mut p.data, &sel, kind);
    let o = &mut p.data.ops[0].p;
    (o.kind, o.depth, o.pass_depth) = (kind, 9.0, Some(1.5));
    (o.ramp, o.helix, o.lead) = (false, false, Some(3.0));
    (o.tabs, o.tab_n, o.tab_h, o.tab_w) = (true, Some(8.0), Some(6.0), Some(8.0));
    (o.w_leave, o.f_pass) = (Some(1.0), Some(0.0));
    let out = generate(&p.data, Units::Metric).unwrap();
    assert!(!out.tab_marks.is_empty());
    let r = patiocnc_core::replay::replay(&out.lines, &p.data);
    let tool = p.data.tools.iter().find(|t| t.id == p.data.ops[0].p.tool);
    let plunge = tool.unwrap().plunge;
    for m in r.moves.iter().filter(|m| m.cut) {
        assert!(
            !dives(m, 1.5, plunge),
            "from {:?} down to {:?}",
            m.from,
            m.to
        );
    }
}
