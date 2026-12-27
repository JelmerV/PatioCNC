//! Every number field shows its value whole: at the field's own font, with every decimal, inside its box, in every language,
//! in millimetres, decimal inches and fractional inches (issue #11).
//!
//! The windows of the audits, the operation cards with every option on, the panels of the steps and the drawing's modes are
//! drawn without a window, and what each number field drew is read back ([`drawn`]). A field also has to have room for the
//! values it may be given next ([`probes`]): 12.3456, 12 63/64, 3.17, at the decimals set. The language is a global setting,
//! so each language runs in a process of its own.
use crate::app::{App, Mode, Step, ToolWin};
use crate::fields::number::tests::styled;
use crate::widgets::number::{drawn, TEXT_PAD};
use eframe::egui::{self, Pos2, Rect};
use patiocnc_core::opkind::OpKind;
use std::collections::BTreeMap;

/// (name, inches, fractions, decimals in millimetres, the text scales drawn: the longest texts also at 1.5)
const UNITS: [(&str, bool, bool, usize, &[f32]); 4] = [
    ("mm", false, false, 2, &[1.0]),
    ("mm, 3 decimals", false, false, 3, &[1.0, 1.5]),
    ("in", true, false, 2, &[1.0]),
    ("in, fractions", true, true, 2, &[1.0, 1.5]),
];

/// Fields that would go unnoticed if they were not drawn: (scene, the file that draws them, how many).
const MUST_DRAW: [(&str, &str, usize); 6] = [
    ("grid of points", "canvas/palette.rs", 2),
    ("bolt circle", "canvas/palette.rs", 2),
    ("star", "canvas/palette.rs", 2),
    ("rounded rectangle", "canvas/palette.rs", 1),
    ("rotate", "canvas/handles.rs", 1),
    ("card draw", "cards/rows/pen.rs", 1),
];

type Setup = Box<dyn Fn(&mut App)>;

fn select_all(a: &mut App) {
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
}

/// The tool of the kinds that are not cut with a flat end mill.
const CARD_TOOLS: [(OpKind, &str); 5] = [
    (OpKind::VCarve, "vbit"),
    (OpKind::Photo, "vbit"),
    (OpKind::Chamfer, "vbit"),
    (OpKind::Relief, "ball"),
    (OpKind::Draw, "pen"),
];

/// Every operation kind with all its options on, Advanced open; a plug is cut from a piece of its own.
fn card(a: &mut App, kind: OpKind) {
    a.ui.step = Step::Operations;
    a.ui.show_op_advanced = true;
    a.edit(None, |d| {
        let shape = CARD_TOOLS
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or("flat", |t| t.1);
        let flat = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
        let tool = patiocnc_core::model::Tool {
            id: "card-tool".into(),
            shape: shape.into(),
            angle: 60.0,
            ..flat.clone()
        };
        assert!(kind.tool_fits(&tool), "{kind} with a {shape} tool");
        d.tools.push(tool);
        let flat = Some(flat.id);
        let p = &mut d.ops[0].p;
        p.kind = kind;
        p.tool = "card-tool".into();
        p.depth = 3.17;
        p.pass_depth = Some(1.25);
        (p.tabs, p.helix, p.adaptive, p.air) = (true, true, true, true);
        p.lead = Some(2.0);
        p.join = Some(0.5);
        p.hatch = Some(Default::default());
        p.w_leave = Some(0.3);
        p.flat = Some(1.0);
        p.tool2 = flat.clone();
        p.rest = flat;
        p.custom = Some(patiocnc_core::model::CustomFeeds {
            rpm: Some(9000.0),
            feed: Some(700.0),
            plunge: Some(200.0),
            so: Some(30.0),
        });
        p.custom2 = p.custom.clone();
        // (only a plug uses it)
        p.piece = Some(patiocnc_core::model::PlugPiece {
            x: -327.8,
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
    });
    a.after_doc_edit();
}

/// The windows and the inspector's tools of the audits and what those do not open: the cards, the job setup, the shape inspector, the drawing's modes
/// and the tools whose fields show only in some of their settings.
fn scenes() -> Vec<(String, Setup)> {
    let mut out: Vec<(String, Setup)> = crate::audit::dialogs()
        .into_iter()
        .map(|(n, f)| (n.to_string(), Box::new(f) as Setup))
        .chain(crate::audit::tasks::all())
        .collect();
    for kind in OpKind::ALL {
        out.push((format!("card {kind}"), Box::new(move |a| card(a, kind))));
    }
    let mut add = |n: &str, f: fn(&mut App)| out.push((n.to_string(), Box::new(f)));
    add("job setup", |a| {
        a.ui.step = Step::Design;
        a.doc.sel_mut().clear();
        a.edit(None, |d| {
            d.clamps.push(patiocnc_core::model::Clamp {
                x: -30.0,
                y: 60.0,
                w: 30.0,
                h: 30.0,
                height: 20.0,
            })
        });
    });
    add("shape inspector", |a| {
        a.ui.step = Step::Design;
        select_all(a);
    });
    add("grid of points", |a| {
        a.ui.step = Step::Design;
        a.canvas.mode = Mode::Point;
        a.canvas.shapes.point_grid = true;
    });
    add("bolt circle", |a| {
        a.ui.step = Step::Design;
        a.canvas.mode = Mode::Point;
        a.canvas.shapes.point_ring = true;
    });
    add("star", |a| {
        a.ui.step = Step::Design;
        a.canvas.mode = Mode::Polygon;
        a.canvas.shapes.poly_star = true;
    });
    add("rounded rectangle", |a| {
        a.ui.step = Step::Design;
        a.canvas.mode = Mode::Rect;
        a.canvas.shapes.rounded_rectangles = true;
    });
    add("rotate", |a| {
        a.ui.step = Step::Design;
        select_all(a);
        a.start_rotate();
    });
    add("curve nodes", |a| {
        a.ui.step = Step::Design;
        let c = patiocnc_core::curve::Contour::new([0.0, 0.0])
            .arc([20.0, 0.0], 0.5)
            .line([20.0, 20.0]);
        a.add_contour(c);
        let id = a.doc.data().loops.last().unwrap().id;
        a.canvas.mode = Mode::Node;
        a.canvas.node_edit = Some(id);
        a.canvas.node_sel = [1].into_iter().collect();
    });
    add("backdrop scale", |a| {
        a.ui.step = Step::Design;
        a.edit(None, |d| {
            d.backdrop = Some(patiocnc_core::backdrop::Backdrop {
                name: "plan".into(),
                x: 0.0,
                y: 0.0,
                w: 150.0,
                aspect: 0.7,
                opacity: 0.4,
                visible: true,
                locked: false,
                img: "".into(),
            })
        });
        a.canvas.mode = Mode::Measure;
        a.canvas.measure = vec![[10.0, 10.0], [90.0, 40.0]];
        a.canvas.bd_scale = Some(327.85);
    });
    add("tile fill", |a| {
        a.ui.step = Step::Design;
        select_all(a);
        a.open_tool_window(ToolWin::TileFill);
    });
    add("array along a path", |a| {
        select_all(a);
        a.open_tool_window(ToolWin::Array);
        a.tools.array.along = true;
    });
    add("relief, rounded", |a| {
        select_all(a);
        a.open_tool_window(ToolWin::Relief);
        a.tools.reliefgen.params.profile = patiocnc_core::reliefshapes::Profile::Rounded;
    });
    fn text(a: &mut App, flow: patiocnc_core::text::Flow) {
        a.ui.step = Step::Design;
        a.canvas.mode = Mode::Text;
        let t = &mut a.tools.text;
        t.open = true;
        t.pos = Some([10.0, 20.0]);
        t.content = "Hello".into();
        t.flow = flow;
        t.fit_on = true;
        t.sections = ["spacing", "layout", "position", "shadow"]
            .map(String::from)
            .into();
    }
    add("text, straight", |a| {
        text(a, patiocnc_core::text::Flow::Straight)
    });
    add("text, arc", |a| text(a, patiocnc_core::text::Flow::Arc));
    add("text, shape", |a| text(a, patiocnc_core::text::Flow::Shape));
    // the tool library with the selected tool of another shape, and a machine that asks for the stick-out
    fn tool(a: &mut App, shape: &str) {
        a.ui.win.tools = true;
        a.edit(None, |d| {
            if let Some(m) = d.machine.as_mut() {
                m.holder_on = true;
            }
        });
        let lib = a.libs.tool_libs.current_mut();
        lib.tools[0].shape = shape.into();
        a.libs.tool_sel = lib.tools[0].id.clone();
    }
    add("machine with a holder", |a| {
        for m in &mut a.libs.machines.list {
            m.holder_on = true;
        }
        a.ui.win.machines = true;
    });
    add("tool library, V-bit", |a| tool(a, "vbit"));
    add("tool library, arc", |a| tool(a, "arc"));
    out
}

/// The values a field may be given next, in its shown unit, as far as its limits allow: the texts it has to have room for.
fn probes(m: &drawn::Made) -> Vec<String> {
    let mut v = vec![m.whole.clone()];
    for x in [12.3456, 12.0 + 63.0 / 64.0, 3.17, 0.0625, -12.3456] {
        if (m.lo..=m.hi).contains(&x) {
            v.push(crate::widgets::number::text(x, m.dec, m.frac));
        }
    }
    v
}

/// What is wrong with the number field `t`, drawn with the field font `font` on a screen `screen` wide: (what, the field's
/// width, the width it needs).
fn problem(
    ctx: &egui::Context,
    t: &drawn::Text,
    font: &egui::FontId,
    screen: f32,
) -> Option<(String, f32, f32)> {
    let width = |s: &str| {
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
    };
    let room = t.text_area.width() - 2.0 * TEXT_PAD;
    let (long, need) = probes(&t.made)
        .into_iter()
        .map(|s| (s.clone(), width(&s)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let what = if t.size != font.size {
        format!(
            "\"{}\" is drawn at {:.0} %",
            t.text,
            100.0 * t.size / font.size
        )
    } else if t.text != t.made.whole {
        format!("\"{}\" is drawn as \"{}\"", t.made.whole, t.text)
    } else if need > room + 0.5 {
        format!("no room for \"{long}\"")
    } else if t.clip.height() > 0.0
        && (t.clip.width() < t.field.width() - 0.5 || t.field.right() > screen + 0.5)
    {
        format!(
            "\"{}\" is cut off at the side ({:?} of {:?})",
            t.text, t.clip, t.field
        )
    } else {
        return None;
    };
    let chrome = t.field.width() - room;
    Some((what, t.field.width(), need + chrome))
}

/// The number fields of the app once its windows have settled, on a screen of this size; `t` counts the frames drawn before.
fn frames(ctx: &egui::Context, a: &mut App, screen: egui::Vec2, t: usize) -> Vec<drawn::Text> {
    let mut texts: Vec<drawn::Text> = vec![];
    for i in 1..=8 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(0.1 * (t + i) as f64),
            ..Default::default()
        };
        drawn::take(ctx);
        let _ = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
        let now = drawn::take(ctx);
        let still = |a: &drawn::Text, b: &drawn::Text| (a.field, a.clip) == (b.field, b.clip);
        let done =
            i > 3 && now.len() == texts.len() && now.iter().zip(&texts).all(|(a, b)| still(a, b));
        texts = now;
        if done {
            break;
        }
    }
    texts
}

/// The options of a drawing mode in the row above the drawing: a narrower window keeps them there while they fit, and folds
/// them into the menu, never cuts them off, once they do not. The row comes back as it was when the window does.
#[test]
fn the_drawing_options_stay_in_the_row_while_they_fit() {
    for scene in ["grid of points", "bolt circle", "star", "rounded rectangle"] {
        let (_, setup) = scenes().into_iter().find(|s| s.0 == scene).unwrap();
        let mut a = crate::audit::project_for_tests();
        setup(&mut a);
        let ctx = styled(crate::theme::DEFAULT_FONT_SIZE);
        let mut inline = |t: usize, w: f32| {
            let texts = frames(&ctx, &mut a, egui::vec2(w, 1000.0), t * 10);
            let of_row = texts.iter().filter(|t| t.at.contains("canvas/palette.rs"));
            let whole = |t: &drawn::Text| t.clip.width() >= t.field.width() - 0.5;
            assert!(of_row.clone().all(whole), "{scene}: cut off at {w}");
            of_row.count()
        };
        let all = inline(0, 1800.0);
        assert!(all > 0, "{scene}: nothing in the row at 1800");
        assert_eq!(inline(1, 1790.0), all, "{scene}: 10 points narrower");
        let widths: Vec<f32> = (0..=22).map(|i| 1800.0 - 50.0 * i as f32).collect();
        let narrower: Vec<usize> = widths
            .iter()
            .enumerate()
            .map(|(i, w)| inline(2 + i, *w))
            .collect();
        // (not in order: the side panels close by themselves when the window gets narrow, which gives the row room again)
        assert!(narrower.contains(&0), "{scene}: {narrower:?}");
        let wider: Vec<usize> = widths
            .iter()
            .enumerate()
            .rev()
            .map(|(i, w)| inline(60 - i, *w))
            .collect();
        assert!(
            wider.iter().rev().eq(&narrower),
            "{scene}: {narrower:?} going down, {wider:?} going up"
        );
    }
}

/// The child of `number_fields_show_their_value_whole`: prints a line per field that does not, in the language it is told.
#[test]
fn number_fields_in_one_language() {
    let Ok(lang) = std::env::var("PATIOCNC_NUMBERS_LANG") else {
        return;
    };
    // (with one test thread the line has "test … ... " on it already)
    println!();
    let mut seen = 0;
    for (name, setup) in scenes() {
        for (units, inches, fractions, mm_dec, scales) in UNITS {
            for &scale in scales {
                let mut a = crate::audit::project_for_tests();
                (a.ui.disp_in, a.ui.frac_in, a.ui.mm_dec) = (inches, fractions, mm_dec);
                setup(&mut a);
                let _ = crate::fuzz::settle(&mut a);
                patiocnc_core::i18n::set_language(&lang);
                let ctx = styled(crate::theme::DEFAULT_FONT_SIZE * scale);
                let screen = egui::vec2(1800.0, 1000.0) * scale;
                let texts = frames(&ctx, &mut a, screen, 0);
                for (scene, file, n) in MUST_DRAW {
                    let drawn = texts.iter().filter(|t| t.at.contains(file)).count();
                    assert!(
                        scene != name || drawn >= n,
                        "{name}, {units}, {scale}: {drawn} fields of {file} drawn"
                    );
                }
                let font = egui::TextStyle::Button.resolve(&ctx.global_style());
                seen += texts.len();
                let mut worst: BTreeMap<String, (String, f32, f32)> = BTreeMap::new();
                for t in &texts {
                    if let Some(p) = problem(&ctx, t, &font, screen.x) {
                        let w = worst.entry(t.at.clone()).or_insert(p.clone());
                        if p.2 - p.1 > w.2 - w.1 {
                            *w = p;
                        }
                    }
                }
                for (at, (what, has, need)) in worst {
                    println!("NARROW\t{name}\t{units}\t{scale}\t{at}\t{has:.0}\t{need:.0}\t{what}");
                }
            }
        }
    }
    println!("SEEN\t{seen}");
}

/// Fails when a number field anywhere has to shrink its text, drop decimals or cut it off, in any language and unit.
#[test]
fn number_fields_show_their_value_whole() {
    let exe = std::env::current_exe().unwrap();
    let mut langs = vec!["en", patiocnc_core::i18n::PSEUDO];
    langs.extend(patiocnc_core::i18n::LANGUAGES.iter().map(|l| l.0));
    langs.sort();
    langs.dedup();
    let config = |code: &str| {
        std::env::temp_dir().join(format!("patio-numbers-{}-{code}", std::process::id()))
    };
    let children: Vec<_> = langs
        .iter()
        .map(|code| {
            let child = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "panels::tests::number_room::number_fields_in_one_language",
                    "--nocapture",
                ])
                .env("PATIOCNC_NUMBERS_LANG", code)
                .env("PATIOCNC_CONFIG_DIR", config(code))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            (code, child)
        })
        .collect();
    let mut bad = vec![];
    for (code, child) in children {
        let out = child.wait_with_output().unwrap();
        let _ = std::fs::remove_dir_all(config(code));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{code}: {text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let seen: usize = text
            .lines()
            .find_map(|l| l.strip_prefix("SEEN\t"))
            .map_or(0, |n| n.parse().unwrap());
        assert!(seen > 1000, "{code}: only {seen} number fields were drawn");
        bad.extend(
            text.lines()
                .filter_map(|l| l.strip_prefix("NARROW\t"))
                .map(|l| format!("{code}\t{l}")),
        );
    }
    assert!(
        bad.is_empty(),
        "{} number fields do not show their value whole:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
