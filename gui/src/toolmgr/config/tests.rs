/// A folder left behind by an earlier test process that had the same process id (ids come back) is not this test's: its
/// saved settings must not reach the new run.
#[test]
fn a_folder_left_by_an_earlier_process_with_the_same_id_is_not_reused() {
    let name = "config_dir_tests_left_behind";
    let old = std::env::temp_dir()
        .join(format!("patiocnc-gui-test-{}", std::process::id()))
        .join(name);
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("settings.json"), "{\"op_advanced\": true}").unwrap();
    let mine = std::thread::Builder::new()
        .name(name.into())
        .spawn(super::config_dir)
        .unwrap()
        .join()
        .unwrap()
        .expect("a folder");
    let _ = std::fs::remove_dir_all(&old);
    assert_ne!(mine, old);
    assert!(!mine.join("settings.json").exists(), "{mine:?}");
}

/// Two tests running side by side in one process (as `cargo test` runs them) never share a config folder, and one test
/// keeps its folder: a folder per process let one test's saved machines and settings leak into another's `App::new`.
#[test]
fn each_test_thread_has_its_own_config_folder() {
    let here = super::config_dir().expect("a folder");
    assert_eq!(
        super::config_dir(),
        Some(here.clone()),
        "stable within a test"
    );
    let other = std::thread::Builder::new()
        .name("some::other::test".into())
        .spawn(super::config_dir)
        .unwrap()
        .join()
        .unwrap()
        .expect("a folder");
    assert_ne!(here, other);
    assert_eq!(
        here.parent(),
        other.parent(),
        "both under this process's folder"
    );
    assert!(other.ends_with("some__other__test"));
}
