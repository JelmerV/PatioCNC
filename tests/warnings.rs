//! The warnings of a job are the same wherever they are said: `patio-gcode` and the setup sheet say those of `checks::job`, which
//! the workspace lists.
use patiocnc_core::checks::{job, Kind};
use patiocnc_core::model::Clamp;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::setupsheet::{html, SheetInfo};
use patiocnc_core::{load_project, parts, pieces, save_project, shapes, Units};
use std::process::Command;

/// Two operations with a clamp in the way, one of them far into the table; a V-carved inlay whose plug is cut from a thin piece of
/// its own; an open shape on an operation that needs closed ones; and a group that is not cut.
fn project() -> patiocnc_core::model::ProjectFile {
    let load = |text| load_project(text).unwrap();
    let mut f = load(include_str!("data/two_ops_toolchange.project.json"));
    let with_vbit = load(include_str!("data/hardware_m0_aircut.project.json"));
    let d = &mut f.data;
    for t in with_vbit.data.tools {
        if !d.tools.iter().any(|x| x.id == t.id) {
            d.tools.push(t);
        }
    }
    d.loops.push(shapes::new_circle([60., 60.], 8., None));
    patiocnc_core::ids::normalize(d);
    let round = d.loops.last().unwrap().id;
    shapes::add_inlay(d, &[round].into_iter().collect());
    let n = d.ops.len();
    let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
    let mut piece = pieces::default_piece(&d.stock);
    piece.t = 1.;
    shapes::put_plug_on_piece(d, pocket, plug, Some(piece));
    d.ops[0].p.depth = d.stock.t + 2.;
    d.ops[1].p.kind = OpKind::Pocket;
    let open = shapes::new_poly(&[[5., 5.], [15., 9.]], false, Some(d.ops[1].id));
    d.loops.push(open.unwrap());
    let spare = shapes::new_rect([80., 80.], [90., 90.], 0., Some(d.ops[0].id));
    d.loops.push(spare);
    patiocnc_core::ids::normalize(d);
    let spare = d.loops.last().unwrap().id;
    parts::make_part(d, &[spare].into_iter().collect(), "Spare <1>").unwrap();
    d.instances.iter_mut().for_each(|i| i.skip = true);
    d.clamps.push(Clamp {
        x: 0.,
        y: 0.,
        w: 60.,
        h: 60.,
        height: 40.,
    });
    f
}

#[test]
fn the_command_line_and_the_setup_sheet_say_every_warning_of_the_job() {
    let dir = std::env::temp_dir().join(format!("patio-warnings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("job.json");
    std::fs::write(&path, save_project(&project()).unwrap()).unwrap();
    let f = load_project(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for units in [Units::Metric, Units::Imperial] {
        let made = pieces::generate_parts(&f.data, units).unwrap();
        let all = job::warnings(&f.data, &made);
        let kinds = [
            Kind::Clamp,
            Kind::Spoilboard,
            Kind::OpenContour,
            Kind::AllSkipped,
        ];
        for k in kinds {
            assert!(all.iter().any(|(_, f)| f.kind == k), "{k:?}: {all:#?}");
        }
        assert!(all.iter().any(|(part, _)| *part == 1), "{all:#?}");
        let said: Vec<String> = (all.iter())
            .map(|(part, f)| job::sentence(&made, *part, f, units, &[]))
            .collect();
        assert!(said
            .iter()
            .any(|s| s.starts_with("Plug piece (operation 4): ")));

        // in the job's own unit
        let mm = said.iter().any(|s| s.contains(" mm"));
        assert_eq!(mm, units == Units::Metric, "{said:#?}");

        let out = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
            .arg(&path)
            .args((units == Units::Imperial).then_some("--imperial"))
            .arg("-o")
            .arg(dir.join("out.nc"))
            .env("PATIOCNC_CONFIG_DIR", &dir)
            .output()
            .unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        let warned = err.lines().filter_map(|l| l.strip_prefix("warning: "));
        assert_eq!(warned.collect::<Vec<_>>(), said);
        // and none of them again as news
        let news = err.lines().filter_map(|l| l.strip_prefix("note: "));
        for n in news {
            assert!(!said.iter().any(|s| s.ends_with(n)), "{n}");
        }

        let version = String::new();
        let page = html(&f.data, &made, units, &SheetInfo { version }, "job");
        for s in &said {
            let s = s.replace('<', "&lt;").replace('>', "&gt;");
            assert!(
                page.contains(&format!("<li class=\"warn\">{s}</li>")),
                "{s}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
