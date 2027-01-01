use super::*;
use crate::shapes::{add_operation, blank_project, new_rect};
use serde_json::Value as Json;

/// A drawing with rectangles at these corners, each `10 x 10`.
fn rects(at: &[[f64; 2]]) -> ProjectData {
    let mut d = blank_project().data;
    for p in at {
        d.loops
            .push(new_rect(*p, [p[0] + 10.0, p[1] + 10.0], 0.0, None));
    }
    crate::ids::normalize(&mut d);
    d
}

fn assign(d: &mut ProjectData, shape: usize, kind: OpKind) {
    let sel = [d.loops[shape].id].into_iter().collect();
    add_operation(d, &sel, kind);
    assert!(d.loops[shape].uses_operation(d.ops[d.ops.len() - 1].id));
}

fn keys(p: &Problem) -> Vec<String> {
    let Json::Object(m) = serde_json::to_value(p).unwrap() else {
        panic!("an object")
    };
    m.keys().cloned().collect()
}

/// A consumer reads every problem the same way, whoever found it.
#[test]
fn every_problem_has_the_fields_of_a_note() {
    let d = rects(&[]);
    let cut = expand::for_cutting(&d);
    let note = Note::warning("text").code(NoteCode::OutsideStock);
    let note = Problem::note(Stage::Generate, None, note, &cut);
    let other = Problem::other(Stage::Load, NoteLevel::Warning, "project.x", "text");
    assert_eq!(keys(&note), keys(&other));
    assert_eq!((note.level(), other.level()), ("warning", "warning"));
}

/// Published codes: a line here is only ever added.
#[test]
fn finding_codes_are_pinned() {
    for (kind, code) in [
        (Kind::TooDeep, "check.too-deep"),
        (Kind::Spoilboard, "check.spoilboard"),
        (Kind::OutOfArea, "check.out-of-area"),
        (Kind::ZTravel, "check.z-travel"),
        (Kind::RapidCut, "check.rapid-cut"),
        (Kind::Shank, "check.shank"),
        (Kind::Clamp, "check.clamp"),
        (Kind::Holder, "check.holder"),
        (Kind::HolderStock, "check.holder-stock"),
        (Kind::TooSmall, "check.too-small"),
        (Kind::Overcut, "check.overcut"),
        (Kind::Setting, "check.setting"),
        (Kind::SafeHeight, "check.setting"),
        (Kind::CutLoose, "check.cut-loose"),
        (Kind::ChamferOrder, "check.chamfer-order"),
        (Kind::ChamferReach, "check.chamfer-reach"),
        (Kind::TooClose, "check.too-close"),
        (Kind::TabCut, "check.tab-cut"),
        (Kind::ZeroMismatch, "check.zero-mismatch"),
        (Kind::PlugReach, "check.plug-reach"),
        (Kind::PlugMismatch, "check.plug-mismatch"),
        (Kind::OutsideStock, "check.outside-stock"),
        (Kind::BesideSheets, "check.beside-sheets"),
        (Kind::OnTwoSheets, "check.on-two-sheets"),
        (Kind::StockExceedsMachine, "check.stock-exceeds-machine"),
        (Kind::NoOperation, "check.no-operation"),
        (Kind::OpenContour, "check.open-contour"),
        (Kind::EmptyOperation, "check.empty-operation"),
        (Kind::AllSkipped, "check.all-skipped"),
        (Kind::DeeperThanStock, "check.deeper-than-stock"),
        (Kind::ToolLoad, "check.tool-load"),
        (Kind::ToolNotUsed, "check.tool-not-used"),
        (Kind::TabsLeftOut, "check.tabs-left-out"),
        (Kind::NotCut, "check.not-cut"),
        (Kind::NotAsDrawn, "check.not-as-drawn"),
        (Kind::ToolNumbers, "check.tool-numbers"),
        (Kind::Post, "check.post"),
    ] {
        assert_eq!(finding_code(kind), code);
    }
}

/// The findings that count shapes name the same ones the check counted.
#[test]
fn drawing_findings_name_their_shapes() {
    let mut d = rects(&[[10.0, 10.0], [40.0, 10.0], [-5.0, 40.0], [70.0, 10.0]]);
    assign(&mut d, 0, OpKind::Pocket);
    d.loops[1].c = 0;
    let op = d.ops[0].id;
    d.loops[1].add_operation(op);
    let cut = expand::for_cutting(&d);
    let found: Vec<Problem> = checks::drawing(&d)
        .into_iter()
        .map(|f| Problem::finding(Stage::Drawing, None, f, &d, &cut))
        .collect();
    let of = |code: &str| {
        let p = found.iter().find(|p| p.code() == code).unwrap();
        let Diagnostic::Other(o) = &p.diagnostic else {
            panic!("a finding")
        };
        assert_eq!(o.shapes.len(), p.count, "{code}");
        assert!(o.at.is_some(), "{code}");
        o.shapes.clone()
    };
    let id = |i: usize| d.loops[i].id;
    assert_eq!(of("check.outside-stock"), [id(2)]);
    assert_eq!(of("check.no-operation"), [id(2), id(3)]);
    assert_eq!(of("check.open-contour"), [id(1)]);
}

/// The levels are the app's: a shape or an operation that cuts nothing is information, a clamp in the way an error.
#[test]
fn findings_have_the_level_the_app_signs_them_with() {
    let d = rects(&[]);
    let cut = expand::for_cutting(&d);
    for (kind, level) in [
        (Kind::NoOperation, "info"),
        (Kind::EmptyOperation, "info"),
        (Kind::OutsideStock, "warning"),
        (Kind::BesideSheets, "warning"),
        (Kind::TooDeep, "warning"),
        (Kind::Clamp, "error"),
        (Kind::Holder, "error"),
    ] {
        let f = Finding {
            sheet: None,
            remedy: None,
            kind,
            op: None,
            mv: None,
            at: [0.0; 3],
            count: 1,
            clamps: vec![],
            msg: String::new(),
        };
        let p = Problem::finding(Stage::Drawing, None, f, &d, &cut);
        assert_eq!(p.level(), level, "{kind:?}");
    }
}

/// The copies of a live array are the shape that was drawn.
#[test]
fn array_copies_are_reported_as_their_original() {
    let mut d = rects(&[[10.0, 10.0]]);
    d.loops[0].arr = Some(1);
    d.arrays.push(crate::model::GridArray {
        id: 1,
        ..Default::default()
    });
    let cut = expand::for_cutting(&d);
    let f = checks::drawing(&d)
        .into_iter()
        .find(|f| f.kind == Kind::NoOperation)
        .unwrap();
    assert_eq!(f.count, 3);
    let p = Problem::finding(Stage::Drawing, None, f, &d, &cut);
    let Diagnostic::Other(o) = &p.diagnostic else {
        panic!("a finding")
    };
    assert_eq!(o.shapes, [d.loops[0].id]);
}

/// Every operation that cannot be cut is named, where a generation stops at the first; one without shapes is not refused.
#[test]
fn setup_names_every_operation_without_a_tool() {
    let mut d = rects(&[[10.0, 10.0], [40.0, 10.0], [70.0, 10.0]]);
    for i in 0..3 {
        assign(&mut d, i, OpKind::Pocket);
        d.ops[i].p.tool = "gone".into();
    }
    d.loops[2].set_operation(None);
    let cut = expand::for_cutting(&d);
    let got: Vec<_> = setup_problems(&d, &cut)
        .iter()
        .map(|p| (p.code().to_string(), p.op(), p.level()))
        .collect();
    let no_tool = |op| ("operation.no-tool".to_string(), Some(op), "error");
    assert_eq!(got, [no_tool(1), no_tool(2)]);
}

/// Checks that stop with an error are an error in the report, with what nobody looked at: a script must not take the job for a good one.
#[test]
fn a_fault_in_the_checks_is_an_error_in_the_report() {
    let mut project = blank_project();
    project.data = crate::checks::job::tests::job();
    let file = std::env::temp_dir().join(format!("patio-inspect-{}.json", std::process::id()));
    std::fs::write(&file, crate::save_project(&project).unwrap()).unwrap();
    let req = Request {
        command: Command::Validate,
        file: file.to_str().unwrap(),
        machine: None,
        units: Units::Metric,
    };
    let unchecked = |of: Option<Of>| {
        crate::checks::job::FAULT.set(of);
        let report = run(&req);
        crate::checks::job::FAULT.set(None);
        let programs = report.programs.as_ref().expect("the programs are made");
        let sheets: Vec<_> = programs.iter().map(|p| p.sheet).collect();
        let said = report.problems.iter();
        let said = said.filter(|p| p.code() == "check.unchecked");
        let said: Vec<_> = said.map(|p| (p.stage, p.sheet, p.level())).collect();
        (said, sheets, report.exit_code())
    };
    let (said, sheets, _) = unchecked(None);
    assert_eq!(said, []);
    assert!(sheets.len() > 1 && sheets[1] == 2, "{sheets:?}");
    let (said, _, code) = unchecked(Some(Of::Drawing));
    assert_eq!(said, [(Stage::Drawing, None, "error")]);
    assert_eq!(code, 3);
    let (said, _, code) = unchecked(Some(Of::Programs));
    let each: Vec<_> = sheets
        .iter()
        .map(|p| (Stage::Toolpath, Some(*p), "error"))
        .collect();
    assert_eq!((said, code), (each, 3));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn group_numbers_are_local_to_each_part() {
    let mut d = rects(&[[1.0, 1.0]]);
    let group = |name: &str| crate::model::ShapeGroup {
        id: 7,
        name: name.into(),
        locked: false,
        text: None,
        linked: None,
        generated: None,
    };
    d.groups.push(group("Drawing"));
    d.loops[0].grp = Some(7);
    d.parts.push(crate::model::PartDef {
        groups: vec![group("Imported logo")],
        loops: std::mem::take(&mut d.loops),
        ..Default::default()
    });
    let report = serde_json::to_value(describe("test", 5, &d)).unwrap();
    let part = &report["parts"][0];
    assert_eq!(report["groups"][0]["name"], "Drawing");
    assert_eq!(part["groups"][0]["name"], "Imported logo");
    assert_eq!(part["groups"][0]["id"], part["shapes"][0]["group"]);
}
