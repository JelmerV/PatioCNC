//! The compile-time half of the independence rule (`docs/architecture/cam.md`): `patio-verify`, the crate the readers of the final
//! G-code live in, depends on nothing (not on `patiocnc-core`, not on any external crate, not even for its tests or a build script),
//! and `patiocnc-core` depends on it by path. The source half is `tests/independence.rs`.
//!
//! It reads `cargo metadata --no-deps`: only this workspace's manifests, no resolve, so it needs no download and gives the same answer
//! offline, on a fresh `CARGO_HOME`, as in CI. With no dependency allowed at all, the direct ones are the whole closure.
fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every way the workspace in `json` (`cargo metadata --format-version 1 --no-deps`) breaks the boundary; empty when it holds.
fn boundary_problems(json: &str) -> Vec<String> {
    let meta: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => return vec![format!("invalid cargo metadata JSON: {e}")],
    };
    let members: Vec<&str> = meta["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .collect();
    let package = |name: &str| {
        meta["packages"].as_array().into_iter().flatten().find(|p| {
            p["name"].as_str() == Some(name)
                && p["id"].as_str().is_some_and(|id| members.contains(&id))
        })
    };
    let (Some(verify), Some(core)) = (package("patio-verify"), package("patiocnc-core")) else {
        return vec!["`patio-verify` and `patiocnc-core` must both be workspace members".into()];
    };
    let mut problems = Vec::new();
    // Read fail-closed: a field that is not there must not pass as "no dependencies" or "no build script".
    for field in ["dependencies", "targets"] {
        if !verify[field].is_array() {
            problems.push(format!(
                "patio-verify has no `{field}` list in cargo metadata"
            ));
        }
    }
    for dep in verify["dependencies"].as_array().into_iter().flatten() {
        let name = dep["name"].as_str().unwrap_or("?");
        let kind = dep["kind"].as_str().unwrap_or("normal");
        let mut what = format!("patio-verify has a {kind} dependency on `{name}`");
        if let Some(rename) = dep["rename"].as_str() {
            what += &format!(" (renamed `{rename}`)");
        }
        if let Some(target) = dep["target"].as_str() {
            what += &format!(" (for `{target}`)");
        }
        problems.push(what + ": it must have none");
    }
    for target in verify["targets"].as_array().into_iter().flatten() {
        let kinds = target["kind"].as_array().into_iter().flatten();
        if kinds
            .filter_map(|k| k.as_str())
            .any(|k| k == "custom-build")
        {
            problems.push(
                "patio-verify has a build script: it could copy core's sources into the crate"
                    .into(),
            );
        }
    }
    let by_path = core["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|d| {
            d["name"].as_str() == Some("patio-verify")
                && d["kind"].is_null()
                && d["path"].as_str().is_some()
        });
    if !by_path {
        problems.push("patiocnc-core does not depend on patio-verify by path".into());
    }
    problems
}

#[test]
fn patio_verify_depends_on_nothing_and_core_depends_on_it() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(root())
        .output()
        .expect("cargo runs");
    assert!(
        out.status.success(),
        "`cargo metadata` failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let problems = boundary_problems(&String::from_utf8_lossy(&out.stdout));
    assert!(
        problems.is_empty(),
        "the patio-verify dependency boundary (docs/architecture/cam.md):\n{}",
        problems.join("\n")
    );
}

/// `--no-deps` output with `patio-verify`'s dependencies and targets as given and core's dependency on it as given.
fn workspace(verify_deps: &str, verify_targets: &str, core_deps: &str) -> String {
    format!(
        r#"{{
          "workspace_members": ["pv-id", "core-id"],
          "resolve": null,
          "packages": [
            {{"id": "pv-id", "name": "patio-verify", "dependencies": [{verify_deps}],
              "targets": [{{"kind": ["lib"], "name": "patio_verify"}}{verify_targets}]}},
            {{"id": "core-id", "name": "patiocnc-core", "dependencies": [{core_deps}], "targets": []}}
          ]
        }}"#
    )
}

const CORE_OK: &str = r#"{"name": "patio-verify", "kind": null, "path": "/w/crates/patio-verify", "rename": null, "target": null}"#;

#[test]
fn the_boundary_check_names_every_way_to_break_it() {
    assert_eq!(
        boundary_problems(&workspace("", "", CORE_OK)),
        Vec::<String>::new()
    );
    let one = |deps: &str, targets: &str, core: &str| {
        let p = boundary_problems(&workspace(deps, targets, core));
        assert_eq!(p.len(), 1, "{p:?}");
        p[0].clone()
    };
    for (dep, want) in [
        (
            r#"{"name": "patiocnc-core", "kind": null, "path": "/w"}"#,
            "patio-verify has a normal dependency on `patiocnc-core`: it must have none",
        ),
        (
            r#"{"name": "patiocnc-core", "kind": "dev", "path": "/w"}"#,
            "patio-verify has a dev dependency on `patiocnc-core`: it must have none",
        ),
        (
            r#"{"name": "rhai", "kind": "build"}"#,
            "patio-verify has a build dependency on `rhai`: it must have none",
        ),
        (
            r#"{"name": "patiocnc-core", "kind": null, "rename": "helpers", "path": "/w"}"#,
            "patio-verify has a normal dependency on `patiocnc-core` (renamed `helpers`): it must have none",
        ),
        (
            r#"{"name": "i_overlay", "kind": null, "target": "cfg(windows)"}"#,
            "patio-verify has a normal dependency on `i_overlay` (for `cfg(windows)`): it must have none",
        ),
        (
            r#"{"name": "libm", "kind": null}"#,
            "patio-verify has a normal dependency on `libm`: it must have none",
        ),
    ] {
        assert_eq!(one(dep, "", CORE_OK), want);
    }
    assert_eq!(
        one(
            "",
            r#", {"kind": ["custom-build"], "name": "build-script-build"}"#,
            CORE_OK
        ),
        "patio-verify has a build script: it could copy core's sources into the crate"
    );
    for core in [
        "",
        r#"{"name": "patio-verify", "kind": null, "path": null}"#,
        r#"{"name": "patio-verify", "kind": "dev", "path": "/w/crates/patio-verify"}"#,
    ] {
        assert_eq!(
            one("", "", core),
            "patiocnc-core does not depend on patio-verify by path"
        );
    }
    let missing = r#"{"workspace_members": ["core-id"], "resolve": null,
        "packages": [{"id": "core-id", "name": "patiocnc-core", "dependencies": [], "targets": []}]}"#;
    assert_eq!(
        boundary_problems(missing),
        ["`patio-verify` and `patiocnc-core` must both be workspace members"]
    );
    let bare = r#"{"workspace_members": ["pv-id", "core-id"], "resolve": null, "packages": [
        {"id": "pv-id", "name": "patio-verify"},
        {"id": "core-id", "name": "patiocnc-core", "targets": [],
         "dependencies": [{"name": "patio-verify", "kind": null, "path": "/w/crates/patio-verify"}]}]}"#;
    assert_eq!(
        boundary_problems(bare),
        [
            "patio-verify has no `dependencies` list in cargo metadata",
            "patio-verify has no `targets` list in cargo metadata"
        ]
    );
    assert_eq!(
        boundary_problems("{not json").len(),
        1,
        "malformed metadata is a problem, not a pass"
    );
}
