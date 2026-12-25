//! The machines and machine files that the audit and other window tests open.
use super::*;

/// The TX-35 of `examples/machines/tx35` in the app's machine list (read from its folder, kept in memory only: these apps never write
/// the machine folders the other tests of this process share), selected in the machine manager. Returns its id.
pub fn with_tx35(a: &mut App) -> String {
    a.libs.mach_store = patiocnc_core::machines::Store::none();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/machines/tx35");
    let (m, _) = patiocnc_core::machines::read_folder(&dir, "machines/tx35").unwrap();
    let id = m.id.clone();
    if a.libs.machines.get(&id).is_none() {
        a.libs.machines.list.push(m);
    }
    a.libs.mach_sel = id.clone();
    id
}

/// The TX-35 comparison project open, its toolpath made, with the TX-35 in the list.
pub fn tx35_project(a: &mut App) {
    with_tx35(a);
    a.open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/data/tx35_two_tools.project.json"
    ));
    let _ = crate::fuzz::settle(a);
}

/// A machine whose own post does not load, selected.
pub fn with_broken_post(a: &mut App) {
    with_tx35(a);
    let mut m = a.libs.machines.get("tx35").unwrap().clone();
    m.id = "broken".into();
    m.name = "Broken post".into();
    m.post_package = Some(patiocnc_core::model::PostPackage::new(
        "machines/broken",
        [(
            "post.toml".to_string(),
            "[post]\nformat_version = 1\nname = \"B\"\n[caps]\narcs = \"spiral\"\n".to_string(),
        )]
        .into(),
    ));
    a.libs.machines.list.push(m);
    a.libs.mach_sel = "broken".into();
}

/// The TX-35's own `.patiomachine`, written to the temp folder.
pub fn tx35_file() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "patiocnc-audit-tx35-{}.patiomachine",
        std::process::id()
    ));
    std::fs::write(
        &p,
        patiocnc_core::machines::export_folder(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/machines/tx35"),
        )
        .unwrap(),
    )
    .unwrap();
    p
}
