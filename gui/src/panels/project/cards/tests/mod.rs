//! The operation card draws its numbers whole (`docs/engineering/interface.md`, *Form rows*): a V-carve with its clearing end mill and a
//! plug cut from a separate piece, in millimetres, decimal inches and fractional inches, at text scale 1 and 1.5. Each value is
//! drawn with every decimal of the display precision, at the field's own font, inside the field.
mod rows;

use crate::fields::number::tests::{frames_app, styled};
use crate::widgets::number::drawn;
use patiocnc_core::model::PlugPiece;
use patiocnc_core::opkind::{OpKind, Setting};

/// The default UI font size: text scale 1.
const FONT_1: f32 = 11.0 * 96.0 / 72.0;

/// The project of the audits with its operation made a two-tool V-carve (V-bit and flat end mill) `depth` deep, or a plug cut
/// from a piece of its own at `x` (mm).
/// (Whether it is the V-carve is given, not compared: the panels ask `opkind` about kinds, `opkind_cards` checks.)
fn card(
    kind: OpKind,
    vcarve: bool,
    depth: f64,
    x: f64,
    inches: bool,
    fractions: bool,
) -> crate::app::App {
    let mut a = crate::audit::project_for_tests();
    a.ui.disp_in = inches;
    a.ui.frac_in = fractions;
    a.edit(None, |d| {
        let id = |shape: &str| {
            d.tools
                .iter()
                .find(|t| t.shape == shape)
                .map(|t| t.id.clone())
        };
        let (flat, vbit) = (id("flat"), id("vbit"));
        let o = &mut d.ops[0];
        o.p.kind = kind;
        o.p.tool = if vcarve { vbit } else { flat.clone() }.unwrap_or_default();
        o.p.tool2 = flat;
        o.p.depth = depth;
        if vcarve {
            o.p.flat = Some(depth / 2.0);
        }
        if !vcarve {
            o.p.piece = Some(PlugPiece {
                x,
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
        }
    });
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    a
}

#[test]
fn the_card_draws_its_numbers_whole_at_the_field_font() {
    crate::widgets::set_mm_decimals(2);
    // (kind, whether it is the V-carve, depth in mm, piece x in mm, inches, fractions, a text the card must show)
    let cases = [
        (OpKind::VCarve, true, 10.5, 0.0, false, false, "10.5"),
        (
            OpKind::VCarve,
            true,
            0.2067 * 25.4,
            0.0,
            true,
            false,
            "0.2067",
        ),
        (OpKind::VCarve, true, 405.60625, 0.0, true, true, "15 31/32"),
        (OpKind::Plug, false, 6.0, -12.5, false, false, "-12.5"),
    ];
    for size in [FONT_1, 22.0] {
        for (kind, vcarve, depth, x, inches, fractions, want) in cases {
            crate::widgets::set_inch_precision(4, 64);
            let mut a = card(kind, vcarve, depth, x, inches, fractions);
            let ctx = styled(size);
            let font = ctx.global_style().text_styles[&eframe::egui::TextStyle::Button].size;
            let texts = frames_app(&ctx, &mut a);
            let case = format!("{kind} {want} at {size}px");
            let t = texts.iter().find(|t| t.text == want).unwrap_or_else(|| {
                panic!(
                    "{case}: no field shows it: {:?}",
                    texts.iter().map(|t| &t.text).collect::<Vec<_>>()
                )
            });
            check(&case, t, font);
            // every other number the main rows draw is whole too (the rows not yet moved to the shared rows may still shrink)
            for t in texts.iter().filter(|t| t.size == font) {
                assert!(
                    t.text_area.expand(0.5).contains_rect(t.rect),
                    "{case}: \"{}\" {:?} runs out of its field {:?}",
                    t.text,
                    t.rect,
                    t.text_area
                );
            }
        }
    }
}

fn check(case: &str, t: &drawn::Text, font: f32) {
    assert_eq!(t.size, font, "{case}: the field's own font, never smaller");
    assert!(
        t.text_area.expand(0.5).contains_rect(t.rect),
        "{case}: the text {:?} lies inside the field's text area {:?}",
        t.rect,
        t.text_area
    );
}

/// The other card families draw their numbers whole too: a pocket with every advanced option on (helical entry, adaptive
/// clearing, slowing in corners, lead-in, custom feeds) and Advanced options open, a relief's steps and a flute with a pattern,
/// at text scale 1 and 1.5. Each value named is drawn at the field's font, inside the field; so is every other number.
#[test]
fn the_other_card_families_draw_their_numbers_whole() {
    use patiocnc_core::model::CustomFeeds;
    crate::widgets::set_mm_decimals(2);
    let pocket = |p: &mut patiocnc_core::model::OpParams| {
        p.kind = OpKind::Pocket;
        p.helix = true;
        p.helix_d = Some(87.5);
        p.helix_a = Some(2.25);
        p.adaptive = true;
        p.adaptive_so = Some(12.75);
        p.cslow = Some(55.5);
        p.lead = Some(2.5);
        p.custom = Some(CustomFeeds {
            rpm: Some(18000.0),
            feed: Some(1234.5),
            plunge: Some(300.0),
            so: Some(45.5),
        });
    };
    let relief = |p: &mut patiocnc_core::model::OpParams| {
        p.kind = OpKind::Relief;
        p.r_so = Some(37.5);
        p.f_so = Some(8.25);
    };
    let flute = |p: &mut patiocnc_core::model::OpParams| {
        p.kind = OpKind::Flute;
        let mut f = patiocnc_core::flute::Flute::default();
        (f.rise, f.side) = patiocnc_core::flute::Pattern::Zigzag.waves(3.0, 6.0);
        if let Some(w) = f.side.as_mut() {
            w.phase = -112.5;
        }
        p.flute = Some(f);
    };
    type Setup = fn(&mut patiocnc_core::model::OpParams);
    let cases: [(&str, Setup, &[&str]); 3] = [
        (
            "pocket",
            pocket,
            &["87.5", "2.25", "12.75", "55.5", "18000", "1234.5", "45.5"],
        ),
        ("relief", relief, &["37.5", "8.25"]),
        ("flute", flute, &["-112.5"]),
    ];
    for size in [FONT_1, 22.0] {
        for (name, setup, want) in cases {
            let mut a = crate::audit::project_for_tests();
            a.ui.show_op_advanced = true;
            a.edit(None, |d| {
                let flat = d
                    .tools
                    .iter()
                    .find(|t| t.shape == "flat")
                    .map(|t| t.id.clone());
                let ball = d
                    .tools
                    .iter()
                    .find(|t| t.shape == "ball")
                    .map(|t| t.id.clone());
                let o = &mut d.ops[0];
                o.p.tool = flat.clone().unwrap_or_default();
                setup(&mut o.p);
                if name == "relief" {
                    o.p.tool = ball.unwrap_or_default();
                    o.p.tool2 = flat;
                }
            });
            a.after_doc_edit();
            let _ = crate::fuzz::settle(&mut a);
            let ctx = styled(size);
            let font = ctx.global_style().text_styles[&eframe::egui::TextStyle::Button].size;
            let texts = frames_app(&ctx, &mut a);
            for w in want {
                let case = format!("{name} {w} at {size}px");
                let t = texts.iter().find(|t| t.text == *w).unwrap_or_else(|| {
                    panic!(
                        "{case}: no field shows it: {:?}",
                        texts.iter().map(|t| &t.text).collect::<Vec<_>>()
                    )
                });
                check(&case, t, font);
            }
            for t in texts.iter().filter(|t| t.size == font) {
                assert!(
                    t.text_area.expand(0.5).contains_rect(t.rect),
                    "{name} at {size}px: \"{}\" {:?} runs out of its field {:?}",
                    t.text,
                    t.rect,
                    t.text_area
                );
            }
        }
    }
}

/// Draws the app a few frames with `events` in the first one.
fn run(
    ctx: &eframe::egui::Context,
    a: &mut crate::app::App,
    t: &mut f64,
    events: Vec<eframe::egui::Event>,
) {
    use eframe::egui::{self, Pos2, Rect};
    for (i, ev) in [events, vec![], vec![]].into_iter().enumerate() {
        *t += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1920.0, 2000.0))),
            time: Some(*t),
            events: ev,
            ..Default::default()
        };
        let _ = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
        let _ = i;
    }
}

/// Clicks at `pos`.
fn click(
    ctx: &eframe::egui::Context,
    a: &mut crate::app::App,
    t: &mut f64,
    pos: eframe::egui::Pos2,
) {
    use eframe::egui::{Event, Modifiers, PointerButton};
    run(ctx, a, t, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let ev = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(ctx, a, t, vec![ev]);
    }
}

/// The control and the reset slot the row made with `key` drew last.
fn drawn(
    ctx: &eframe::egui::Context,
    key: &str,
) -> (eframe::egui::Rect, Option<eframe::egui::Rect>) {
    let id = crate::fields::row::drawn_at(eframe::egui::Id::unique(key));
    ctx.data(|d| d.get_temp(id))
        .unwrap_or_else(|| panic!("the card drew no row {key}"))
}

/// The card's operation, set up by `setup` and drawn in the Operations step.
fn card_app(
    setup: impl FnOnce(&mut patiocnc_core::model::ProjectData),
) -> (eframe::egui::Context, crate::app::App, f64) {
    let mut a = crate::audit::project_for_tests();
    a.edit(None, setup);
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    let ctx = styled(FONT_1);
    let mut t = 0.0;
    run(&ctx, &mut a, &mut t, vec![]);
    (ctx, a, t)
}

fn tool_of(d: &patiocnc_core::model::ProjectData, shape: &str) -> String {
    d.tools
        .iter()
        .find(|t| t.shape == shape)
        .map(|t| t.id.clone())
        .unwrap_or_default()
}

/// Each override's reset button stores "not set" (`None`), never the default as a value of its own: a pocket's pass depth,
/// a V-carve's flat depth, a pen's lift and its fill's line spacing; taking a V-carve's clearing tool off leaves its flat
/// floor as it was (its follow-up only adds one when a tool is chosen).
#[test]
fn a_reset_button_takes_the_override_off() {
    use patiocnc_core::model::{Hatch, OpParams};
    type Read = fn(&OpParams) -> bool;
    type Setup = fn(&mut patiocnc_core::model::ProjectData);
    let cases: [(&str, Setup, String, Read); 5] = [
        (
            "pocket pass",
            |d| {
                let f = tool_of(d, "flat");
                let p = &mut d.ops[0].p;
                p.kind = OpKind::Pocket;
                p.tool = f;
                p.pass_depth = Some(1.234);
            },
            Setting::PassDepth.name(),
            |p| p.pass_depth.is_none(),
        ),
        (
            "v-carve flat",
            |d| {
                let v = tool_of(d, "vbit");
                let p = &mut d.ops[0].p;
                p.kind = OpKind::VCarve;
                p.tool = v;
                p.depth = 4.0;
                p.flat = Some(1.5);
            },
            Setting::Flat.name(),
            |p| p.flat.is_none(),
        ),
        (
            "pen lift",
            |d| {
                let pen = tool_of(d, "pen");
                let p = &mut d.ops[0].p;
                p.kind = OpKind::Draw;
                p.tool = pen;
                p.lift = Some(5.5);
            },
            Setting::Lift.name(),
            |p| p.lift.is_none(),
        ),
        (
            "hatch gap",
            |d| {
                let pen = tool_of(d, "pen");
                let p = &mut d.ops[0].p;
                p.kind = OpKind::Draw;
                p.tool = pen;
                p.hatch = Some(Hatch {
                    gap: Some(0.9),
                    ..Hatch::default()
                });
            },
            Setting::HatchGap.name(),
            |p| p.hatch.as_ref().is_some_and(|h| h.gap.is_none()),
        ),
        (
            "v-carve clearing tool",
            |d| {
                let (v, f) = (tool_of(d, "vbit"), tool_of(d, "flat"));
                let p = &mut d.ops[0].p;
                p.kind = OpKind::VCarve;
                p.tool = v;
                p.tool2 = Some(f);
                p.depth = 4.0;
                p.flat = Some(1.5);
            },
            "tool2".into(),
            |p| p.tool2.is_none() && p.flat == Some(1.5),
        ),
    ];
    for (name, setup, key, done) in cases {
        let (ctx, mut a, mut t) = card_app(setup);
        let before = a.doc.data().ops[0].p.clone();
        assert!(!done(&before), "{name}: set up with an override");
        let slot = drawn(&ctx, &key)
            .1
            .unwrap_or_else(|| panic!("{name}: a reset slot"));
        click(&ctx, &mut a, &mut t, slot.center());
        let p = &a.doc.data().ops[0].p;
        assert!(
            done(p),
            "{name}: the reset button takes the override off: {p:?}"
        );
    }
}

/// A plug cut from its own piece: a new position moves the piece with the pocket's plug (the panel puts the plug on the piece,
/// which clears the drawing's selection), while another edit of the piece (its thickness) is an ordinary edit of the card.
#[test]
fn moving_the_plug_piece_puts_the_plug_on_it_and_other_piece_edits_are_card_edits() {
    use eframe::egui::{Event, Key, Modifiers};
    for (key, moves) in [("t", false), ("x", true), ("y", true)] {
        let (ctx, mut a, mut t) = card_app(|d| {
            let (v, f) = (tool_of(d, "vbit"), tool_of(d, "flat"));
            let mut plug = d.ops[0].clone();
            d.ops[0].p.kind = OpKind::Pocket;
            d.ops[0].p.tool = f.clone();
            plug.id = d.new_operation_id();
            plug.p.kind = OpKind::Plug;
            plug.p.tool = v;
            plug.p.tool2 = Some(f);
            plug.p.piece = Some(PlugPiece {
                x: 10.0,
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
        });
        let all: Vec<_> = a.doc.data().loops.iter().map(|l| l.id).collect();
        a.doc.set_selection(all.into_iter().collect());
        run(&ctx, &mut a, &mut t, vec![]);
        let before = a.doc.data().ops[1].p.piece.clone().expect("a piece");
        let field = drawn(&ctx, key).0;
        click(
            &ctx,
            &mut a,
            &mut t,
            field.left_center() + eframe::egui::vec2(8.0, 0.0),
        );
        let key_ev = |k| Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        run(&ctx, &mut a, &mut t, vec![key_ev(Key::ArrowUp)]);
        run(&ctx, &mut a, &mut t, vec![key_ev(Key::Enter)]);
        let after = a.doc.data().ops[1].p.piece.clone().expect("a piece");
        assert_ne!(before, after, "{key}: the piece changed");
        assert_eq!(
            a.doc.selection().is_empty(),
            moves,
            "{key}: the plug is put on the piece only when it moves"
        );
    }
}

/// The other card families keep the override semantics: each reset stores "not set" (`None`, or for a relief's depth, not
/// typed): the helical entry's circle and angle, the adaptive and trochoidal stepovers, a bore's helix angle, a custom feed,
/// a relief's depth, pass depth and step stepovers.
#[test]
fn a_reset_button_takes_the_override_off_in_the_other_families() {
    use patiocnc_core::model::{CustomFeeds, OpParams};
    type Read = fn(&OpParams) -> bool;
    type Setup = fn(&mut patiocnc_core::model::ProjectData);
    fn pocket(d: &mut patiocnc_core::model::ProjectData) -> &mut OpParams {
        let f = tool_of(d, "flat");
        let p = &mut d.ops[0].p;
        p.kind = OpKind::Pocket;
        p.tool = f;
        p
    }
    fn relief(d: &mut patiocnc_core::model::ProjectData) -> &mut OpParams {
        let b = tool_of(d, "ball");
        let p = &mut d.ops[0].p;
        p.kind = OpKind::Relief;
        p.tool = b.clone();
        p.tool2 = Some(b);
        p
    }
    let cases: [(&str, Setup, String, Read); 10] = [
        (
            "helix circle",
            |d| {
                let p = pocket(d);
                p.helix = true;
                p.helix_d = Some(60.0);
            },
            Setting::HelixCircle.name(),
            |p| p.helix_d.is_none() && p.helix,
        ),
        (
            "helix angle",
            |d| {
                let p = pocket(d);
                p.helix = true;
                p.helix_a = Some(2.25);
            },
            Setting::HelixAngle.name(),
            |p| p.helix_a.is_none() && p.helix,
        ),
        (
            "adaptive stepover",
            |d| {
                let p = pocket(d);
                p.adaptive = true;
                p.adaptive_so = Some(15.0);
            },
            Setting::Adaptive.name(),
            |p| p.adaptive_so.is_none() && p.adaptive,
        ),
        (
            "trochoidal step",
            |d| {
                let p = pocket(d);
                p.troch = true;
                p.troch_so = Some(25.0);
            },
            Setting::Trochoidal.name(),
            |p| p.troch_so.is_none() && p.troch,
        ),
        (
            "bore angle",
            |d| {
                let f = tool_of(d, "flat");
                let p = &mut d.ops[0].p;
                p.kind = OpKind::Bore;
                p.tool = f;
                p.helix_a = Some(4.5);
            },
            Setting::BoreAngle.name(),
            |p| p.helix_a.is_none(),
        ),
        (
            "custom feed",
            |d| {
                let p = pocket(d);
                p.custom = Some(CustomFeeds {
                    feed: Some(999.0),
                    ..CustomFeeds::default()
                });
            },
            "feed".into(),
            |p| p.custom.as_ref().is_some_and(|c| c.feed.is_none()),
        ),
        (
            "relief depth",
            |d| {
                let p = relief(d);
                p.depth = 7.5;
                p.d_man = true;
            },
            Setting::Depth.name(),
            |p| !p.d_man,
        ),
        (
            "relief pass",
            |d| relief(d).pass_depth = Some(1.25),
            Setting::PassDepth.name(),
            |p| p.pass_depth.is_none(),
        ),
        (
            "relief rough stepover",
            |d| relief(d).r_so = Some(33.0),
            Setting::RoughStepover.name(),
            |p| p.r_so.is_none(),
        ),
        (
            "relief finish stepover",
            |d| relief(d).f_so = Some(7.5),
            Setting::FinishStepover.name(),
            |p| p.f_so.is_none(),
        ),
    ];
    for (name, setup, key, done) in cases {
        let (ctx, mut a, mut t) = card_app(setup);
        let before = a.doc.data().ops[0].p.clone();
        assert!(!done(&before), "{name}: set up with an override");
        let slot = drawn(&ctx, &key)
            .1
            .unwrap_or_else(|| panic!("{name}: a reset slot"));
        click(&ctx, &mut a, &mut t, slot.center());
        let p = &a.doc.data().ops[0].p;
        assert!(
            done(p),
            "{name}: the reset button takes the override off: {p:?}"
        );
    }
}

/// A custom feed is shown and typed in the tool library's speed unit and stored in mm/min; a value typed equal to the tool's
/// follows the tool again (`None`).
#[test]
fn a_typed_custom_feed_is_stored_in_mm_per_minute_and_the_tools_own_follows_the_tool() {
    use eframe::egui::{Event, Key, Modifiers};
    use patiocnc_core::model::CustomFeeds;
    // (speed unit: index in SPEED_UNITS, the text typed as a multiple of the tool's feed in that unit, what is stored)
    let cases = [(0, 1.0, None), (3, 1.0, None), (3, 2.0, Some(2.0))];
    for (unit, times, want) in cases {
        let (ctx, mut a, mut t) = card_app(|d| {
            let f = tool_of(d, "flat");
            let p = &mut d.ops[0].p;
            p.kind = OpKind::Pocket;
            p.tool = f;
            p.custom = Some(CustomFeeds {
                feed: Some(777.0),
                ..CustomFeeds::default()
            });
        });
        a.ui.tool_speed_mm = unit;
        run(&ctx, &mut a, &mut t, vec![]);
        let tool_feed = {
            let d = a.doc.data();
            let id = &d.ops[0].p.tool;
            d.tools
                .iter()
                .find(|x| &x.id == id)
                .map(|x| x.feed)
                .unwrap()
        };
        let k = patiocnc_core::toollib::SPEED_UNITS[unit].1;
        let field = drawn(&ctx, "feed").0;
        click(&ctx, &mut a, &mut t, field.center());
        let key = |key, m| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: m,
        };
        run(&ctx, &mut a, &mut t, vec![key(Key::A, Modifiers::COMMAND)]);
        let typed = format!("{:.3}", tool_feed * times / k);
        run(&ctx, &mut a, &mut t, vec![Event::Text(typed.clone())]);
        run(&ctx, &mut a, &mut t, vec![key(Key::Enter, Modifiers::NONE)]);
        let got = a.doc.data().ops[0].p.custom.as_ref().and_then(|c| c.feed);
        let case = format!("unit {unit}, typed {typed}");
        match want {
            None => assert_eq!(got, None, "{case}: the tool's own feed follows the tool"),
            Some(m) => {
                let g = got.unwrap_or_else(|| panic!("{case}: a feed of its own"));
                assert!(
                    (g - tool_feed * m).abs() < 1e-3 * k,
                    "{case}: stored {g} mm/min, want {}",
                    tool_feed * m
                );
            }
        }
    }
}

/// *Flip selected paths* turns the selected path round and back, each press one step of the undo history; with nothing selected it
/// does nothing.
#[test]
fn the_flip_button_turns_the_selected_paths_round() {
    use eframe::egui::{self, Pos2, Rect};
    use patiocnc_core::flute::{Curve, Flute, Profile};
    let (ctx, mut a, mut t) = card_app(|d| {
        let ball = tool_of(d, "ball");
        let p = &mut d.ops[0].p;
        p.kind = OpKind::Flute;
        p.tool = ball;
        p.depth = 2.0;
        p.flute = Some(Flute {
            profile: Profile::Taper {
                inl: 20.0,
                out: 5.0,
                curve: Curve::Linear,
            },
            ..Flute::default()
        });
    });
    let op = a.doc.data().ops[0].id;
    let path = a
        .doc
        .data()
        .loops
        .iter()
        .find(|l| l.uses_operation(op))
        .unwrap()
        .id;
    let button = |a: &mut crate::app::App, t: &mut f64| -> Pos2 {
        *t += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1920.0, 2000.0))),
            time: Some(*t),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
        out.shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(s) if s.galley.text() == "Flip selected paths" => {
                    Some(s.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("the card shows the button")
    };
    let flips = |a: &crate::app::App| a.doc.data().ops[0].p.flute.clone().unwrap().flip;
    a.doc.set_selection(Default::default());
    for (selected, want) in [
        (false, vec![]),
        (true, vec![path]),
        (true, vec![]),
        (true, vec![path]),
    ] {
        if selected {
            a.doc.set_selection([path].into_iter().collect());
        }
        let at = button(&mut a, &mut t);
        click(&ctx, &mut a, &mut t, at);
        assert_eq!(flips(&a), want);
    }
    assert!(a.doc.undo(patiocnc_core::history::Scope::All).is_some());
    assert!(flips(&a).is_empty(), "one press, one step");
}

/// Tabs by hand are held by the shapes linked to an operation. For one that cuts a whole layer the switch took every tab away, and none
/// could be placed.
#[test]
fn an_operation_that_cuts_a_layer_keeps_its_even_tabs() {
    use eframe::egui;
    for by_layer in [false, true] {
        let (ctx, mut a, mut t) = card_app(|d| {
            let f = tool_of(d, "flat");
            let layer = d.layer_of(&d.loops[0]);
            let p = &mut d.ops[0].p;
            (p.kind, p.tool, p.tabs, p.tab_pts) = (OpKind::Outside, f, true, None);
            p.layers = by_layer.then_some(layer).into_iter().collect();
        });
        let (switch, _) = drawn(&ctx, "placement");
        let manual = switch.right_center() - egui::vec2(12.0, 0.0);
        click(&ctx, &mut a, &mut t, manual);
        assert_eq!(a.doc.data().ops[0].p.tab_pts.is_none(), by_layer);
    }
}

/// A row as wide as four switches side by side put every label of the card above its field.
#[test]
fn the_card_keeps_its_labels_beside_the_fields() {
    for kind in [OpKind::Outside, OpKind::Pocket] {
        let (ctx, mut a, mut t) = card_app(|d| {
            let f = tool_of(d, "flat");
            let p = &mut d.ops[0].p;
            (p.kind, p.tool) = (kind, f);
            p.corners = Some("tbone-short".into());
        });
        crate::fields::row::seen::take(&ctx);
        run(&ctx, &mut a, &mut t, vec![]);
        let seen = crate::fields::row::seen::take(&ctx);
        assert!(!seen.is_empty(), "{kind:?}: the card was drawn");
        assert!(seen.iter().all(|s| !s.stacked), "{kind:?}: {seen:?}");
    }
}

/// What the machine makes of the custom feeds of the second tool is on the card once, as what it makes of the first tool's is.
#[test]
fn a_custom_feed_that_the_machine_lowers_is_on_the_card() {
    use eframe::egui::{self, Pos2, Rect};
    use patiocnc_core::model::CustomFeeds;
    for second in [false, true] {
        let (ctx, mut a, mut t) = card_app(|d| {
            let (flat, vbit) = (tool_of(d, "flat"), tool_of(d, "vbit"));
            let mut machine = patiocnc_core::model::Machine::default();
            machine.feed_max = Some(1500.0);
            d.machine = Some(machine);
            for tool in &mut d.tools {
                tool.feed = 1000.0;
            }
            let p = &mut d.ops[0].p;
            (p.kind, p.tool, p.tool2) = (OpKind::VCarve, vbit, Some(flat));
            (p.depth, p.flat) = (4.0, Some(2.0));
            let custom = Some(CustomFeeds {
                feed: Some(5000.0),
                ..Default::default()
            });
            *(if second {
                &mut p.custom2
            } else {
                &mut p.custom
            }) = custom;
        });
        t += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1920.0, 2000.0))),
            time: Some(t),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
        let said = |what: &str| {
            let texts = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            });
            texts.filter(|t| t.contains(what)).count()
        };
        let own = said("Held to the machine's limits");
        let note = said("the machine's limits change the custom feeds and speeds");
        assert_eq!((own, note), if second { (0, 1) } else { (1, 0) });
    }
}
