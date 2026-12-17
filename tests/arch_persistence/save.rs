//! The save adapter in core (slice 8.5 of the [persistence plan](../../docs/plans/persistence.md)): `persistence::save_to` writes
//! what the app wrote before it moved here, `save_project(&project_for_save(p, stem))`, byte for byte: the name from the file's
//! stem and only the tools an operation uses (`tool`, `tool2`, `rest`; #100, G6).
use super::project_files;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::Operation;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::persistence::{save_to, to_wire};
use patiocnc_core::{load_project, project_for_save, save_project, shapes};
use std::path::PathBuf;

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patio-arch-save-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn save_to_writes_the_bytes_the_app_wrote() {
    let dir = temp("bytes");
    for p in project_files() {
        let f = load_project(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let path = dir.join("Sign for Anna.patio");
        save_to(&path, &f).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        let before = save_project(&project_for_save(&f, "Sign for Anna")).unwrap();
        assert_eq!(written, before, "{}", p.display());
        assert_eq!(to_wire(&f, "Sign for Anna").unwrap(), before);
        let back = load_project(&written).unwrap();
        assert_eq!(back.name, "Sign for Anna");
        assert!(back.data.tools.len() <= f.data.tools.len());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_wire_keeps_every_tool_an_operation_uses_and_drops_the_rest() {
    let mut f = shapes::blank_project();
    f.data.tools = patiocnc_core::setup::starter_tools(Default::default());
    let all = f.data.tools.len();
    let ids: Vec<String> = f.data.tools.iter().map(|t| t.id.clone()).collect();
    let mut v = shapes::default_op_params(&ids[0]);
    v.kind = OpKind::VCarve;
    v.tool2 = Some(ids[1].clone());
    let mut p = shapes::default_op_params(&ids[2]);
    p.kind = OpKind::Pocket;
    p.rest = Some(ids[3].clone());
    for (n, params) in [(1, v), (2, p)] {
        f.data.ops.push(Operation {
            id: OperationId::from_wire(n).unwrap(),
            name: String::new(),
            p: params,
        });
    }
    f.data.oid = 2;
    let back = load_project(&to_wire(&f, "tools").unwrap()).unwrap();
    let mut kept: Vec<&str> = back.data.tools.iter().map(|t| t.id.as_str()).collect();
    kept.sort_unstable();
    let mut want: Vec<&str> = ids[..4].iter().map(String::as_str).collect();
    want.sort_unstable();
    assert_eq!(kept, want);
    assert!(all > 4, "the starter set has tools no operation uses");
}

#[test]
fn a_save_that_cannot_be_written_says_why_and_writes_nothing() {
    let dir = temp("fail");
    let path = dir.join("missing-folder").join("p.patio");
    let e = save_to(&path, &shapes::blank_project()).unwrap_err();
    assert!(!e.is_empty());
    assert!(!path.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
