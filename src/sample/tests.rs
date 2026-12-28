use super::*;
use crate::role::ToolRole;
use crate::{generate, Units};

fn project(x: f64, y: f64, z: f64, inch: bool) -> ProjectData {
    let mut f = shapes::blank_project();
    let mut m = crate::model::Machine::default();
    m.x = x;
    m.y = y;
    m.z = z;
    f.data.machine = Some(m);
    f.data.tools = crate::setup::starter_tools(crate::setup::ToolChoice {
        inch_sizes: inch,
        ..Default::default()
    });
    f.data.job.safe = 5.0;
    f.data
}

/// The sample fits whatever the machine, stays inside the Z travel, has notes and makes G-code.
#[test]
fn fits_every_machine() {
    for (x, y, z, inch) in [
        (180.0, 100.0, 45.0, false),
        (300.0, 200.0, 60.0, false),
        (800.0, 1200.0, 150.0, false),
        (300.0, 200.0, 60.0, true),
        (400.0, 400.0, 80.0, true),
    ] {
        let mut d = project(x, y, z, inch);
        fill(&mut d, inch).unwrap();
        assert!(
            d.stock.w <= x && d.stock.h <= y && d.stock.t <= z * 0.4 + 1e-9,
            "{x}x{y}x{z}: stock {}x{}x{}",
            d.stock.w,
            d.stock.h,
            d.stock.t
        );
        let b = shapes::bbox_many(d.loops.iter()).unwrap();
        assert!(
            b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= d.stock.w && b[3] <= d.stock.h,
            "{x}x{y}: the shapes leave the stock {b:?}"
        );
        assert!(
            d.ops.len() == 3 && d.ops.iter().all(|o| !o.p.air),
            "a normal cutting project"
        );
        // the lettering is one text group that the Text tool can edit again
        let g = d
            .groups
            .iter()
            .find(|g| g.text.is_some())
            .expect("a text group");
        let letters: Vec<&crate::model::LoopData> =
            d.loops.iter().filter(|l| l.grp == Some(g.id)).collect();
        assert!(
            letters.len() >= 8
                && letters
                    .iter()
                    .all(|l| l.first_operation() == OperationId::from_wire(3))
        );
        let src = line_text_loops(
            "futural",
            &g.text.as_ref().unwrap().content,
            TextStyle::plain(
                g.text.as_ref().unwrap().size,
                g.text.as_ref().unwrap().spacing,
                Align::Center,
            ),
            [0.0, 0.0],
            OperationId::from_wire(3),
        )
        .unwrap();
        let fit = crate::text::fit_affine(&src, &letters);
        assert!(
            fit.is_some_and(|(_, e)| e < 1e-6),
            "the letters no longer match the text settings"
        );
        assert!(d.notes.contains("Air cut") && d.notes.contains(if inch { "in" } else { "mm" }));
        assert!(d.ops.iter().all(|o| o.p.depth <= d.stock.t + 1e-9));
        assert!(
            d.ops[2].p.depth > d.ops[1].p.depth,
            "the lettering must go below the floor of the recess"
        );
        let o = generate(&d, if inch { Units::Imperial } else { Units::Metric })
            .unwrap_or_else(|e| panic!("{x}x{y}x{z}: {e}"));
        assert!(o.lines.len() > 50);
        assert!(
            !o.notes.iter().any(|n| n.starts_with('⚠')),
            "{x}x{y}x{z}: {:?}",
            o.notes
        );
        if inch {
            // round inch sizes
            let q = d.stock.w / 6.35;
            assert!(
                (q - q.round()).abs() < 1e-6,
                "stock width {} is not a whole quarter inch",
                d.stock.w
            );
        }
    }
}

/// Ticking "Air cut" (on all operations, or on any one of them) never lets the tool touch the stock: no cutting move goes below 2 mm
/// above the top, whatever the depths (the lettering is deeper than the recess it sits in), and the program still has all its moves.
#[test]
fn air_cut_never_touches_the_stock() {
    for inch in [false, true] {
        let mut base = project(300.0, 200.0, 60.0, inch);
        fill(&mut base, inch).unwrap();
        let units = if inch { Units::Imperial } else { Units::Metric };
        let f = if inch { 25.4 } else { 1.0 };
        let normal = generate(&base, units).unwrap();
        for mask in 1u8..8 {
            let mut d = base.clone();
            for (k, o) in d.ops.iter_mut().enumerate() {
                o.p.air = mask & (1 << k) != 0;
            }
            let o = generate(&d, units).unwrap_or_else(|e| panic!("air mask {mask}: {e}"));
            assert!(o.lines.iter().any(|l| l.starts_with("G1")));
            // the cutting moves of the air operations stay above the stock; the others still cut
            let zs = |lines: &[String]| {
                lines
                    .iter()
                    .filter(|l| l.starts_with("G1") || l.starts_with("G2") || l.starts_with("G3"))
                    .flat_map(|l| {
                        l.split_whitespace()
                            .filter_map(|w| w.strip_prefix('Z').and_then(|v| v.parse::<f64>().ok()))
                    })
                    .map(|z| z * f - d.stock.top_z())
                    .collect::<Vec<_>>()
            };
            let low = zs(&o.lines).into_iter().fold(f64::MAX, f64::min);
            if mask == 7 {
                assert!(low >= 1.99, "all air: the tool goes down to Z {low}");
            }
            assert!(
                low >= -d.stock.t - 1e-6,
                "mask {mask}: below the bottom of the stock ({low})"
            );
            assert!(
                o.lines.len() >= normal.lines.len() - 5,
                "mask {mask}: the program lost moves"
            );
        }
    }
}

/// The relief-from-shapes sample fits every machine, keeps its shapes and makes clean G-code.
#[test]
fn shaped_relief_sample_fits_every_machine() {
    for (x, y, z, inch) in [
        (180.0, 100.0, 45.0, false),
        (300.0, 200.0, 60.0, false),
        (800.0, 1200.0, 150.0, false),
        (300.0, 200.0, 60.0, true),
    ] {
        let mut d = project(x, y, z, inch);
        fill_shaped_relief(&mut d, inch).unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        assert_eq!(d.loops.len(), 3);
        let r = d.relief.as_ref().unwrap();
        assert_eq!(r.name, "Shapes");
        let (w, h) = r.size();
        assert!(
            r.x >= 0.0 && r.y >= 0.0 && r.x + w <= d.stock.w + 1e-6 && r.y + h <= d.stock.h + 1e-6,
            "{x}x{y}: the relief leaves the stock"
        );
        assert!(
            d.notes.contains("RELIEF FROM SHAPES")
                && d.ops.len() == 1
                && d.ops[0].p.kind == OpKind::Relief
        );
        // the middle of the button is the top of the model, the groove is lower
        let hm = r.heights();
        let at = |fx: f64, fy: f64| {
            hm[((fy * r.ny as f64) as usize).min(r.ny - 1) * r.nx
                + ((fx * r.nx as f64) as usize).min(r.nx - 1)]
        };
        assert!(
            at(0.5, 0.5) > 0.9 && at(0.5 + 0.2 * 0.6, 0.5) < 0.1,
            "button {} groove {}",
            at(0.5, 0.5),
            at(0.62, 0.5)
        );
        let o = generate(&d, if inch { Units::Imperial } else { Units::Metric })
            .unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        assert!(o.lines.len() > 100);
        assert!(
            !o.notes.iter().any(|n| n.starts_with('⚠')),
            "{x}x{y}: {:?}",
            o.notes
        );
    }
}

/// The box sample fits the stock of every machine, is one profile operation over all the plates, and makes G-code.
#[test]
fn box_sample_fits_every_machine() {
    for (x, y, z, inch) in [
        (180.0, 100.0, 45.0, false),
        (300.0, 200.0, 60.0, false),
        (800.0, 1200.0, 150.0, false),
        (300.0, 200.0, 60.0, true),
        (400.0, 400.0, 80.0, true),
    ] {
        let mut d = project(x, y, z, inch);
        fill_box(&mut d, inch).unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        let b = shapes::bbox_many(d.loops.iter()).unwrap();
        assert!(
            b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= d.stock.w && b[3] <= d.stock.h,
            "{x}x{y}: the plates leave the stock {b:?} on {}x{}",
            d.stock.w,
            d.stock.h
        );
        assert!(
            d.loops.len() >= 5
                && d.loops
                    .iter()
                    .all(|l| l.first_operation() == OperationId::from_wire(1))
                && d.ops.len() == 1
                && d.ops[0].p.tabs
                && d.ops[0].p.depth == d.stock.t
        );
        assert!(d.stock.t <= z * 0.4 + 1e-9);
        assert!(d.notes.contains("Box with finger joints"));
        let o = generate(&d, if inch { Units::Imperial } else { Units::Metric })
            .unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        assert!(o.lines.len() > 100);
        assert!(
            !o.notes.iter().any(|n| n.starts_with('⚠')),
            "{x}x{y}: {:?}",
            o.notes
        );
    }
}

/// The plates of the box are far enough apart for a strip of waste between two cuts, and for the holding tabs to have something to hold to
/// (with the plates 6 mm apart the strip was a sliver, and the tabs did nothing).
#[test]
fn box_plates_keep_a_strip_of_stock_between_them() {
    let mut d = project(300.0, 200.0, 60.0, false);
    fill_box(&mut d, false).unwrap();
    let dia = d
        .tools
        .iter()
        .find(|t| t.id == d.ops[0].p.tool)
        .unwrap()
        .dia;
    let boxes: Vec<[f64; 4]> = d
        .loops
        .iter()
        .filter_map(|l| shapes::bbox_many(std::iter::once(l)))
        .collect();
    assert!(boxes.len() >= 5);
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let (gx, gy) = (
                (b[0] - a[2]).max(a[0] - b[2]),
                (b[1] - a[3]).max(a[1] - b[3]),
            );
            assert!(
                gx.max(gy) >= dia * 3.0,
                "two plates are only {:.1} mm apart",
                gx.max(gy)
            );
        }
        // and from the edge of the stock
        assert!(
            a[0] >= dia * 2.0
                && a[1] >= dia * 2.0
                && a[2] <= d.stock.w - dia * 2.0
                && a[3] <= d.stock.h - dia * 2.0
        );
    }
}

/// The relief sample fits every machine, is one relief operation with roughing, finishing and a detail ball, and makes G-code.
#[test]
fn relief_sample_fits_every_machine() {
    for (x, y, z, inch) in [
        (180.0, 100.0, 45.0, false),
        (300.0, 200.0, 60.0, false),
        (800.0, 1200.0, 150.0, false),
        (300.0, 200.0, 60.0, true),
        (400.0, 400.0, 80.0, true),
    ] {
        let mut d = project(x, y, z, inch);
        fill_relief(&mut d, inch).unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        let rel = d.relief.as_ref().unwrap();
        let (w, h) = rel.size();
        assert!(
            rel.x >= 0.0
                && rel.y >= 0.0
                && rel.x + w <= d.stock.w + 1e-9
                && rel.y + h <= d.stock.h + 1e-9,
            "{x}x{y}: the model leaves the stock"
        );
        assert!(
            d.ops.len() == 1
                && d.ops[0].p.kind == OpKind::Relief
                && d.ops[0].p.tool2.is_some()
                && d.ops[0].p.rest.is_some()
        );
        assert!(d.ops[0].p.depth <= d.stock.t + 1e-9 && d.stock.t <= z * 0.4 + 1e-9);
        assert!(d.notes.contains("SAMPLE 3D RELIEF") && d.notes.contains("Detail"));
        let o = generate(&d, if inch { Units::Imperial } else { Units::Metric })
            .unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        assert!(
            o.moves.iter().any(|m| m.role == ToolRole::Second && m.cut)
                && o.moves.iter().any(|m| m.role == ToolRole::Detail && m.cut),
            "{x}x{y}: roughing and detail both cut"
        );
        assert!(
            o.time_min < 30.0,
            "{x}x{y}x{z}: a sample should not take {:.0} minutes",
            o.time_min
        );
        assert!(
            !o.notes.iter().any(|n| n.starts_with('⚠')),
            "{x}x{y}: {:?}",
            o.notes
        );
    }
    // without a smaller ball nose there is no detail tool, and the notes say how to add one
    let mut d = project(300.0, 200.0, 60.0, false);
    d.tools.extend(
        crate::setup::starter_tools(crate::setup::ToolChoice {
            ball: true,
            ..Default::default()
        })
        .into_iter()
        .filter(|t| t.shape == "ball"),
    );
    let big = d
        .tools
        .iter()
        .filter(|t| t.shape == "ball")
        .map(|t| t.dia)
        .fold(0.0, f64::max);
    d.tools.retain(|t| t.shape != "ball" || t.dia >= big);
    fill_relief(&mut d, false).unwrap();
    assert!(d.ops[0].p.rest.is_none() && d.notes.contains("add a smaller ball nose"));
    // no ball nose at all: the starter ones are added to the project, and the notes say so
    d.tools.retain(|t| t.shape != "ball");
    fill_relief(&mut d, false).unwrap();
    assert!(
        d.tools.iter().any(|t| t.shape == "ball") && d.notes.contains("were not in your tool list")
    );
}

#[test]
fn the_oval_sign_fits_a_big_enough_machine_and_cuts() {
    let mut d = project(300.0, 200.0, 60.0, false);
    fill_oval(&mut d).unwrap();
    assert_eq!(d.ops.len(), 4);
    for o in &d.ops {
        assert!(
            d.tools.iter().any(|t| t.id == o.p.tool),
            "op {} has a tool of the project",
            o.id
        );
    }
    let v = d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap();
    assert_eq!(v.shape, "vbit");
    assert!(
        d.ops[3].p.tabs
            && d.ops[3].p.depth <= d.stock.t + 1e-9
            && d.notes.contains("SAMPLE OVAL SIGN")
    );
    let o = generate(&d, Units::Metric).unwrap();
    assert!(o.moves.iter().any(|m| m.cut));
    assert!(!o.notes.iter().any(|n| n.starts_with('⚠')), "{:?}", o.notes);
    // a work area smaller than the sign is turned down, with its size in the message
    let mut small = project(180.0, 100.0, 45.0, false);
    assert!(fill_oval(&mut small).unwrap_err().contains("260"));
    // with no V-bit or engraving bit there is nothing to carve the name with
    let mut flat_only = project(300.0, 200.0, 60.0, false);
    flat_only.tools.retain(|t| t.shape == "flat");
    assert!(fill_oval(&mut flat_only).is_err());
}

/// A warning note starts with the warning sign (the program's panels tell warnings from information by it), also with the operation's name.
#[test]
fn warning_notes_start_with_the_sign() {
    let mut d = project(300.0, 200.0, 60.0, false);
    fill(&mut d, false).unwrap();
    d.machine.as_mut().unwrap().rpm_max = Some(8000.0);
    d.ops[0].p.custom = Some(crate::model::CustomFeeds {
        rpm: Some(20000.0),
        feed: None,
        plunge: None,
        so: None,
    });
    let o = generate(&d, Units::Metric).unwrap();
    let held: Vec<&crate::toolpath::Note> = o
        .notes
        .iter()
        .filter(|n| n.contains("custom feeds and speeds"))
        .collect();
    assert!(!held.is_empty(), "{:?}", o.notes);
    assert!(held[0].starts_with("⚠ "), "{}", held[0]);
    for n in o.notes.iter().filter(|n| n.contains('⚠')) {
        assert!(n.starts_with("⚠ "), "{n}");
    }
}

#[test]
fn no_cutter_is_an_error() {
    let mut d = project(300.0, 200.0, 60.0, false);
    d.tools.clear();
    assert!(fill(&mut d, false).is_err());
}

/// A wide roughing cutter must leave a straight wall at the ends of its rows, not the scallops of its round end between two rows.
#[test]
fn roughing_with_a_wide_cutter_leaves_straight_side_walls() {
    let mut d = project(300.0, 200.0, 60.0, false);
    fill_relief(&mut d, false).unwrap();
    let wide = d
        .tools
        .iter()
        .find(|t| t.name == "8 mm flat end mill")
        .unwrap()
        .id
        .clone();
    d.ops[0].p.tool2 = Some(wide);
    d.ops[0].p.f_off = true;
    d.ops[0].p.rest = None;
    let out = generate(&d, Units::Metric).unwrap();
    let mut sim = crate::sim::Sim::new(&d, 400_000);
    sim.advance(&out.moves, out.moves.len());
    // the left wall of the cleared area, along the middle of the model
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for iy in 0..sim.ny {
        let y = iy as f64 * sim.cell;
        if (y - d.stock.h / 2.0).abs() > 12.0 {
            continue;
        }
        let Some(ix) = (0..sim.nx).find(|&ix| sim.at(ix, iy) < -1.0) else {
            continue;
        };
        let x = ix as f64 * sim.cell;
        lo = lo.min(x);
        hi = hi.max(x);
        // and the cutter has reached the full depth right beside it, wherever the model's rim rises
        assert!(
            sim.at(ix + 7, iy) < -5.5,
            "at y {y:.1} the strip beside the wall is only {:.2} deep",
            sim.at(ix + 7, iy)
        );
    }
    assert!(
        hi - lo < 0.1 + sim.cell,
        "the wall wanders by {:.2} mm",
        hi - lo
    );
}

#[test]
fn sample_projects_json_round_trip_and_share_relief_hm() {
    for kind in [
        Kind::NamePlate,
        Kind::Box,
        Kind::Relief,
        Kind::ShapedRelief,
        Kind::Oval,
        Kind::FlutedColumn,
        Kind::TwoSheets,
    ] {
        let mut pf = crate::shapes::blank_project();
        pf.data = project(300.0, 200.0, 60.0, false);
        fill_kind(&mut pf.data, false, kind).unwrap();
        let json1 = crate::save_project(&pf).unwrap();
        let parsed = crate::load_project(&json1).unwrap();
        assert_eq!(
            parsed.data.relief, pf.data.relief,
            "{kind:?} relief round-trip mismatch"
        );
        let json2 = crate::save_project(&parsed).unwrap();
        let v1: serde_json::Value = serde_json::from_str(&json1).unwrap();
        let v2: serde_json::Value = serde_json::from_str(&json2).unwrap();
        assert_eq!(
            v1["data"]["relief"], v2["data"]["relief"],
            "{kind:?} relief JSON changed on round-trip"
        );
        if let Some(rel) = &pf.data.relief {
            // JSON stores hm as a plain string (identical to String before Arc<str>), and clones share the buffer.
            assert_eq!(v1["data"]["relief"]["hm"].as_str(), Some(&*rel.hm));
            let cloned = pf.data.clone();
            assert!(std::sync::Arc::ptr_eq(
                &rel.hm,
                &cloned.relief.as_ref().unwrap().hm
            ));
        }
    }
}

#[test]
fn diamond_sign_keeps_linked_offsets_tile_and_circular_plug_editable() {
    use crate::document::edit::{Change, ListEdit};
    use crate::ids::ObjectId;
    use crate::shapes::linked::{self, Feature};

    let mut file = shapes::blank_project();
    fill_kind(&mut file.data, false, Kind::DiamondSign).unwrap();
    let saved = crate::save_project(&file).unwrap();
    let mut doc =
        crate::document::Document::new(crate::load_project(&saved).unwrap(), String::new());

    fn bounds(d: &ProjectData, id: ObjectId) -> [f64; 4] {
        shapes::bbox(d.loops.iter().find(|l| l.id == id).unwrap()).unwrap()
    }

    fn close(actual: [f64; 4], expected: [f64; 4]) {
        for (a, e) in actual.into_iter().zip(expected) {
            assert!((a - e).abs() < 0.02, "{actual:?} != {expected:?}");
        }
    }

    let d = doc.data();
    let outline = d
        .loops
        .iter()
        .find(|l| l.uses_operation(d.ops[4].id))
        .unwrap()
        .id;
    close(bounds(d, outline), [23.0, 20.0, 227.0, 140.0]);
    let (tile_group, tile) = d
        .groups
        .iter()
        .find_map(|g| match &g.linked {
            Some(Feature::Tile { fill }) => Some((g.id, fill.clone())),
            _ => None,
        })
        .unwrap();
    close(bounds(d, tile.boundary), [29.0, 26.0, 221.0, 134.0]);
    close(bounds(d, tile.keep_outs[0]), [80.0, 35.0, 170.0, 125.0]);
    let (plug_group, medallion) = d
        .groups
        .iter()
        .find_map(|g| match &g.linked {
            Some(Feature::InlayPlug { sources, .. }) => Some((g.id, sources[0])),
            _ => None,
        })
        .unwrap();
    close(bounds(d, medallion), [86.0, 41.0, 164.0, 119.0]);
    assert!(shapes::is_circle(
        d.loops.iter().find(|l| l.id == medallion).unwrap()
    ));
    let plug_bounds = |d: &ProjectData| {
        shapes::bbox_many(d.loops.iter().filter(|l| l.grp == Some(plug_group))).unwrap()
    };
    // in the middle of their own sheet
    let on = [d.sheets[0].x + 57.0, d.sheets[0].y + 51.0];
    let about = |r: f64| [on[0] - r, on[1] - r, on[0] + r, on[1] + r];
    close(plug_bounds(d), about(39.0));
    let original_tile = tile.resolve(d).unwrap();

    let mut source = d.loops.iter().find(|l| l.id == medallion).unwrap().clone();
    shapes::scale_about(&mut source, 125.0, 80.0, 40.0 / 39.0, 40.0 / 39.0);
    doc.apply(
        None,
        vec![Change::Shape(ListEdit::Replace {
            id: medallion,
            value: source,
        })],
    )
    .unwrap();
    let d = doc.data();
    close(bounds(d, tile.keep_outs[0]), [79.0, 34.0, 171.0, 126.0]);
    close(plug_bounds(d), about(40.0));
    assert_ne!(tile.resolve(d).unwrap(), original_tile);
    assert!(d
        .loops
        .iter()
        .filter(|l| l.grp == Some(tile_group))
        .all(|l| l.uses_operation(d.ops[1].id)));
    assert!(d
        .loops
        .iter()
        .filter(|l| l.grp == Some(plug_group))
        .all(|l| l.uses_operation(d.ops[3].id)));
    linked::check_cutting(d).unwrap();
}

/// The column fits every machine, its grooves all come in at the capital whichever way they are drawn, and its program is clean.
#[test]
fn the_fluted_column_fits_every_machine_and_comes_in_at_the_capital() {
    use crate::flute::Profile;
    for (x, y, z, inch) in [
        (180.0, 100.0, 45.0, false),
        (300.0, 200.0, 60.0, false),
        (800.0, 1200.0, 150.0, false),
        (300.0, 200.0, 60.0, true),
        (400.0, 400.0, 80.0, true),
    ] {
        let mut d = project(x, y, z, inch);
        d.tools.retain(|t| t.shape != "ball");
        fill_kind(&mut d, inch, Kind::FlutedColumn).unwrap();
        assert!(
            d.notes.contains("were added to this project"),
            "the starter ball nose"
        );
        assert!(d.stock.w <= x && d.stock.h <= y && d.stock.t <= z * 0.4 + 1e-9);
        let b = shapes::bbox_many(d.loops.iter()).unwrap();
        assert!(b[0] > 0.0 && b[1] > 0.0 && b[2] < d.stock.w && b[3] < d.stock.h);
        let kinds: Vec<_> = d.ops.iter().map(|o| o.p.kind).collect();
        assert_eq!(kinds, [OpKind::Flute, OpKind::Flute, OpKind::Outside]);
        let f = d.ops[0].p.flute.clone().unwrap();
        let Profile::Taper { inl, out, .. } = f.profile else {
            panic!("a taper");
        };
        assert!(inl > out);
        let grooves: Vec<_> = d
            .loops
            .iter()
            .filter(|l| l.uses_operation(d.ops[0].id))
            .collect();
        assert!(grooves.len() >= 3 && grooves.len() % 2 == 1);
        assert_eq!(f.flip.len(), grooves.len() / 2, "every second one");

        let units = if inch { Units::Imperial } else { Units::Metric };
        let o = generate(&d, units).unwrap_or_else(|e| panic!("{x}x{y}x{z}: {e}"));
        assert!(
            !o.notes.iter().any(|n| n.starts_with('⚠')),
            "{x}x{y}x{z}: {:?}",
            o.notes
        );
        let found = crate::checks::run(&d, &o);
        assert!(found.is_empty(), "{x}x{y}x{z}: {found:?}");
        // the text, read back: along every groove the full depth begins far from the capital and close to the base
        let text = crate::replay::replay(&o.lines, &d);
        for l in &grooves {
            let row = l.pts[1] as f64 / shapes::S;
            let (x0, x1) = {
                let (a, b) = (l.pts[0] as f64 / shapes::S, l.pts[2] as f64 / shapes::S);
                (a.min(b), a.max(b))
            };
            let deep: Vec<f64> = text
                .moves
                .iter()
                .filter(|m| m.op == 0 && m.cut)
                .flat_map(|m| [m.from, m.to])
                .filter(|p| (p[1] - row).abs() < 0.01 && p[2] < -d.ops[0].p.depth + 0.01)
                .map(|p| p[0])
                .collect();
            let from = deep.iter().copied().fold(f64::MAX, f64::min) - x0;
            let to = x1 - deep.iter().copied().fold(f64::MIN, f64::max);
            // a smooth slope is within 0.01 mm of its depth a little before it ends
            assert!(
                from < out + 0.01 && from > out * 0.8 && to < inl + 0.01 && to > inl * 0.8,
                "{x}x{y} at {row}: {from} from the base and {to} from the capital, for {out} and {inl}"
            );
        }
    }
}

/// "Made to fit your machine" holds or the sample is refused: never a stock the machine does not take, or a column cut loose.
#[test]
fn the_fluted_column_is_refused_on_a_machine_without_room() {
    for (x, y, z) in [
        (40.0, 200.0, 60.0),
        (300.0, 40.0, 60.0),
        (300.0, 200.0, 5.0),
    ] {
        for inch in [false, true] {
            let mut d = project(x, y, z, inch);
            let e = fill_kind(&mut d, inch, Kind::FlutedColumn).unwrap_err();
            assert!(e.contains("too small"), "{x}x{y}x{z}: {e}");
        }
    }
    // a small one has room for a small column
    let mut d = project(100.0, 80.0, 10.0, false);
    fill_kind(&mut d, false, Kind::FlutedColumn).unwrap();
    assert!(d.stock.w <= 100.0 && d.stock.h <= 80.0 && d.stock.t <= 4.0);
    let o = generate(&d, Units::Metric).unwrap();
    let found = crate::checks::run(&d, &o);
    assert!(found.is_empty(), "{found:?}");
}

/// Every sample has Z0 on the bed, and so have the sheets its plugs are cut from: its notes send nobody to the top of the stock.
#[test]
fn the_notes_put_z0_where_the_program_has_it() {
    use crate::modes::ZZero;
    for kind in [
        Kind::NamePlate,
        Kind::Box,
        Kind::Relief,
        Kind::ShapedRelief,
        Kind::Oval,
        Kind::DiamondSign,
        Kind::FlutedColumn,
        Kind::TwoSheets,
    ] {
        let mut d = project(400.0, 400.0, 80.0, false);
        fill_kind(&mut d, false, kind).unwrap();
        let mut sheets = crate::sheets::all(&d).into_iter();
        assert!(
            sheets.all(|s| ZZero::of(&s.stock.zm) == ZZero::Height),
            "{kind:?}"
        );
        assert!(
            d.notes.contains("on the bed under"),
            "{kind:?}: {}",
            d.notes
        );
        assert!(
            !d.notes.contains("on the top of") && !d.notes.contains("on top of each"),
            "{kind:?}"
        );
        assert!(d.notes.contains("thickness"), "{kind:?}");
    }
}

/// The box and its lid fit every machine, each on a sheet of its own thickness, one operation cuts through both, and both programs are
/// clean.
#[test]
fn the_box_on_two_sheets_fits_every_machine() {
    for (x, y, z, inch) in [
        (180.0, 100.0, 45.0, false),
        (300.0, 200.0, 60.0, false),
        (800.0, 1200.0, 150.0, false),
        (300.0, 200.0, 60.0, true),
        (400.0, 400.0, 80.0, true),
    ] {
        let mut d = project(x, y, z, inch);
        fill_kind(&mut d, inch, Kind::TwoSheets).unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        crate::sheets::check(&d.stock, &d.sheets).unwrap();
        let sheets = crate::sheets::all(&d);
        assert_eq!(sheets.len(), 2);
        assert!(sheets[1].stock.t < sheets[0].stock.t);
        assert!(sheets.iter().all(|s| s.stock.w <= x && s.stock.h <= y));
        assert!(crate::sheets::waiting(&d).is_empty());
        let cuts = crate::sheets::Cuts::new(&d);
        assert_eq!((cuts.sheets(0), cuts.sheets(1)), (&[1][..], &[0, 1][..]));
        let units = if inch { Units::Imperial } else { Units::Metric };
        let made = crate::sheets::generate(&d, units).unwrap_or_else(|e| panic!("{x}x{y}: {e}"));
        assert_eq!(made.len(), 2);
        for (job, on) in crate::sheets::jobs(&d).iter().zip(&made) {
            let found = crate::checks::run(&job.data, &on.out);
            assert!(
                found.is_empty(),
                "{x}x{y} sheet {}: {found:?}",
                job.index + 1
            );
        }
    }
}
