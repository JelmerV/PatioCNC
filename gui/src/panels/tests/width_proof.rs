//! The inspector width proof (workspace plan, U3a and open question Q3): the operation card drawn in the right panel at each
//! candidate inspector width, for the most demanding cards, in English, Italian and the pseudo-locale, in millimetres,
//! decimal inches and fractional inches, at text scale 1, 1.25 and 1.5, with long cutter names.
//!
//! What is measured is what was drawn: every text's rectangle against its clip and against the inside of the panel, every
//! other shape against the panel, each number's text against its field's text area and font, the panel's content against its
//! width, the rightmost rendered text, and what each form section's layout had and used. A width passes when none of those fail in any case. The panel is drawn
//! a scroll bar's lane narrower than the candidate (a card taller than the window has one beside it), in a window tall
//! enough for the whole card (the panel draws only what is in view).
//!
//! The language is a global setting, so each language runs in a child process of its own (as `tests::layout` does); the
//! parent prints the table and fails when the shipped width (`RIGHT_W`) fails in any case.
use crate::app::App;
use crate::fields::number::tests::styled;
use crate::fields::row::seen;
use crate::widgets::number::drawn;
use eframe::egui::{self, epaint::ClippedShape, Pos2, Rect};
use patiocnc_core::model::{CustomFeeds, OpParams, PlugPiece, ProjectData};
use patiocnc_core::opkind::OpKind;

/// The candidate inspector widths at text scale 1 (layout page, *Sizes*).
const WIDTHS: [f32; 2] = [360.0, 400.0];
/// The height of the window the panel is drawn in: the card must end above its bottom, or rows below it were not painted.
const WINDOW_H: f32 = 6000.0;
/// The default UI font size: text scale 1; 1.25 and 1.5 follow.
const FONT_1: f32 = 11.0 * 96.0 / 72.0;
const SCALES: [f32; 3] = [1.0, 1.25, 1.5];
const LANGS: [&str; 3] = ["en", "it", "pseudo"];
/// (name, inches, fractions, the representative value in mm, how the field must show it, how the V-carve's wall stock to
/// leave of 0.35 mm shows: an Advanced row, so the proof knows Advanced was open)
const UNITS: [(&str, bool, bool, f64, &str, &str); 3] = [
    ("mm", false, false, 10.5, "10.5", "0.35"),
    ("in", true, false, 0.2067 * 25.4, "0.2067", "0.0138"),
    ("frac", true, true, 405.60625, "15 31/32", "0.0138"),
];
/// The panel's own margin (`App::show_right_at`).
const MARGIN: f32 = 8.0;

type Setup = fn(&mut ProjectData, f64);

/// The demanding cards: each sets up the project's operations with the representative value `v` (mm) as a depth, or, for
/// the plug, as a negative position too.
const CASES: [(&str, Setup); 8] = [
    ("v-carve, two tools, advanced", vcarve),
    ("profile with tabs", profile),
    ("pocket, clearing, custom feeds", pocket),
    ("relief", relief),
    ("flute with a pattern", flute),
    ("plug from a piece", plug),
    ("several operations", several),
    ("pen, joining and fill", pen),
];

fn tool(d: &ProjectData, shape: &str) -> String {
    d.tools
        .iter()
        .find(|t| t.shape == shape)
        .map(|t| t.id.clone())
        .unwrap_or_default()
}

fn vcarve(d: &mut ProjectData, v: f64) {
    let (vbit, flat) = (tool(d, "vbit"), tool(d, "flat"));
    let p = &mut d.ops[0].p;
    p.kind = OpKind::VCarve;
    p.tool = vbit;
    p.tool2 = Some(flat);
    p.depth = v;
    p.flat = Some(v / 2.0);
    p.flat_stock = Some(0.35);
    p.flat_cusp = Some(0.065);
}

fn profile(d: &mut ProjectData, v: f64) {
    let flat = tool(d, "flat");
    let p = &mut d.ops[0].p;
    p.kind = OpKind::Outside;
    p.tool = flat;
    p.depth = v;
    p.tabs = true;
    p.tab_n = Some(6.0);
    p.tab_w = Some(8.5);
    p.tab_h = Some(2.25);
    p.lead = Some(2.5);
}

fn pocket(d: &mut ProjectData, v: f64) {
    let flat = tool(d, "flat");
    let p = &mut d.ops[0].p;
    p.kind = OpKind::Pocket;
    p.tool = flat.clone();
    p.rest = Some(flat);
    p.depth = v;
    p.pass_depth = Some(1.25);
    p.helix = true;
    p.helix_d = Some(87.5);
    p.helix_a = Some(2.25);
    p.adaptive = true;
    p.adaptive_so = Some(12.75);
    p.cslow = Some(55.5);
    p.custom = Some(CustomFeeds {
        rpm: Some(18000.0),
        feed: Some(1234.5),
        plunge: Some(300.0),
        so: Some(45.5),
    });
}

fn relief(d: &mut ProjectData, v: f64) {
    let (ball, flat) = (tool(d, "ball"), tool(d, "flat"));
    let p = &mut d.ops[0].p;
    p.kind = OpKind::Relief;
    p.tool = ball;
    p.tool2 = Some(flat);
    p.depth = v;
    p.r_so = Some(37.5);
    p.f_so = Some(8.25);
}

fn flute(d: &mut ProjectData, v: f64) {
    let flat = tool(d, "flat");
    let p = &mut d.ops[0].p;
    p.kind = OpKind::Flute;
    p.tool = flat;
    p.depth = v;
    let mut f = patiocnc_core::flute::Flute::default();
    (f.rise, f.side) = patiocnc_core::flute::Pattern::Zigzag.waves(3.0, 6.0);
    if let Some(w) = f.side.as_mut() {
        w.phase = -112.5;
    }
    p.flute = Some(f);
}

fn plug(d: &mut ProjectData, v: f64) {
    let (vbit, flat) = (tool(d, "vbit"), tool(d, "flat"));
    let mut plug = d.ops[0].clone();
    d.ops[0].p.kind = OpKind::Pocket;
    d.ops[0].p.tool = flat.clone();
    plug.id = d.new_operation_id();
    plug.p.kind = OpKind::Plug;
    plug.p.tool = vbit;
    plug.p.tool2 = Some(flat);
    plug.p.depth = v;
    plug.p.piece = Some(PlugPiece {
        x: -v,
        y: 20.0,
        w: 120.0,
        h: 80.0,
        t: 12.0,
        mat: "wood".into(),
        zr: "ll".into(),
        zm: "top".into(),
        zh: 0.0,
        same: false,
    });
    d.act = Some(plug.id);
    d.ops.push(plug);
}

fn pen(d: &mut ProjectData, v: f64) {
    let pen = tool(d, "pen");
    let p = &mut d.ops[0].p;
    p.kind = OpKind::Draw;
    p.tool = pen;
    p.depth = v;
    p.lift = Some(5.5);
    p.join = Some(0.75);
    p.repeat = Some(3);
    p.dwell = Some(0.25);
    p.hatch = Some(patiocnc_core::model::Hatch {
        gap: Some(0.9),
        ..Default::default()
    });
}

fn several(d: &mut ProjectData, v: f64) {
    vcarve(d, v);
    let mut second = d.ops[0].clone();
    second.id = d.new_operation_id();
    pocket_params(&mut second.p, tool(d, "flat"), v);
    d.ops.push(second);
}

fn pocket_params(p: &mut OpParams, flat: String, v: f64) {
    p.kind = OpKind::Pocket;
    p.tool = flat;
    p.tool2 = None;
    p.depth = v;
}

/// The project of the audits with long cutter names and the case's operations; the operation the case is about is the
/// active one (both are selected for "several operations"). Advanced options are open: `measure` sets the context's
/// flag, which `App::ui_frame` copies from `show_op_advanced` in the app, and checks an Advanced row was drawn.
fn app(setup: Setup, select_all: bool, v: f64, inches: bool, fractions: bool) -> App {
    let mut a = crate::audit::project_for_tests();
    a.ui.disp_in = inches;
    a.ui.frac_in = fractions;
    a.ui.show_op_advanced = true;
    a.edit(None, |d| {
        for t in &mut d.tools {
            t.name = match t.shape.as_str() {
                "vbit" => "V-bit 90° 12.7 mm engraving long reach carbide insert",
                "ball" => "Tapered ball nose 3.175 mm long reach finishing cutter",
                _ => "Upcut spiral end mill 6.35 mm long reach compression",
            }
            .into();
        }
        setup(d, v);
        if d.act.is_none() {
            d.act = Some(d.ops[0].id);
        }
    });
    if select_all {
        a.ui.op_sel = a.doc.data().ops.iter().map(|o| o.id).collect();
    }
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    a
}

/// What one drawing of the panel measured.
#[derive(Default)]
struct Measure {
    /// The widest line any form section's layout took (`Plan::used`, points at the drawn scale), the inspector's inside
    /// width, and the right edge of the rightmost text drawn, from the inspector's inside left edge.
    used: f32,
    inside: f32,
    text_right: f32,
    stacked: usize,
    sections: usize,
    /// Texts drawn cut short (egui's own elision, or `widgets::elide_text`), other than the cutters' names, which are long on
    /// purpose: reported in the table, not failed (a choice that does not fit is cut short, as everywhere: layout plan Q3).
    elided: Vec<String>,
    /// The panel content's width beside the panel's.
    failures: Vec<String>,
}

/// Every text drawn: its rectangle, its words and its clip.
fn texts(shapes: &[ClippedShape]) -> Vec<(Rect, String, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(Rect, String, Rect)>) {
        match s {
            egui::Shape::Text(t) => out.push((
                t.galley.rect.translate(t.pos.to_vec2()),
                t.galley.text().to_string(),
                clip,
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, c.clip_rect, &mut out);
    }
    out
}

/// The texts egui itself cut short (a label that truncates), whole as far as drawn.
fn elided_galleys(shapes: &[ClippedShape]) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) if t.galley.elided => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// Draws the right panel `panel_w` wide a few frames and measures the last one.
fn measure(a: &mut App, size: f32, panel_w: f32, want: &[&str], neg: bool) -> Measure {
    measure_in(a, size, panel_w, want, neg, WINDOW_H)
}

/// [`measure`] in a window `window_h` tall.
fn measure_in(
    a: &mut App,
    size: f32,
    panel_w: f32,
    want: &[&str],
    neg: bool,
    window_h: f32,
) -> Measure {
    let ctx = styled(size);
    let font = ctx.global_style().text_styles[&egui::TextStyle::Button].size;
    let lane = {
        let s = &ctx.global_style().spacing.scroll;
        s.bar_width + s.bar_inner_margin + s.bar_outer_margin
    };
    let w = panel_w - lane;
    let (inches, fractions) = (a.ui.disp_in, a.ui.frac_in);
    let mut last = None;
    let (mut nums, mut secs, mut cut) = (vec![], vec![], vec![]);
    for i in 0..8 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(w + 40.0, window_h),
            )),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        drawn::take(&ctx);
        seen::take(&ctx);
        crate::widgets::tiplog::take(&ctx);
        let mut panel = None;
        let out = crate::headless::run_ui(&ctx, input, |ui| {
            crate::widgets::set_inches(ui.ctx(), inches);
            crate::widgets::set_fractions(ui.ctx(), fractions);
            crate::widgets::set_op_advanced(ui.ctx(), true);
            let r = a.show_right_at(ui, w);
            panel = Some((r.response.rect, r.inner));
        });
        nums = drawn::take(&ctx);
        secs = seen::take(&ctx);
        cut = crate::widgets::tiplog::take(&ctx).elided;
        last = Some((out, panel.expect("the panel was drawn")));
    }
    let (out, (panel, content)) = last.expect("frames ran");
    let tool_names: Vec<String> = a.doc.data().tools.iter().map(|t| t.name.clone()).collect();
    let inner = panel.shrink(MARGIN);
    let mut m = Measure {
        used: secs.iter().map(|s| s.used).fold(0.0, f32::max),
        inside: inner.width(),
        text_right: texts(&out.shapes)
            .iter()
            .filter(|(_, t, _)| !t.trim().is_empty())
            .map(|(r, ..)| r.max.x - inner.min.x)
            .fold(0.0, f32::max),
        stacked: secs.iter().filter(|s| s.stacked).count(),
        sections: secs.len(),
        elided: cut
            .iter()
            .chain(&elided_galleys(&out.shapes))
            .filter(|t| !tool_names.contains(t))
            .cloned()
            .collect(),
        ..Default::default()
    };
    let mut failures = vec![];
    let mut fail = |s: String| failures.push(s);
    // egui paints only what is inside the window: a card whose last text is within a row of its bottom may go on below it
    // The pinned result is deliberately at the bottom. Check its clipping below,
    // and measure the scrollable form against the space above it.
    let footer = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("operation_result_rect")));
    let bottom = texts(&out.shapes)
        .iter()
        .filter(|(r, ..)| footer.is_none_or(|f| !f.contains(r.center())))
        .map(|(r, ..)| r.max.y)
        .fold(0.0, f32::max);
    if ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique("operation_form_overflows")))
        .unwrap_or_default()
        || bottom > footer.map_or(window_h, |f| f.top()) - 4.0 * size
    {
        fail(format!(
            "the card's text reaches {bottom:.0} of the {window_h} window: rows below it may not have been drawn"
        ));
    }
    if (panel.width() - w).abs() > 0.5 || content.width() > panel.width() + 0.5 {
        fail(format!(
            "the panel is {:.1} wide with content {:.1} (should be {w:.0})",
            panel.width(),
            content.width()
        ));
    }
    for (r, t, clip) in texts(&out.shapes) {
        if t.trim().is_empty() {
            continue;
        }
        if r.min.x < clip.min.x - 0.5
            || r.max.x > clip.max.x + 0.5
            || r.min.y < clip.min.y - 0.5
            || r.max.y > clip.max.y + 0.5
        {
            fail(format!("\"{t}\" {r:?} is cut by its clip {clip:?}"));
        }
        if r.min.x < inner.min.x - 0.5 || r.max.x > inner.max.x + 0.5 {
            fail(format!("\"{t}\" {r:?} leaves the inspector {inner:?}"));
        }
    }
    // every other shape (fields, buttons, frames, icons) inside the panel; the panel's own fill and edge span it
    for c in &out.shapes {
        let b = c.shape.visual_bounding_rect();
        if !b.is_positive() || b.width() >= panel.width() - 1.0 {
            continue;
        }
        if b.min.x < panel.min.x + 1.0 && b.width() < 2.0 {
            continue;
        }
        if b.min.x < inner.min.x - 1.0 || b.max.x > inner.max.x + 1.0 {
            fail(format!("a shape {b:?} leaves the inspector {inner:?}"));
        }
    }
    for (i, sec) in secs.iter().enumerate() {
        if sec.used > sec.avail + 0.5 {
            fail(format!(
                "form section {i} lays out {:.1} in {:.1}",
                sec.used, sec.avail
            ));
        }
    }
    for n in &nums {
        if n.size != font {
            fail(format!(
                "\"{}\" is drawn at {} (the field's font is {font})",
                n.text, n.size
            ));
        }
        if !n.text_area.expand(0.5).contains_rect(n.rect) {
            fail(format!(
                "\"{}\" {:?} runs out of its field {:?}",
                n.text, n.rect, n.text_area
            ));
        }
    }
    let shown = |t: &str| {
        nums.iter()
            .any(|n| n.text == t || n.text.replace(',', ".") == t)
    };
    for want in want {
        if !shown(want) {
            fail(format!("no field shows \"{want}\" whole"));
        }
    }
    if neg && !shown(&format!("-{}", want[0])) {
        fail(format!("no field shows \"-{}\" whole", want[0]));
    }
    m.failures = failures;
    m
}

/// The child of `the_operation_card_fits_the_inspector`: checks the Job summary and prints one line per case of the card, for the
/// language it is told.
#[test]
fn width_proof_in_one_language() {
    let Ok(lang) = std::env::var("PATIOCNC_WIDTH_LANG") else {
        return;
    };
    crate::widgets::set_mm_decimals(2);
    crate::widgets::set_inch_precision(4, 64);
    let bad = job_summary_misfits(Some(&lang));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for (case, setup) in CASES {
        for (units, inches, fractions, v, want, stock) in UNITS {
            // The single V-carve shows Advanced. Its mix with Pocket shows
            // only shared fields, including the common depth checked below.
            let want = if case == CASES[0].0 {
                vec![want, stock]
            } else {
                vec![want]
            };
            let mut a = app(setup, case == "several operations", v, inches, fractions);
            // after the app's start, which sets the language of the preferences
            patiocnc_core::i18n::set_language(&lang);
            assert_eq!(patiocnc_core::i18n::language(), lang);
            for w in WIDTHS {
                for scale in SCALES {
                    let panel_w = (w * scale).round();
                    let m = measure(&mut a, FONT_1 * scale, panel_w, &want, case == CASES[5].0);
                    println!(
                        "PROOF\t{w}\t{scale}\t{lang}\t{units}\t{case}\t{:.1}\t{:.1}\t{:.1}\t{}\t{}\t{}\t{}",
                        m.used,
                        m.inside,
                        m.text_right,
                        m.stacked,
                        m.sections,
                        m.elided.join(" | "),
                        m.failures.join(" | ")
                    );
                }
            }
        }
    }
}

/// One line of a child's output.
struct Line {
    w: f32,
    scale: String,
    lang: String,
    units: String,
    case: String,
    used: f32,
    inside: f32,
    text_right: f32,
    stacked: usize,
    sections: usize,
    elided: String,
    fail: String,
}

fn parse(out: &str) -> Vec<Line> {
    out.lines()
        .filter_map(|l| l.strip_prefix("PROOF\t"))
        .map(|l| {
            let f: Vec<&str> = l.splitn(12, '\t').collect();
            Line {
                w: f[0].parse().unwrap(),
                scale: f[1].into(),
                lang: f[2].into(),
                units: f[3].into(),
                case: f[4].into(),
                used: f[5].parse().unwrap(),
                inside: f[6].parse().unwrap(),
                text_right: f[7].parse().unwrap(),
                stacked: f[8].parse().unwrap(),
                sections: f[9].parse().unwrap(),
                elided: f.get(10).copied().unwrap_or("").into(),
                fail: f.get(11).copied().unwrap_or("").into(),
            }
        })
        .collect()
}

/// The proof: every case at every candidate width, scale, language and unit. Prints the table (width × scale × language ×
/// units: the inspector's inside width, the widest section line its layout took, the rightmost rendered text edge and the
/// least margin between it and the inside right edge, the sections stacked, pass or the first failure)
/// and fails when the shipped width does not pass everywhere.
#[test]
fn the_operation_card_fits_the_inspector() {
    // the shipped width is one of the candidates, or the proof below would measure nothing for it
    assert!(
        WIDTHS.contains(&crate::RIGHT_W),
        "RIGHT_W {} is not among the widths the proof measures {WIDTHS:?}",
        crate::RIGHT_W
    );
    let exe = std::env::current_exe().unwrap();
    let config = |code: &str| {
        std::env::temp_dir().join(format!("patio-width-proof-{}-{code}", std::process::id()))
    };
    let children: Vec<_> = LANGS
        .iter()
        .map(|code| {
            let child = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "panels::tests::width_proof::width_proof_in_one_language",
                    "--nocapture",
                ])
                .env("PATIOCNC_WIDTH_LANG", code)
                .env("PATIOCNC_CONFIG_DIR", config(code))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            (code, child)
        })
        .collect();
    let mut lines = vec![];
    for (code, child) in children {
        let out = child.wait_with_output().unwrap();
        // each child's own settings folder goes with it
        let _ = std::fs::remove_dir_all(config(code));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{code}: {text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let got = parse(&text);
        assert_eq!(
            got.len(),
            CASES.len() * UNITS.len() * WIDTHS.len() * SCALES.len(),
            "{code}: every case measured"
        );
        lines.extend(got);
    }
    println!("| Width | Scale | Language | Units | Inside width | Widest section line (layout) | Rightmost text edge | Least text margin | Stacked sections | Cut short | Result |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for w in WIDTHS {
        for scale in SCALES {
            for lang in LANGS {
                for (units, ..) in UNITS {
                    let row: Vec<&Line> = lines
                        .iter()
                        .filter(|l| {
                            l.w == w
                                && l.scale == scale.to_string()
                                && l.lang == lang
                                && l.units == units
                        })
                        .collect();
                    let used = row.iter().map(|l| l.used).fold(0.0, f32::max);
                    let inside = row.iter().map(|l| l.inside).fold(f32::MAX, f32::min);
                    let right = row.iter().map(|l| l.text_right).fold(0.0, f32::max);
                    let margin = row
                        .iter()
                        .map(|l| l.inside - l.text_right)
                        .fold(f32::MAX, f32::min);
                    let stacked: usize = row.iter().map(|l| l.stacked).sum();
                    let sections: usize = row.iter().map(|l| l.sections).sum();
                    let failed: Vec<&&Line> = row.iter().filter(|l| !l.fail.is_empty()).collect();
                    // texts cut short with an ellipsis (cutter names aside): counted, with the first
                    let cut: Vec<&str> = row
                        .iter()
                        .flat_map(|l| l.elided.split(" | ").filter(|t| !t.is_empty()))
                        .collect();
                    let cut = match cut.first() {
                        None => "none".to_string(),
                        Some(t) => format!("{} (\"{t}\")", cut.len()),
                    };
                    let result = match failed.first() {
                        None => "pass".to_string(),
                        Some(l) => format!(
                            "**fail** ({} of {} cards; first: {}: {})",
                            failed.len(),
                            row.len(),
                            l.case,
                            l.fail.split(" | ").next().unwrap_or("")
                        ),
                    };
                    println!(
                        "| {w} | {scale} | {lang} | {units} | {inside:.1} | {used:.1} | {right:.1} | {margin:.1} | {stacked} of {sections} | {cut} | {result} |"
                    );
                }
            }
        }
    }
    for l in lines.iter().filter(|l| !l.fail.is_empty()) {
        println!(
            "FAIL {} × {} {} {} {}: {}",
            l.w, l.scale, l.lang, l.units, l.case, l.fail
        );
    }
    let shipped = crate::RIGHT_W;
    let bad: Vec<&Line> = lines
        .iter()
        .filter(|l| l.w == shipped && !l.fail.is_empty())
        .collect();
    assert!(
        bad.is_empty(),
        "the operation card does not fit the {shipped}-point inspector: {} cases, first {} × {} {} {}: {}",
        bad.len(),
        bad[0].scale,
        bad[0].lang,
        bad[0].units,
        bad[0].case,
        bad[0].fail
    );
}

/// The proof cannot pass a card it did not see whole: in a window shorter than the card, the rows below it are not painted, and
/// the proof says so instead of passing them unchecked.
#[test]
fn a_card_longer_than_the_window_fails_the_proof() {
    crate::widgets::set_mm_decimals(2);
    let (_, setup) = CASES[0];
    let (_, inches, fractions, v, want, stock) = UNITS[0];
    let mut a = app(setup, false, v, inches, fractions);
    let whole = measure(&mut a, FONT_1, crate::RIGHT_W, &[want, stock], false);
    assert!(whole.failures.is_empty(), "{:?}", whole.failures);
    let short = measure_in(&mut a, FONT_1, crate::RIGHT_W, &[want], false, 600.0);
    assert!(
        short
            .failures
            .iter()
            .any(|f| f.contains("may not have been drawn")),
        "{:?}",
        short.failures
    );
}

/// What does not fit in Preview's Job summary (its Summary, G-code and Notes tabs) at the inspector widths and every text scale,
/// in the language set after the app's start.
fn job_summary_misfits(lang: Option<&str>) -> Vec<String> {
    use crate::app::{ExportTab, Step};
    let mut bad = vec![];
    for tab in [ExportTab::Export, ExportTab::Gcode, ExportTab::Notes] {
        for &w in &WIDTHS {
            for scale in SCALES {
                let mut a = app(profile, false, 10.5, false, false);
                if let Some(lang) = lang {
                    patiocnc_core::i18n::set_language(lang);
                }
                a.ui.step = Step::Export;
                a.ui.export_tab = tab;
                // the panel grows with the text, as in the window
                let m = measure(&mut a, FONT_1 * scale, (w * scale).round(), &[], false);
                // the setup sheet's button is at the panel's bottom, so its text always reaches it; the G-code view scrolls both
                // ways, so its lines run past its clip on purpose
                let code = |f: &str| {
                    let t = f.trim_start_matches('"');
                    t.starts_with(['(', '%', ';'])
                        || (t.starts_with(|c: char| c.is_ascii_uppercase())
                            && t[1..].starts_with(|c: char| c.is_ascii_digit() || c == '-'))
                };
                for f in m.failures {
                    if f.starts_with("the card's text reaches")
                        || (tab == ExportTab::Gcode
                            && (code(&f) || f.starts_with("a shape"))
                            && (f.contains("is cut by its clip")
                                || f.contains("leaves the inspector")))
                    {
                        continue;
                    }
                    bad.push(format!("{lang:?} {tab:?} {w} ×{scale}: {f}"));
                }
            }
        }
    }
    bad
}

/// Nothing leaves the Job summary and no text is cut by its clip (the other languages: `width_proof_in_one_language`).
#[test]
fn the_job_summary_fits_the_inspector() {
    let bad = job_summary_misfits(None);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
