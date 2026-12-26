//! Inlay plugs on a separate piece of stock.
//!
//! The pocket is cut in the main stock; the plug can be cut from another piece (another wood, another thickness). That piece
//! belongs to the plug operation (`OpParams::piece`) and sits beside the main stock in the drawing. The job is cut in
//! parts: the main one, and one per piece, each with its own stock and work zero, so each becomes its own G-code file.
//!
//! The parts are made by splitting the project into ordinary projects and running the ordinary generator on each, so
//! everything the generator checks and writes (zero, safe height, tool limits, notes) works the same for a piece.
use crate::ids::OperationId;
use crate::model::{LoopData, Operation, PlugPiece, ProjectData, Units};
use crate::opkind::OpKind;
use crate::toolpath::Output;

/// True for an inlay plug that is cut from a separate piece of stock.
pub fn is_piece_op(o: &Operation) -> bool {
    o.p.kind == OpKind::Plug && o.p.piece.is_some()
}

/// The thickness of the stock `o` cuts: its own piece's for a plug cut from one (also when the piece replaces the main stock, which
/// keeps only the main stock's size and zero), else the main stock's.
pub fn cut_thickness(o: &Operation, main: &crate::model::Stock) -> f64 {
    match &o.p.piece {
        Some(pc) if is_piece_op(o) => pc.effective(main).t,
        _ => main.t,
    }
}

/// Whether two stocks have their Z0 in the same place: both on the top, or as high above the bottom.
fn same_z_zero(a: (&str, f64), b: (&str, f64)) -> bool {
    use crate::modes::ZZero;
    match (ZZero::of(a.0), ZZero::of(b.0)) {
        (ZZero::Height, ZZero::Height) => (a.1 - b.1).abs() < 1e-9,
        (x, y) => x == y,
    }
}

/// The operations whose plug is cut from a piece with its Z0 in another place than the main stock's: two files of one job that the
/// person has to zero differently (`checks` warns about it).
pub(crate) fn other_z_zero(d: &ProjectData) -> impl Iterator<Item = usize> + '_ {
    let main = &d.stock;
    d.ops.iter().enumerate().filter_map(move |(k, o)| {
        let pc = o.p.piece.as_ref().filter(|_| is_piece_op(o))?;
        let pc = pc.effective(main);
        (!same_z_zero((&pc.zm, pc.zh), (&main.zm, main.zh))).then_some(k)
    })
}

/// After the main stock changed from `old`: the plug pieces that had their Z0 where the main stock had it follow it, so the files of
/// a job are zeroed the same way. A piece that was given another Z zero keeps it.
pub(crate) fn follow_z_zero(d: &mut ProjectData, old: &crate::model::Stock) {
    let (zm, zh) = (d.stock.zm.clone(), d.stock.zh);
    if (zm.as_str(), zh) == (old.zm.as_str(), old.zh) {
        return;
    }
    for pc in d.ops.iter_mut().filter_map(|o| o.p.piece.as_mut()) {
        if pc.same || same_z_zero((&pc.zm, pc.zh), (&old.zm, old.zh)) {
            pc.zm.clone_from(&zm);
            pc.zh = zh;
        }
    }
}

/// One separate piece, as a project of its own.
#[derive(Debug, Clone)]
pub struct PieceJob {
    /// Id of the plug operation that uses the piece.
    pub op_id: OperationId,
    /// Position of that operation in the project's list (0-based).
    pub op_index: usize,
    /// The project to generate: the piece as the stock, only the plug's shapes, moved so the piece's corner is at (0, 0).
    pub data: ProjectData,
}

/// Splits a project into the main job (without the plugs that have a piece) and one job per piece.
/// All operations stay in every part, so operation numbers in messages and moves match the operation list; the parts
/// that are not theirs just have no shapes.
pub fn split(data: &ProjectData) -> (ProjectData, Vec<PieceJob>) {
    let expanded = crate::expand::cutting(data);
    let data = expanded.as_ref();
    let ids: Vec<OperationId> = data
        .ops
        .iter()
        .filter(|o| is_piece_op(o))
        .map(|o| o.id)
        .collect();
    if ids.is_empty() {
        return (data.clone(), vec![]);
    }
    let mut main = data.clone();
    let keep: Vec<OperationId> = data
        .ops
        .iter()
        .filter(|o| !ids.contains(&o.id))
        .map(|o| o.id)
        .collect();
    crate::shapes::retain_operation_geometry(&mut main, &keep, true);
    let mut pieces = Vec::new();
    for (k, o) in data.ops.iter().enumerate() {
        let Some(pc) = (if is_piece_op(o) {
            o.p.piece.as_ref()
        } else {
            None
        }) else {
            continue;
        };
        let same = pc.same;
        let pc = &pc.effective(&data.stock);
        let mut d = data.clone();
        d.stock = pc.stock();
        d.loops = data
            .loops
            .iter()
            .filter(|l| l.uses_operation(o.id))
            .cloned()
            .map(|mut l| {
                l.set_operation(Some(o.id));
                crate::shapes::translate(&mut l, -pc.x, -pc.y);
                l
            })
            .collect::<Vec<LoopData>>();
        // a piece that takes the main stock's place sits among the same clamps; one beside it stands where it is drawn, so the
        // clamps are seen from its own corner
        if !same {
            for c in d.clamps.iter_mut() {
                c.x -= pc.x;
                c.y -= pc.y;
            }
        }
        d.relief = None;
        d.groups.clear();
        d.hidden_ops.clear();
        for op in d.ops.iter_mut() {
            op.p.tab_pts = None;
            op.p.piece = None;
        }
        pieces.push(PieceJob {
            op_id: o.id,
            op_index: k,
            data: d,
        });
    }
    (main, pieces)
}

/// What the piece of the plug operation at `op_index` is called wherever one of several programs is named.
pub fn piece_name(op_index: usize) -> String {
    crate::i18n::tr_f("Plug piece (operation {n})", &[("n", &(op_index + 1))])
}

impl PieceJob {
    /// True when this piece takes the main stock's place on the machine.
    pub fn op_index_piece_same(&self, data: &ProjectData) -> bool {
        data.ops
            .get(self.op_index)
            .and_then(|o| o.p.piece.as_ref())
            .is_some_and(|p| p.same)
    }
}

/// What the generator made for one part of the job.
#[derive(Debug, Clone)]
pub struct PartOutput {
    /// The piece's job, `None` for the main one.
    pub piece: Option<PieceJob>,
    pub out: Output,
}

/// Generates the main job and, for each separate piece, its own job. The first part is always the main one.
pub fn generate_parts(data: &ProjectData, units: Units) -> Result<Vec<PartOutput>, String> {
    generate_parts_cached(
        data,
        units,
        &crate::toolpath::Cache::new(),
        &crate::toolpath::Cancel::never(),
    )
    .map_err(|e| e.to_string())
}

/// Verify links before splitting drops sources that belong to a different job.
pub(crate) fn split_for_generation(
    data: &ProjectData,
) -> Result<(ProjectData, Vec<PieceJob>), crate::toolpath::GenError> {
    crate::shapes::linked::check_cutting(data).map_err(|e| {
        crate::toolpath::GenError::failed(crate::toolpath::NoteCode::LinkedShape, e)
    })?;
    let (mut main, mut pieces) = split(data);
    for group in main
        .groups
        .iter_mut()
        .chain(pieces.iter_mut().flat_map(|p| p.data.groups.iter_mut()))
    {
        group.linked = None;
    }
    Ok((main, pieces))
}

/// Like [`generate_parts`], passing `cache` and `cancel` through to the main job and every plug piece.
pub fn generate_parts_cached(
    data: &ProjectData,
    units: Units,
    cache: &crate::toolpath::Cache,
    cancel: &crate::toolpath::Cancel,
) -> Result<Vec<PartOutput>, crate::toolpath::GenError> {
    // an inlay on a repeated Part or live array has no one placement: refused before anything is expanded
    crate::toolpath::inlays_placed_once(data)?;
    let (main, pieces) = split_for_generation(data)?;
    let ids: Vec<usize> = pieces.iter().map(|p| p.op_index).collect();
    let mut out_main = crate::toolpath::generate_cached(&main, units, cache, cancel)?;
    // the plugs that have a piece are not in this part; drop the "no shapes" notes about them
    out_main.notes.retain(|n| {
        !(n.code == crate::toolpath::NoteCode::NoShapes && n.op.is_some_and(|k| ids.contains(&k)))
    });
    // the summary reads the whole program again: it looks at the cancellation as it goes
    let stop = || cancel.is_cancelled();
    if !crate::summary::add_header_until(&mut out_main, &main, units, false, &stop) {
        return Err(crate::toolpath::GenError::Cancelled);
    }
    let mut parts = vec![PartOutput {
        piece: None,
        out: out_main,
    }];
    // the program of a piece does not know which of its points another one drills
    let whole = crate::expand::cutting(data);
    for pj in pieces {
        if cancel.is_cancelled() {
            return Err(crate::toolpath::GenError::Cancelled);
        }
        let mut out = crate::toolpath::generate_cached(&pj.data, units, cache, cancel)?;
        // in a piece's job every other operation has no shapes: not worth a note
        out.notes.retain(|n| {
            !(n.code == crate::toolpath::NoteCode::NoShapes && n.op != Some(pj.op_index))
        });
        crate::toolpath::count_points_left_out(&mut out.notes, &whole);
        // the header says what this file is: the plug's piece, not "the stock"
        let replaces = pj.op_index_piece_same(data);
        // the comment is "(Stock ...)" or, in a post that writes "; " comments (Marlin), "; Stock ..."
        if let Some((l, i)) = out
            .lines
            .iter_mut()
            .find_map(|l| crate::summary::stock_comment_at(l).map(|i| (l, i)))
        {
            let mut text =
                l[i..]
                    .replacen("Stock ", "Plug piece ", 1)
                    .replacen("of stock", "of the piece", 1);
            if replaces {
                if let Some(k) = text.find("; ") {
                    text.insert_str(k, " [replaces the main stock, same work zero]");
                }
            }
            l.replace_range(i.., &text);
        }
        if !crate::summary::add_header_until(&mut out, &pj.data, units, true, &stop) {
            return Err(crate::toolpath::GenError::Cancelled);
        }
        parts.push(PartOutput {
            piece: Some(pj),
            out,
        });
    }
    if cancel.is_cancelled() {
        return Err(crate::toolpath::GenError::Cancelled);
    }
    Ok(parts)
}

/// File-name ending of a part: "" for the main one, "-plug" for the only piece, "-plug-3" (the operation number) for several.
pub fn file_suffix(parts: &[PartOutput], i: usize) -> String {
    match &parts[i].piece {
        None => String::new(),
        Some(pj) if parts.len() == 2 => {
            let _ = pj;
            "-plug".into()
        }
        Some(pj) => format!("-plug-{}", pj.op_index + 1),
    }
}

/// A new piece the size of the main stock, beside it with a gap of 10 mm (the drawing position the plug is placed at). Its look is a
/// contrasting wood, since a plug is usually cut from another one.
pub fn default_piece(main: &crate::model::Stock) -> PlugPiece {
    PlugPiece {
        x: main.w + 10.0,
        y: 0.0,
        w: main.w,
        h: main.h,
        t: main.t,
        mat: if main.mat == "wood" {
            "darkwood".into()
        } else if main.mat == "darkwood" {
            "wood".into()
        } else {
            main.mat.clone()
        },
        zr: main.zr.clone(),
        zm: main.zm.clone(),
        zh: main.zh,
        same: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{add_operation, blank_project, new_rect};
    use crate::toolpath::generate;

    /// A project with a pocket and its plug on a separate piece; the pocket is a 20 x 10 rectangle at (30, 40).
    fn inlay_with_piece() -> ProjectData {
        let mut f = blank_project();
        f.data.stock.zm = "top".into();
        let d = &mut f.data;
        d.loops
            .push(new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
        crate::ids::normalize(d);
        let sel: crate::selection::Selection = [d.loops[0].id].into_iter().collect();
        assert!(add_operation(d, &sel, OpKind::Inlay).is_none());
        let plug_id = d.ops[1].id;
        let piece = PlugPiece {
            t: 8.0,
            mat: "darkwood".into(),
            ..default_piece(&d.stock)
        };
        crate::shapes::put_plug_on_piece(d, d.ops[0].id, plug_id, Some(piece));
        f.data
    }

    /// The Z zero of the main stock and of the plug's piece.
    fn z_zeros(d: &ProjectData) -> [(String, f64); 2] {
        let pc = d.ops[1].p.piece.as_ref().unwrap();
        [(d.stock.zm.clone(), d.stock.zh), (pc.zm.clone(), pc.zh)]
    }

    fn mismatches(d: &ProjectData) -> Vec<Option<usize>> {
        let parts = generate_parts(d, Units::Metric).unwrap();
        let main = split(d).0;
        let of = |d: &ProjectData, out: &Output| crate::checks::run(d, out);
        let mut found = of(&main, &parts[0].out);
        let own = of(&parts[1].piece.as_ref().unwrap().data, &parts[1].out);
        assert!(own
            .iter()
            .all(|f| f.kind != crate::checks::Kind::ZeroMismatch));
        found.retain(|f| f.kind == crate::checks::Kind::ZeroMismatch);
        found.iter().map(|f| f.op).collect()
    }

    /// Zeroed on the bed, a plug file that counts from the piece's top would cut the whole piece's thickness into the bed.
    #[test]
    fn a_piece_follows_the_z_zero_of_the_job_and_one_that_differs_is_warned_about() {
        use crate::commands::panel::{apply, Intent};
        use crate::document::Document;
        use crate::history::Scope;
        let mut f = blank_project();
        f.data = inlay_with_piece();
        assert_eq!(mismatches(&f.data), []);
        let mut doc = Document::new(f, String::new());
        let before = doc.data().clone();
        let mut stock = before.stock.clone();
        (stock.zm, stock.zh) = ("h".into(), 0.0);
        apply(&mut doc, &Intent::Stock(stock)).unwrap();
        doc.end_continuous();
        let bed = ("h".to_string(), 0.0);
        assert_eq!(z_zeros(doc.data()), [bed.clone(), bed.clone()]);
        assert_eq!(mismatches(doc.data()), []);
        let plug = &generate_parts(doc.data(), Units::Metric).unwrap()[1].out;
        assert!(plug
            .lines
            .iter()
            .any(|l| l.contains("of the piece, Z0 = stock bottom")));
        // one step
        assert!(doc.undo(Scope::All).is_some_and(|c| c.any()));
        assert_eq!(*doc.data(), before);

        // a piece that was given another zero keeps it, as does one in a file made that way, and the job says so
        let mut d = before;
        (d.stock.zm, d.stock.zh) = bed.clone();
        assert_eq!(mismatches(&d), [Some(1)]);
        let mut f = blank_project();
        f.data = d.clone();
        let opened = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
        assert_eq!(
            z_zeros(&opened.data),
            z_zeros(&d),
            "opening changes nothing"
        );
        let mut doc = Document::new(opened, String::new());
        let mut stock = d.stock.clone();
        stock.zh = 2.0;
        apply(&mut doc, &Intent::Stock(stock)).unwrap();
        assert_eq!(
            z_zeros(doc.data()),
            [("h".into(), 2.0), ("top".into(), 0.0)]
        );
        // one in the main stock's place has the main stock's zero
        d.ops[1].p.piece.as_mut().unwrap().same = true;
        assert_eq!(mismatches(&d), []);
        // a new piece starts with it
        let new = default_piece(&d.stock);
        assert_eq!((new.zm, new.zh), bed);
    }

    #[test]
    fn a_plug_on_its_own_piece_cuts_the_pieces_thickness() {
        let mut d = inlay_with_piece();
        let main = d.stock.clone();
        assert_ne!(main.t, 8.0);
        assert_eq!(
            cut_thickness(&d.ops[0], &main),
            main.t,
            "the pocket cuts the main stock"
        );
        assert_eq!(cut_thickness(&d.ops[1], &main), 8.0);
        let (_, jobs) = split(&d);
        assert_eq!(
            jobs[0].data.stock.t,
            cut_thickness(&d.ops[1], &main),
            "as its job has it"
        );
        d.ops[1].p.piece.as_mut().unwrap().same = true;
        assert_eq!(
            cut_thickness(&d.ops[1], &main),
            8.0,
            "a piece in the main stock's place keeps its own thickness"
        );
        let (_, jobs) = split(&d);
        assert_eq!(jobs[0].data.stock.t, 8.0);
        d.ops[1].p.piece = None;
        assert_eq!(cut_thickness(&d.ops[1], &main), main.t);
    }

    #[test]
    fn a_project_without_a_piece_is_one_part_like_before() {
        let mut f = blank_project();
        let d = &mut f.data;
        d.loops
            .push(new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
        crate::ids::normalize(d);
        let sel: crate::selection::Selection = [d.loops[0].id].into_iter().collect();
        add_operation(d, &sel, OpKind::Inlay);
        let parts = generate_parts(d, Units::Metric).unwrap();
        assert_eq!(parts.len(), 1);
        // the same program, under the summary comments
        let plain = generate(d, Units::Metric).unwrap().lines;
        assert!(parts[0].out.lines.ends_with(&plain));
    }

    #[test]
    fn the_plug_goes_to_its_own_job_with_its_own_stock_and_zero() {
        let d = inlay_with_piece();
        let parts = generate_parts(&d, Units::Metric).unwrap();
        assert_eq!(parts.len(), 2, "main and one piece");
        let (main, plug) = (&parts[0].out, &parts[1].out);
        // headers: the main stock and the piece
        assert!(
            main.lines
                .iter()
                .any(|l| l.contains("Stock 200 x 150 x 12")),
            "{:?}",
            &main.lines[..3]
        );
        assert!(
            plug.lines
                .iter()
                .any(|l| l.contains("Plug piece 200 x 150 x 8")),
            "{:?}",
            &plug.lines[..3]
        );
        // the plug is cut only in its own file
        assert!(
            main.lines.iter().any(|l| l.contains("inlay pocket"))
                && !main.lines.iter().any(|l| l.contains("inlay plug"))
        );
        assert!(
            plug.lines.iter().any(|l| l.contains("inlay plug"))
                && !plug.lines.iter().any(|l| l.contains("inlay pocket"))
        );
        // the plug's coordinates are on the piece (0..200 x 0..150), at the pocket's place: the plug is 20 mm wide around x 30..50
        let xs: Vec<f64> = plug
            .moves
            .iter()
            .flat_map(|m| [m.from[0], m.to[0]])
            .collect();
        assert!(
            xs.iter().all(|&x| (-0.01..=200.01).contains(&x)),
            "outside the piece: {:?}",
            xs.iter().cloned().fold(f64::NAN, f64::max)
        );
        assert!(xs.iter().any(|&x| (25.0..=55.0).contains(&x)));
        assert_eq!(file_suffix(&parts, 0), "");
        assert_eq!(file_suffix(&parts, 1), "-plug");
        // no note about operations that belong to the other file
        assert!(
            !main
                .notes
                .iter()
                .chain(plug.notes.iter())
                .any(|n| n.ends_with("has no shapes.")),
            "{:?} {:?}",
            main.notes,
            plug.notes
        );
    }

    /// The project on a machine with the built-in Marlin post, which writes "; " comments.
    fn on_marlin(d: &ProjectData) -> ProjectData {
        let mut d = d.clone();
        let m = crate::model::Machine {
            post: Some(crate::post::Dialect::Marlin.post_ref()),
            ..Default::default()
        };
        crate::machines::apply_to_project(&mut d, &m);
        d
    }

    #[test]
    fn a_marlin_plug_file_names_the_piece_not_the_stock() {
        let d = on_marlin(&inlay_with_piece());
        let parts = generate_parts(&d, Units::Metric).unwrap();
        let (main, plug) = (&parts[0].out.lines, &parts[1].out.lines);
        assert!(
            main.iter().any(|l| l
                == "; Stock 200 x 150 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface"),
            "{main:?}"
        );
        assert!(plug.iter().any(|l| l == "; Plug piece 200 x 150 x 8 mm; XY0 = lower-left corner of the piece, Z0 = top surface"), "{plug:?}");
        assert!(!plug.iter().any(|l| l.contains("Stock ")), "{plug:?}");
        // the summary reads the zero from that line in both files
        for lines in [main, plug] {
            let zero = lines
                .iter()
                .find(|l| l.starts_with("; Zero:"))
                .unwrap_or_else(|| panic!("no zero row: {lines:?}"));
            // Marlin has no coordinate systems (the zero is set with G92): no "in G54"
            assert!(
                zero.contains("lower-left corner") && !zero.contains("G54"),
                "{zero}"
            );
        }
        // a piece in place of the main stock: the note goes before the zero, not before the comment's own ";"
        let mut d = d;
        d.ops[1].p.piece.as_mut().unwrap().same = true;
        let parts = generate_parts(&d, Units::Metric).unwrap();
        let want = "; Plug piece 200 x 150 x 8 mm [replaces the main stock, same work zero]; XY0 = lower-left corner of the piece, Z0 = top surface";
        assert!(
            parts[1].out.lines.iter().any(|l| l == want),
            "{:?}",
            parts[1].out.lines
        );
    }

    #[test]
    fn a_piece_that_replaces_the_main_stock_has_its_size_zero_and_clamps() {
        let mut d = inlay_with_piece();
        d.stock.zr = "ur".into();
        d.clamps.push(crate::model::Clamp {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
            height: 20.0,
        });
        // a piece of its own beside the stock (drawn at x 210) sees the clamp from its own corner: 210 mm to the left
        let (_, jobs) = split(&d);
        assert_eq!(jobs[0].data.clamps.len(), 1);
        assert!(
            (jobs[0].data.clamps[0].x + 210.0).abs() < 1e-9
                && jobs[0].data.clamps[0].y.abs() < 1e-9,
            "{:?}",
            jobs[0].data.clamps[0]
        );
        {
            let pc = d.ops[1].p.piece.as_mut().unwrap();
            pc.w = 50.0;
            pc.h = 40.0;
            pc.zr = "c".into();
            pc.same = true;
        }
        let (_, jobs) = split(&d);
        let st = &jobs[0].data.stock;
        assert_eq!(
            (st.w, st.h, st.t),
            (200.0, 150.0, 8.0),
            "main size, own thickness"
        );
        assert_eq!(st.zr, "ur", "the main stock's zero");
        assert_eq!(
            jobs[0].data.clamps.len(),
            1,
            "it sits among the same clamps"
        );
        let parts = generate_parts(&d, Units::Metric).unwrap();
        assert!(
            parts[1]
                .out
                .lines
                .iter()
                .any(|l| l.contains("Plug piece 200 x 150 x 8")
                    && l.contains("replaces the main stock")),
            "{:?}",
            &parts[1].out.lines[..3]
        );
        // saved and loaded: the flag stays; projects without it load as before
        let mut p = blank_project();
        p.data = d.clone();
        let back = crate::load_project(&crate::save_project(&p).unwrap()).unwrap();
        assert!(back.data.ops[1].p.piece.as_ref().unwrap().same);
        let mut q = blank_project();
        q.data = inlay_with_piece();
        assert!(!crate::save_project(&q).unwrap().contains("\"same\""));
    }

    #[test]
    fn the_piece_has_its_own_work_zero() {
        let mut d = inlay_with_piece();
        d.ops[1].p.piece.as_mut().unwrap().zr = "c".into();
        let parts = generate_parts(&d, Units::Metric).unwrap();
        assert!(
            parts[1]
                .out
                .lines
                .iter()
                .any(|l| l.contains("XY0 = center")),
            "{:?}",
            &parts[1].out.lines[..3]
        );
        assert!(parts[0]
            .out
            .lines
            .iter()
            .any(|l| l.contains("XY0 = lower-left")));
        // the plug is at x 30..50 on the piece (moves are in the piece's own frame, from its lower-left corner), so with the zero at
        // its centre (100, 75) the G-code has it at about x -70..-50, while the same plug with the zero in the corner is at +30..+50
        let xs = |p: &PartOutput| -> Vec<f64> {
            p.out
                .lines
                .iter()
                .filter(|l| {
                    l.starts_with("G1")
                        || l.starts_with("G0")
                        || l.starts_with("G2")
                        || l.starts_with("G3")
                })
                .filter_map(|l| {
                    l.split_whitespace()
                        .find_map(|w| w.strip_prefix('X'))
                        .and_then(|v| v.parse().ok())
                })
                .collect()
        };
        let c = xs(&parts[1]);
        assert!(
            !c.is_empty() && c.iter().filter(|&&x| x < 0.0).count() > c.len() / 2,
            "{c:?}"
        );
        d.ops[1].p.piece.as_mut().unwrap().zr = "ll".into();
        let l = xs(&generate_parts(&d, Units::Metric).unwrap()[1]);
        assert!(
            l.iter().filter(|&&x| (20.0..60.0).contains(&x)).count() > l.len() / 2,
            "{l:?}"
        );
    }

    #[test]
    fn piece_stock_and_checks_use_the_piece() {
        let mut d = inlay_with_piece();
        // a piece too thin for the plug's depth is reported in the piece's job only
        d.ops[1].p.piece.as_mut().unwrap().t = 1.0;
        let parts = generate_parts(&d, Units::Metric).unwrap();
        assert!(
            parts[1]
                .out
                .notes
                .iter()
                .any(|n| n.code == crate::toolpath::NoteCode::DepthExceedsStock),
            "{:?}",
            parts[1].out.notes
        );
        assert!(
            !parts[0]
                .out
                .notes
                .iter()
                .any(|n| n.code == crate::toolpath::NoteCode::DepthExceedsStock),
            "{:?}",
            parts[0].out.notes
        );
    }

    #[test]
    fn the_piece_is_saved_only_where_there_is_one() {
        let d = inlay_with_piece();
        let f = crate::model::ProjectFile {
            app: "patio-cnc".into(),
            v: crate::persistence::CURRENT_VERSION,
            name: "x".into(),
            data: d.clone(),
        };
        let back = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
        assert_eq!(back.data.ops[1].p.piece, d.ops[1].p.piece);
        assert!(back.data.ops[1].p.piece.is_some());
        // a project without pieces has no `piece` key at all
        let j = crate::save_project(&crate::shapes::blank_project()).unwrap();
        assert!(!j.contains("piece"));
    }
}
