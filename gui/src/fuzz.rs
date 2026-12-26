//! Random sequences of the things a person does in the window, with checks after every step.
//!
//! The actions are the App's own (draw, delete, duplicate, offset, combine, group, add and remove operations, change the stock, undo,
//! redo...). After each one the project must still make sense (no selection or tab pointing at a shape that is gone, no shape in an
//! operation that does not exist...), the toolpath must still generate, and a frame of the window must draw without panicking and
//! without egui reporting two widgets with the same ID. At the end, undoing everything must give back the first project and redoing
//! everything the last one.
//!
//!   cargo test fuzz                                       (a few sequences)
//!   COUNT=500 SEED=1 cargo test --release fuzz -- --ignored --nocapture
use crate::app::*;
use eframe::egui;
use patiocnc_core::ids::OperationId;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes::{self, Drawing};
use patiocnc_core::{history::Kind, model::LoopData};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() % 100_000) as f64 / 100_000.0 * (hi - lo)
    }
}

/// A shape as the drawing tools make it, in operation `op`.
fn random_drawing(r: &mut Rng, w: f64, h: f64, op: Option<OperationId>) -> Option<LoopData> {
    let a = [r.f(0.0, w), r.f(0.0, h)];
    let b = [a[0] + r.f(1.0, 60.0), a[1] + r.f(1.0, 60.0)];
    let radius = r.f(0.0, 8.0);
    let drawing = match r.below(4) {
        0 => Drawing::Rect { a, b, radius },
        1 => Drawing::Ellipse { a, b },
        2 => Drawing::Polygon {
            centre: a,
            radius: 2.0 + radius,
            angle: r.f(0.0, 6.0),
            corners: 3 + r.below(6) as u32,
            ratio: (r.below(2) == 0).then_some(0.5),
        },
        _ => Drawing::Line {
            points: vec![a, b, [b[0], a[1]]],
            closed: r.below(2) == 0,
        },
    };
    let mut l = drawing.shape()?;
    l.set_operation(op);
    Some(l)
}

fn random_loop(r: &mut Rng, w: f64, h: f64, op: Option<OperationId>) -> Option<LoopData> {
    if r.below(2) == 0 {
        return random_drawing(r, w, h, op);
    }
    let (x, y) = (r.f(0.0, w), r.f(0.0, h));
    match r.below(4) {
        0 => Some(shapes::new_rect(
            [x, y],
            [x + r.f(1.0, 60.0), y + r.f(1.0, 60.0)],
            if r.below(3) == 0 { r.f(0.0, 5.0) } else { 0.0 },
            op,
        )),
        1 => Some(shapes::new_circle([x, y], r.f(1.0, 30.0), op)),
        2 => {
            let n = 3 + r.below(4);
            let pts: Vec<[f64; 2]> = (0..n)
                .map(|_| [x + r.f(-40.0, 40.0), y + r.f(-40.0, 40.0)])
                .collect();
            shapes::new_poly(&pts, true, op)
        }
        _ => {
            let pts = [
                [x, y],
                [x + r.f(-40.0, 40.0), y + r.f(-40.0, 40.0)],
                [x + r.f(-40.0, 40.0), y + r.f(-40.0, 40.0)],
            ];
            shapes::new_poly(&pts, false, op)
        }
    }
}

/// What must hold after any action.
fn broken(a: &App) -> Vec<String> {
    let d = a.doc.data();
    let mut bad = vec![];
    let n = d.loops.len();
    if let Some(id) = a.doc.selection().iter().find(|id| {
        !d.loops.iter().any(|l| l.id == **id) && !d.instances.iter().any(|i| i.id == **id)
    }) {
        bad.push(format!(
            "the selection holds shape {id} which does not exist, and there are {n} shapes"
        ));
    }
    // Parts: ids unique across shapes, Parts, Part shapes and instances; every instance places a Part; every Part is placed; a Part's
    // tabs sit on its own shapes
    let total = d.loops.len()
        + d.parts
            .iter()
            .map(|p| 1 + p.loops.len() + p.children.len())
            .sum::<usize>()
        + d.instances.len();
    if patiocnc_core::ids::all_ids(d).len() != total {
        bad.push(format!(
            "ids repeat across shapes, parts and instances ({total} things)"
        ));
    }
    if let Err(e) = patiocnc_core::nesting::check(d) {
        bad.push(format!("nested groups: {e}"));
    }
    if let Some(i) = d
        .instances
        .iter()
        .find(|i| !d.parts.iter().any(|p| p.id == i.part))
    {
        bad.push(format!(
            "instance {} places part {} which does not exist",
            i.id, i.part
        ));
    }
    let used = patiocnc_core::nesting::used(d);
    if let Some(p) = d.parts.iter().find(|p| !used.contains(&p.id)) {
        bad.push(format!("part {} has no instance", p.id));
    }
    if let Some(p) = d
        .parts
        .iter()
        .find(|p| p.tabs.iter().any(|t| !p.loops.iter().any(|l| l.id == t.s)))
    {
        bad.push(format!(
            "part {} has a tab on a shape it does not hold",
            p.id
        ));
    }
    if d.sid >= patiocnc_core::ids::EXPANDED_ID {
        bad.push(format!("sid {} reached EXPANDED_ID", d.sid));
    }
    let mut seen_sids = std::collections::HashSet::with_capacity(n);
    for (i, l) in d.loops.iter().enumerate() {
        if l.id == patiocnc_core::ids::ObjectId::NONE
            || l.id.get() >= patiocnc_core::ids::EXPANDED_ID
        {
            bad.push(format!("shape {i} has reserved id {}", l.id));
        } else if !seen_sids.insert(l.id) {
            bad.push(format!("shape id {} repeats at {i}", l.id));
        }
    }
    let ids: Vec<OperationId> = d.ops.iter().map(|o| o.id).collect();
    let mut uniq = ids.clone();
    uniq.sort_unstable();
    uniq.dedup();
    if uniq.len() != ids.len() {
        bad.push(format!("operation ids repeat: {ids:?}"));
    }
    if let Some(l) = d
        .loops
        .iter()
        .position(|l| l.ops.iter().any(|id| !ids.contains(id)))
    {
        bad.push(format!(
            "shape {l} belongs to operation {} which does not exist",
            d.loops[l].first_operation().map_or(0, OperationId::get)
        ));
    }
    if let Some(h) = d.hidden_ops.iter().find(|h| !ids.contains(h)) {
        bad.push(format!("hidden operation {h} does not exist"));
    }
    if let Some(id) = d.act.filter(|id| !ids.contains(id)) {
        bad.push(format!("the active operation {} does not exist", id));
    }
    for o in &d.ops {
        if let Some(t) =
            o.p.tab_pts
                .as_ref()
                .and_then(|v| v.iter().find(|t| !d.loops.iter().any(|l| l.id == t.s)))
        {
            bad.push(format!(
                "operation {} has a tab on shape {} which does not exist, and there are {n} shapes",
                o.id, t.s
            ));
        }
    }
    if let Some(l) = d
        .loops
        .iter()
        .position(|l| l.grp.is_some_and(|g| !d.groups.iter().any(|x| x.id == g)))
    {
        bad.push(format!("shape {l} is in a group that does not exist"));
    }
    if let Some(l) = d
        .loops
        .iter()
        .position(|l| l.pts.len() % 2 != 0 || l.pts.is_empty())
    {
        bad.push(format!(
            "shape {l} has {} coordinates",
            d.loops[l].pts.len()
        ));
    }
    bad
}

/// Waits for the toolpath of the current project, like the main loop does between frames.
pub(crate) fn settle(a: &mut App) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    for _ in 0..30000 {
        a.poll_generation();
        if a.tp.state.gen_pending {
            a.start_generation();
        }
        if !a.gen_stale() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    if t0.elapsed().as_secs() >= 5 {
        let d = a.doc.data();
        eprintln!(
            "SLOW {:?}: stock {}x{}, {} shapes, ops {:?}",
            t0.elapsed(),
            d.stock.w,
            d.stock.h,
            d.loops.len(),
            d.ops
                .iter()
                .map(|o| (o.p.kind, o.p.depth, o.p.tool.clone()))
                .collect::<Vec<_>>()
        );
        if let (Some(dir), Ok(j)) = (
            std::env::var_os("FUZZ_DUMP"),
            patiocnc_core::save_project(a.doc.file()),
        ) {
            let _ = std::fs::write(
                std::path::Path::new(&dir).join(format!("slow-{}.json", t0.elapsed().as_secs())),
                j,
            );
        }
        for t in &d.tools {
            eprintln!(
                "  tool {} {} dia {} so {} pd {}",
                t.id, t.name, t.dia, t.so, t.pd
            );
        }
    }
    if a.gen_stale() {
        return Err("the toolpath never settled".into());
    }
    if let Some(o) = &a.tp.state.output {
        if let Some(l) = o.lines.iter().find(|l| {
            let t = l.to_ascii_lowercase();
            !t.starts_with('(') && (t.contains("nan") || t.contains("inf"))
        }) {
            return Err(format!("G-code with a non-number: {l}"));
        }
        if !o.time_min.is_finite() {
            return Err("the time is not finite".into());
        }
    }
    Ok(())
}

fn text_of(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => {
            for x in v {
                text_of(x, out);
            }
        }
        _ => {}
    }
}

/// One frame of the window; returns what egui complained about.
fn frame(ctx: &egui::Context, a: &mut App, t: &mut f64) -> Vec<String> {
    *t += 0.05;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1500.0, 900.0),
        )),
        time: Some(*t),
        ..Default::default()
    };
    let out = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
    let mut texts = vec![];
    for c in &out.shapes {
        text_of(&c.shape, &mut texts);
    }
    texts.into_iter().filter(|t| t.contains('🔥')).collect()
}

const STEPS: usize = 40;

/// One random sequence. Returns the problems and the actions that led to them.
fn sequence(seed: u64, frames: bool, skip: &[usize]) -> Result<(), String> {
    let mut a = App::new(None);
    a.edit(None, |d| d.loops.clear());
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.warn_on_id_clash = true);
    let mut t = 0.0;
    let mut log: Vec<String> = vec![];
    let first = serde_json::to_string(a.doc.data()).unwrap();
    let mut recorded = 0usize;
    let mut last_json = content_json(a.doc.data());
    let mut last_ver = a.doc.edit_ver();
    for step in 0..STEPS {
        // each step has a random stream of its own, so leaving a step out does not change the others (that is what makes shrinking work)
        let mut r = Rng((seed.wrapping_mul(0x9E3779B97F4A7C15)
            ^ (step as u64 + 1).wrapping_mul(0xD1B54A32D192ED03))
            | 1);
        for _ in 0..4 {
            r.next();
        }
        if skip.contains(&step) {
            continue;
        }
        let (w, h) = (
            a.doc.data().stock.w.max(10.0),
            a.doc.data().stock.h.max(10.0),
        );
        let nloops = a.doc.data().loops.len();
        let act = r.below(36);
        let mut undoing = false;
        let desc = match act {
            0..=3 => {
                let op = if r.below(2) == 0 {
                    a.doc
                        .data()
                        .ops
                        .get(r.below(a.doc.data().ops.len().max(1)))
                        .map(|o| o.id)
                } else {
                    None
                };
                match random_loop(&mut r, w, h, op) {
                    Some(l) => {
                        a.add_loop(l);
                        "draw a shape"
                    }
                    None => "draw (nothing)",
                }
            }
            4 | 5 => {
                let k = 1 + r.below(4);
                a.doc.set_selection(
                    (0..k)
                        .filter_map(|_| {
                            a.doc.data().loops.get(r.below(nloops.max(1))).map(|l| l.id)
                        })
                        .collect(),
                );
                "select some shapes"
            }
            6 => {
                a.delete_selection();
                "delete the selection"
            }
            7 => {
                a.duplicate_selection();
                "duplicate the selection"
            }
            8 => {
                let (dx, dy) = (r.f(-20.0, 20.0), r.f(-20.0, 20.0));
                a.nudge(dx, dy);
                "nudge"
            }
            9 => {
                let d = r.f(-8.0, 8.0);
                let keep = r.below(2) == 0;
                let _ = a.offset_selection(d, keep);
                "offset"
            }
            10 => {
                use patiocnc_core::tools::combine as c;
                let op = [c::UNION, c::SUBTRACT, c::INTERSECT, c::EXCLUDE][r.below(4)];
                let (k, s) = (r.below(2) == 0, r.below(2) == 0);
                a.apply_shape_tool_with(
                    c::ID,
                    &[
                        (c::OP, FieldValue::Choice(op)),
                        (c::KEEP, FieldValue::Bool(k)),
                        (c::SWAP, FieldValue::Bool(s)),
                    ],
                );
                "combine"
            }
            11 => {
                a.group_selection();
                "group"
            }
            12 => {
                a.ungroup_selection();
                "ungroup"
            }
            13 | 14 => {
                let kinds: Vec<patiocnc_core::opkind::OpKind> = patiocnc_core::opkind::OpKind::ALL
                    .into_iter()
                    .filter(|k| !k.cuts_model())
                    .collect(); // not the 3D relief: it needs a model
                let kind = kinds[r.below(kinds.len())];
                let sel = a.doc.selection().clone();
                let _ = a.edit(None, |d| shapes::add_operation(d, &sel, kind));
                "add an operation"
            }
            15 => {
                if a.doc.data().ops.is_empty() {
                    "remove an operation (none)"
                } else {
                    let i = r.below(a.doc.data().ops.len());
                    a.edit(None, |d| {
                        let id = d.ops[i].id;
                        d.hidden_ops.retain(|&x| x != id);
                        for l in &mut d.loops {
                            l.remove_operation(id);
                        }
                        d.ops.remove(i);
                        if d.act == Some(id) {
                            d.act = d.ops.get(i.saturating_sub(1)).map(|o| o.id);
                        }
                    });
                    "remove an operation"
                }
            }
            16 => {
                if a.doc.data().ops.is_empty() {
                    "hide (none)"
                } else {
                    let id = a.doc.data().ops[r.below(a.doc.data().ops.len())].id;
                    a.doc.toggle_hidden_op(id);
                    "hide or show an operation"
                }
            }
            17 => {
                let (nw, nh) = (r.f(20.0, 400.0), r.f(20.0, 300.0));
                a.edit(None, |d| {
                    d.stock.w = nw;
                    d.stock.h = nh;
                });
                "change the stock size"
            }
            18 => {
                if a.doc.data().ops.is_empty() {
                    "use selected shapes (none)"
                } else {
                    let id = a.doc.data().ops[r.below(a.doc.data().ops.len())].id;
                    let sel = a.doc.selection().clone();
                    a.edit(None, |d| shapes::assign_to_op(&mut d.loops, &sel, Some(id)));
                    "use selected shapes in an operation"
                }
            }
            19 => {
                let sel = a.doc.selection().clone();
                a.edit(None, |d| shapes::add_inlay(d, &sel));
                "inlay"
            }
            20 | 21 => {
                undoing = true;
                a.do_undo();
                "undo"
            }
            22 => {
                undoing = true;
                a.do_redo();
                "redo"
            }
            23 => {
                undoing = true;
                if r.below(2) == 0 {
                    a.do_undo_drawing()
                } else {
                    a.do_redo_drawing()
                };
                "undo or redo in the toolbar"
            }
            24 => {
                a.doc
                    .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
                "select all"
            }
            26 => {
                a.tools.array.circular = r.below(2) == 0;
                a.tools.array.cols = 1.0 + r.below(4) as f64;
                a.tools.array.rows = 1.0 + r.below(3) as f64;
                a.tools.array.count = 2.0 + r.below(6) as f64;
                a.tools.array.gap_x = r.f(-3.0, 20.0);
                a.tools.array.gap_y = r.f(-3.0, 20.0);
                a.tools.array.angle = [360.0, 180.0, 90.0, -120.0][r.below(4)];
                a.tools.array.rotate = r.below(2) == 0;
                let _ = a.array_selection();
                "array"
            }
            27 => {
                use patiocnc_core::tools::corners as c;
                let size = FieldValue::Length(r.f(0.2, 12.0));
                let (kind, field) = [(c::FILLET, c::RADIUS), (c::CHAMFER, c::DISTANCE)][r.below(2)];
                a.apply_shape_tool_with(
                    c::ID,
                    &[(c::CORNER, FieldValue::Choice(kind)), (field, size)],
                );
                "round or bevel corners"
            }
            28 => {
                a.apply_shape_tool(patiocnc_core::tools::clean::ID);
                "clean up the drawing"
            }
            29 => {
                let (each, k) = (r.below(2) == 0, r.below(9) as u8);
                if crate::align::align_selection(&mut a, each, k) {
                    a.after_doc_edit();
                }
                "align"
            }
            // groups: make one, select groups, open and close the group editor, skip, unlink, ungroup
            30 => {
                a.ui.step = crate::app::Step::Design;
                a.group_selection();
                "group"
            }
            31 => {
                let n = a.doc.data().instances.len();
                a.doc.set_selection(
                    (0..1 + r.below(2))
                        .filter_map(|_| a.doc.data().instances.get(r.below(n.max(1))).map(|i| i.id))
                        .collect(),
                );
                "select instances"
            }
            32 => {
                if a.part_editing() {
                    assert!(a.finish_part_edit());
                    "close the part editor"
                } else if let Some(i) = a
                    .doc
                    .data()
                    .instances
                    .get(r.below(a.doc.data().instances.len().max(1)))
                    .map(|i| i.id)
                {
                    a.ui.step = crate::app::Step::Design;
                    a.enter_part_edit(i);
                    "open the part editor"
                } else {
                    "open the part editor (no part)"
                }
            }
            33 => {
                a.toggle_skip_selection();
                "skip or cut instances"
            }
            34 => {
                a.unlink_selection();
                "unlink"
            }
            35 => {
                a.ungroup_selection();
                "ungroup"
            }
            _ => {
                a.ui.step = patiocnc_core::workflow::STEPS[r.below(3)];
                a.ui.export_tab =
                    [ExportTab::Export, ExportTab::Gcode, ExportTab::Notes][r.below(3)];
                a.ui.ops_split = r.below(2) == 0;
                if r.below(2) == 0 {
                    a.toggle_tool_window(
                        [
                            ToolWin::Shape(patiocnc_core::tools::align::ID),
                            ToolWin::Shape(patiocnc_core::tools::offset::ID),
                            ToolWin::Array,
                            ToolWin::Shape(patiocnc_core::tools::corners::ID),
                            ToolWin::Shape(patiocnc_core::tools::combine::ID),
                            ToolWin::Shape(patiocnc_core::tools::clean::ID),
                        ][r.below(6)],
                    );
                }
                "change tab or open a tool window"
            }
        };
        log.push(format!(
            "{step}: {desc} [undo {:?} redo {:?}]",
            a.doc
                .history()
                .undo_kinds()
                .into_iter()
                .map(|k| match k {
                    Kind::Drawing => 'D',
                    Kind::Project => 'P',
                    Kind::Both => 'B',
                })
                .collect::<String>(),
            a.doc
                .history()
                .redo_kinds()
                .into_iter()
                .map(|k| match k {
                    Kind::Drawing => 'D',
                    Kind::Project => 'P',
                    Kind::Both => 'B',
                })
                .collect::<String>()
        ));
        let _ = undoing;
        if let Some(b) = broken(&a).first() {
            return Err(format!("{b}\n  after: {}", log.join(" | ")));
        }
        // view fields (`act`, `hidden_ops`, `sid`) change without an edit version
        let json = content_json(a.doc.data());
        if json != last_json {
            if a.doc.edit_ver() == last_ver {
                return Err(format!("project.data changed without edit_ver advancing (still {last_ver})\n  after: {}", log.join(" | ")));
            }
            if !undoing {
                recorded += 1;
            }
        }
        last_json = json;
        last_ver = a.doc.edit_ver();
        if frames && step % 3 == 2 {
            let clash = frame(&ctx, &mut a, &mut t);
            if !clash.is_empty() {
                return Err(format!(
                    "egui ID clash: {clash:?}\n  after: {}",
                    log.join(" | ")
                ));
            }
        }
        if step % 10 == 9 {
            settle(&mut a).map_err(|e| format!("{e}\n  after: {}", log.join(" | ")))?;
        }
    }
    // an open group editor holds a history of its own: close it (one step in the project) before going back through the project's
    assert!(a.finish_part_edit());
    settle(&mut a).map_err(|e| format!("{e}\n  after: {}", log.join(" | ")))?;
    // undo everything, then redo everything
    let last = serde_json::to_string(a.doc.data()).unwrap();
    let mut n = 0;
    while a.doc.history().can_undo(Scope::All) && n < 1000 {
        a.do_undo();
        n += 1;
    }
    let mut back: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(a.doc.data()).unwrap()).unwrap();
    let mut start: serde_json::Value = serde_json::from_str(&first).unwrap();
    // the machine is re-read from the machine list when history moves, and view fields (`act`, `hidden_ops`) and the id counters (`sid`, `oid`, which only grow) are never restored by undo
    for v in [&mut back, &mut start] {
        if let Some(o) = v.as_object_mut() {
            for k in ["machine", "job", "sid", "oid", "act", "hidden_ops"] {
                o.remove(k);
            }
        }
    }
    if back != start {
        return Err(format!("undoing all {n} steps does not give the first project back (differs in: {})\n  after: {}", differs(&back, &start), log.join(" | ")));
    }
    let mut m = 0;
    // exactly as many as were undone: steps that were already waiting to be redone before are not part of this
    while a.doc.history().can_redo(Scope::All) && m < n {
        a.do_redo();
        m += 1;
    }
    let mut again: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(a.doc.data()).unwrap()).unwrap();
    let mut end: serde_json::Value = serde_json::from_str(&last).unwrap();
    for v in [&mut again, &mut end] {
        if let Some(o) = v.as_object_mut() {
            for k in ["machine", "job", "sid", "act", "hidden_ops"] {
                o.remove(k);
            }
        }
    }
    if again != end {
        return Err(format!("undo {n} times then redo {m} times does not give the last project back (differs in: {})\n  after: {}", differs(&again, &end), log.join(" | ")));
    }
    let _ = recorded;
    if frames {
        let clash = frame(&ctx, &mut a, &mut t);
        if !clash.is_empty() {
            return Err(format!("egui ID clash at the end: {clash:?}"));
        }
    }
    Ok(())
}

/// The project as JSON without its view fields.
fn content_json(d: &patiocnc_core::ProjectData) -> String {
    let mut d = d.clone();
    d.act = None;
    d.hidden_ops.clear();
    d.sid = 0;
    serde_json::to_string(&d).unwrap()
}

/// The top-level fields in which two projects differ, with a short look at both values.
fn differs(a: &serde_json::Value, b: &serde_json::Value) -> String {
    let (Some(x), Some(y)) = (a.as_object(), b.as_object()) else {
        return "?".into();
    };
    let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| x.get(*k) != y.get(*k))
        .map(|k| {
            let cut = |v: Option<&serde_json::Value>| {
                let s = v.map_or("(none)".to_string(), |v| v.to_string());
                s.chars().take(160).collect::<String>()
            };
            format!("{k}: {} vs {}", cut(x.get(k)), cut(y.get(k)))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Runs a sequence, turning a panic into a message.
fn attempt(seed: u64, skip: &[usize]) -> Result<(), String> {
    match std::panic::catch_unwind(|| sequence(seed, true, skip)) {
        Ok(r) => r,
        Err(p) => Err(format!(
            "PANIC {}",
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
        )),
    }
}

/// Leaves out steps one at a time for as long as the sequence still goes wrong in the same way, so the report is short.
fn shrink(seed: u64, first: &str) -> (Vec<usize>, String) {
    if first.contains("never settled") {
        return (vec![], first.to_string());
    }
    let kind = |e: &str| {
        e.split(['(', '\n', ':'])
            .next()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_ascii_digit())
            .collect::<String>()
    };
    let want = kind(first);
    let mut skip: Vec<usize> = vec![];
    let mut msg = first.to_string();
    for step in 0..STEPS {
        let mut t = skip.clone();
        t.push(step);
        if let Err(e) = attempt(seed, &t) {
            if kind(&e) == want {
                skip = t;
                msg = e;
            }
        }
    }
    (skip, msg)
}

fn run(seeds: std::ops::Range<u64>) {
    let mut report = vec![];
    for seed in seeds {
        if let Err(e) = attempt(seed, &[]) {
            let (skip, msg) = shrink(seed, &e);
            let steps: Vec<usize> = (0..STEPS).filter(|s| !skip.contains(s)).collect();
            report.push(format!(
                "seed {seed}: {msg}\n  only steps {steps:?} are needed"
            ));
        }
    }
    assert!(
        report.is_empty(),
        "{} sequence(s) went wrong:\n{}",
        report.len(),
        report.join("\n")
    );
}

#[test]
fn a_few_random_sequences_of_actions_leave_the_project_sound() {
    run(0..6);
}

#[test]
#[ignore]
fn many_random_sequences_of_actions() {
    let n: u64 = std::env::var("COUNT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    let s: u64 = std::env::var("SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    run(s..s + n);
}
