//! The operation card draws its numbers whole (workspace plan, *Acceptance checks*): a V-carve with its clearing end mill and a
//! plug cut from a separate piece, in millimetres, decimal inches and fractional inches, at text scale 1 and 1.5. Each value is
//! drawn with every decimal of the display precision, at the field's own font, inside the field.
use crate::fields::number::tests::{frames_app, styled};
use crate::widgets::number::drawn;
use patiocnc_core::model::PlugPiece;
use patiocnc_core::opkind::OpKind;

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
