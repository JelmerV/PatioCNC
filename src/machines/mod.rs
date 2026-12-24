//! Machine library: named machines (rapid rate, time correction, work area, the post that writes their G-code and its property
//! values). A project stores a copy of the machine it was made for.
//!
//! Each machine is a folder, `<config dir>/machines/<folder>/`, holding `machine.json` (a [`Machine`]) and, when the machine has its
//! own post, the post package (`post.toml` and optional `post.rhai`). `machines/index.json` keeps the order of the list and the default
//! machine (`Machines.def`). [`Store`] reads and writes the folders. A `.patiomachine` file is one folder as a zip ([`export_folder`],
//! [`Store::import`]).
//!
//! Pre-v0.8 machine settings require reselection: the machine list of those versions (`<config dir>/machines.json`) is not read (one note
//! says so, and the file is left as it is), and a project whose machine copy has no post reference opens with a note and cannot export
//! until its machine is chosen again ([`old_machine_note`]). See `docs/legacy.md`.

use crate::i18n::tr;
use crate::model::{Machine, ProjectData};
use crate::post::machine::PostChoice;
use crate::post::PropValue;
use crate::toollib::new_id;

mod manager;
mod store;

pub use manager::{
    apply_keeping_post, post_difference, post_issues, preview_import, set_post, Customised,
    ImportPreview, PostDifference, PostIssue, DEFAULT_SAFE_Z,
};
pub use store::{
    config_dir, export_folder, installed, machine_json, read_folder, zip_files, Imported, Loaded,
    Store, EXTENSION, INDEX, MACHINES_DIR, MACHINE_JSON, OLD_LIST, POST_FILES,
};
pub(crate) use store::{config_dir_named, parse_folder, Index};

/// The installed machines as the app holds them: [`Store`] reads them from their folders and `machines/index.json` (the order and
/// `def`), and writes them back there. Not a file format of its own (the pre-0.8 `machines.json` list is not read).
#[derive(Debug, Clone)]
pub struct Machines {
    /// Machine preselected for new projects (the last one the user picked).
    pub def: String,
    pub list: Vec<Machine>,
}

/// What to tell the person about a project whose machine copy is from a version before 0.8.0 (its post is not `"builtin:<name>"` or
/// `"local"`: none at all, or an old dialect name such as "" or "mach"): its machine is not converted, so it must be chosen again, and
/// until then the project cannot export (`post::for_machine` refuses the value, naming it). `None` for a project in the current form,
/// and for one without a machine copy (it uses the default machine).
pub fn old_machine_note(d: &ProjectData) -> Option<String> {
    let m = d.machine.as_ref()?;
    crate::post::machine::invalid_post(m)?;
    Some(tr("This project was made with an older version of PutiaCNC: choose its machine again (File → Machines). It cannot be exported until then.").into())
}

/// The tab-anchor rule of the project loader, kept under its old path: see `persistence::compat`.
pub use crate::persistence::compat::{old_tab_note, old_tab_ops};

/// The value of a true/false property of the machine's post: the machine's (`post_props`), else the post's default; `None` when the
/// post has no such property (or does not load). The GUI's line-number and arcs switches show this.
pub fn bool_prop(m: &Machine, key: &str) -> Option<bool> {
    use crate::post::Post;
    let p = crate::post::for_machine(m).ok()?;
    let def = p.properties().iter().find(|d| d.key == key)?;
    match m.post_props.get(key).unwrap_or(&def.default) {
        PropValue::Bool(b) => Some(*b),
        _ => None,
    }
}

/// Sets a property value of the machine's post. A value equal to the post's default is not stored (the machine keeps only what
/// differs), so switching a setting on and off again gives back the same `machine.json`.
pub fn set_prop(m: &mut Machine, key: &str, v: PropValue) {
    use crate::post::Post;
    let def = crate::post::for_machine(m).ok().and_then(|p| {
        p.properties()
            .iter()
            .find(|d| d.key == key)
            .map(|d| d.default.clone())
    });
    if def.as_ref() == Some(&v) {
        m.post_props.remove(key);
    } else {
        m.post_props.insert(key.to_string(), v);
    }
}

/// The machine as a project carries it (`ProjectData.machine`): the machine's own post package only when it uses it.
pub fn project_copy(m: &Machine) -> Machine {
    let mut c = m.clone();
    if crate::post::machine::choice(c.post.as_deref()) != PostChoice::Local {
        c.post_package = None;
    }
    c
}

/// Puts a machine on a project, as choosing it in the app does: the project's machine copy (`project_copy`: the post, its property
/// values, the tool rack, the machine's own post package) and the safe height the machine decides.
pub fn apply_to_project(d: &mut ProjectData, m: &Machine) {
    let c = project_copy(m);
    if let Some(s) = c.safe {
        d.job.safe = s;
    }
    d.machine = Some(c);
}

/// When a project's machine copy has its own post and the installed machine of the same id (in `installed`) has another one, what to
/// tell the person: the copy is used for this project (it gives the same G-code anywhere), and where the installed one is.
pub fn installed_post_note(copy: &Machine, installed: &Machines) -> Option<String> {
    let d = post_difference(copy, installed)?;
    let h = |h: &str| {
        if h.is_empty() {
            "none".to_string()
        } else {
            h.to_string()
        }
    };
    Some(format!("{}: this project's copy of its post (hash {}) differs from the installed machine's (post {}, hash {}{}); the project's copy is used. \
                  To use the installed one, choose the machine again in File → Machines, or give its folder with --machine.",
                 crate::post::machine::machine_label(copy), h(&d.project_hash), d.installed_ref, h(&d.installed_hash),
                 if d.installed_folder.is_empty() { String::new() } else { format!(", {}", d.installed_folder) }))
}

/// Positive numbers only, sensible defaults otherwise (same rules as the browser app). The post value is left as it is: one that is
/// not a reference is refused where the machine is read or exported (`post::machine::invalid_post`).
pub fn normalize(m: &mut Machine) {
    // positive, and not so large that a time or size calculation overflows
    let n = |x: f64, d: f64| {
        if x.is_finite() && x > 0.0 && x <= 1e6 {
            x
        } else {
            d
        }
    };
    if m.id.is_empty() {
        m.id = new_id("m");
    }
    m.name = {
        let t: String = m.name.trim().chars().take(60).collect();
        if t.is_empty() {
            "Machine".into()
        } else {
            t
        }
    };
    m.rapid = n(m.rapid, 2000.0);
    m.tsc = n(m.tsc, 1.2);
    m.x = n(m.x, 300.0);
    m.y = n(m.y, 200.0);
    m.z = n(m.z, 60.0);
    if let Some(s) = m.safe {
        m.safe = Some(if s.is_finite() && s > 0.0 {
            s.min(200.0)
        } else {
            5.0
        });
    }
    // no higher than the machine can go
    m.park = m
        .park
        .filter(|p| p.is_finite() && *p > 0.0)
        .map(|p| p.min(m.z));
    for l in [
        &mut m.rpm_min,
        &mut m.rpm_max,
        &mut m.feed_max,
        &mut m.plunge_max,
    ] {
        if !l.is_none_or(|v| v.is_finite() && v > 0.0) {
            *l = None;
        }
    }
    if !m.holder.is_none_or(|v| v.is_finite() && v > 0.0) {
        m.holder = None;
    }
    if let Some(h) = m.holder {
        m.holder = Some(h.min(1000.0));
    }
    if let (Some(a), Some(b)) = (m.rpm_min, m.rpm_max) {
        if a > b {
            m.rpm_min = Some(b);
            m.rpm_max = Some(a);
        }
    }
}

impl Default for Machines {
    fn default() -> Self {
        let mut m = Machine::default();
        m.id = new_id("m");
        Machines {
            def: m.id.clone(),
            list: vec![m],
        }
    }
}

impl Machines {
    /// `base` made different from the name of every other machine ("Mill", "Mill (2)", ...); `except` is the id of the machine being named.
    pub fn unique_name(&self, base: &str, except: Option<&str>) -> String {
        let base = if base.trim().is_empty() {
            "Machine"
        } else {
            base.trim()
        };
        let taken: Vec<&str> = self
            .list
            .iter()
            .filter(|m| Some(m.id.as_str()) != except)
            .map(|m| m.name.as_str())
            .collect();
        let mut nm = base.to_string();
        let mut n = 2;
        while taken.contains(&nm.as_str()) {
            nm = format!("{base} ({n})");
            n += 1;
        }
        nm
    }

    /// Adds a machine under a name no other machine has. Returns its id.
    pub fn push_unique(&mut self, mut m: Machine) -> String {
        m.name = self.unique_name(&m.name, None);
        let id = m.id.clone();
        self.list.push(m);
        id
    }

    /// Fix ids, names, ranges and the default so the list is always usable.
    pub fn repair(&mut self) {
        let mut seen: Vec<String> = vec![];
        for m in self.list.iter_mut() {
            normalize(m);
            if seen.contains(&m.id) {
                m.id = new_id("m");
            }
            seen.push(m.id.clone());
        }
        // two machines with one name: the later ones get a number
        for i in 0..self.list.len() {
            let id = self.list[i].id.clone();
            let name = self.list[i].name.clone();
            if self.list[..i].iter().any(|m| m.name == name) {
                self.list[i].name = self.unique_name(&name, Some(&id));
            }
        }
        if self.list.is_empty() {
            *self = Machines::default();
        }
        if !self.list.iter().any(|m| m.id == self.def) {
            self.def = self.list[0].id.clone();
        }
    }

    pub fn get(&self, id: &str) -> Option<&Machine> {
        self.list.iter().find(|m| m.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Machine> {
        self.list.iter_mut().find(|m| m.id == id)
    }
    /// The machine with this id, or the default one.
    pub fn resolve(&self, id: &str) -> &Machine {
        self.get(id)
            .or_else(|| self.get(&self.def))
            .unwrap_or(&self.list[0])
    }

    /// "New machine" or, with `copy`, a copy of `base`. Returns the new id.
    pub fn add(&mut self, base: Option<&str>, copy: bool) -> String {
        let b = base
            .and_then(|id| self.get(id))
            .cloned()
            .unwrap_or_default();
        let mut m = if copy {
            Machine {
                name: format!("{} copy", b.name),
                ..b
            }
        } else {
            Machine {
                name: "New machine".into(),
                ..Machine::default()
            }
        };
        m.id = new_id("m");
        self.push_unique(m)
    }

    /// Delete a machine; at least one always stays. Returns the id to select next.
    pub fn delete(&mut self, id: &str) -> Result<String, String> {
        if self.list.len() < 2 {
            return Err(tr("Keep at least one machine.").into());
        }
        self.list.retain(|m| m.id != id);
        if self.def == id {
            self.def = self.list[0].id.clone();
        }
        Ok(self.def.clone())
    }

    /// Add a machine that came with a project if the list doesn't know it yet. Returns true when added. A machine without a safe Z gets
    /// [`DEFAULT_SAFE_Z`] (see [`Machines::adopt_from_project`] for the project's own). A machine whose post is not a reference (from a
    /// version before 0.8.0) is never added.
    pub fn adopt(&mut self, m: &Machine) -> bool {
        if m.id.is_empty()
            || self.get(&m.id).is_some()
            || crate::post::machine::invalid_post(m).is_some()
        {
            return false;
        }
        let mut m = m.clone();
        normalize(&mut m);
        if m.safe.is_none() {
            m.safe = Some(DEFAULT_SAFE_Z);
        }
        self.push_unique(m);
        true
    }

    /// Adds the machine a project brought along (its machine copy) if the list does not know it yet. A copy without a safe Z takes the
    /// safe Z of that project, the one it was made with (not of whatever project is open when the list loads: [`DEFAULT_SAFE_Z`]).
    pub fn adopt_from_project(&mut self, d: &ProjectData) -> bool {
        let Some(m) = &d.machine else { return false };
        let mut m = m.clone();
        if m.safe.is_none() && d.job.safe.is_finite() && d.job.safe > 0.0 {
            m.safe = Some(d.job.safe.min(200.0));
        }
        self.adopt(&m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn no_two_machines_share_a_name() {
        let mut ms = Machines::default();
        let first = ms.list[0].name.clone();
        let b = ms.add(None, true);
        assert_ne!(ms.get(&b).unwrap().name, first);
        // a copy of a copy, a new machine twice, and the same machine imported twice
        let c = ms.add(Some(&b), true);
        let (d, e) = (ms.add(None, false), ms.add(None, false));
        assert_ne!(ms.get(&d).unwrap().name, ms.get(&e).unwrap().name);
        let file = zip_files(&BTreeMap::from([(
            MACHINE_JSON.to_string(),
            machine_json(ms.get(&c).unwrap()),
        )]))
        .unwrap();
        let mut store = Store::none();
        store.import(&mut ms, &file, "c").unwrap();
        store.import(&mut ms, &file, "c").unwrap();
        let names: Vec<_> = ms.list.iter().map(|m| m.name.clone()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(names.len(), sorted.len(), "{names:?}");
        // a list saved with two of one name is repaired; renaming keeps a machine's own name
        let mut dup = Machines::default();
        let mut m = dup.list[0].clone();
        m.id = "other".into();
        dup.list.push(m);
        dup.repair();
        assert_ne!(dup.list[0].name, dup.list[1].name);
        let id = dup.list[0].id.clone();
        assert_eq!(
            dup.unique_name(&dup.list[0].name.clone(), Some(&id)),
            dup.list[0].name
        );
    }

    #[test]
    fn a_machine_keeps_its_post_value_and_writes_no_empty_keys() {
        // a machine without a safe Z, properties or a rack: its JSON does not grow those keys
        let m = Machine {
            id: "a".into(),
            name: "Old".into(),
            safe: None,
            ..Machine::default()
        };
        let j = machine_json(&m);
        assert!(
            !j.contains("safe")
                && !j.contains("post_props")
                && !j.contains("toolTable")
                && j.contains("\"post\": \"builtin:grbl\""),
            "{j}"
        );
        // repair fixes numbers, never the post value: one that is not a reference stays, and is refused where it is read or exported
        for v in ["builtin:fanuc", "mach", ""] {
            let mut ms = Machines::default();
            ms.list[0].post = Some(v.into());
            ms.list[0].safe = Some(-3.0);
            ms.repair();
            assert_eq!(
                (ms.list[0].post.as_deref(), ms.list[0].safe),
                (Some(v), Some(5.0))
            );
        }
    }

    #[test]
    fn an_old_project_opens_with_the_note_and_cannot_export_until_its_machine_is_chosen() {
        // a project of v0.7.6 (tests/fixtures/old-project/README.md): its job holds the dialect, and so does its machine copy
        let old =
            include_str!("../../tests/fixtures/old-project/rack_two_tools-v0.7.6.project.json");
        assert!(
            old.contains("\"job\":{\"safe\":5,\"air\":false,\"post\":\"mach\"}"),
            "the fixture has the old keys"
        );
        let mut f = crate::load_project(old).unwrap();
        // the drawing, the tools and the operations load as they are
        assert!(!f.data.loops.is_empty() && f.data.tools.len() >= 2 && f.data.ops.len() >= 2);
        // the machine copy is kept as it was, not converted, and named in the note
        assert_eq!(
            f.data.machine.as_ref().and_then(|m| m.post.as_deref()),
            Some("mach")
        );
        assert!(old_machine_note(&f.data)
            .unwrap()
            .contains("choose its machine again"));
        // no G-code: the error names the value, never a silent GRBL
        let e = crate::generate(&f.data, crate::Units::Metric).unwrap_err();
        assert!(
            e.contains("its post \"mach\" is not a post of this PatioCNC")
                && e.contains("choose the machine again"),
            "{e}"
        );
        // saved, the job's old key is gone, the machine copy is still the old one
        let s = crate::save_project(&f).unwrap();
        assert!(
            s.contains("\"job\":{\"safe\":5.0}") && s.contains("\"post\":\"mach\""),
            "{s}"
        );
        // a machine chosen: the note is gone and it exports with that machine's post
        apply_to_project(
            &mut f.data,
            &Machine {
                post: Some("builtin:mach".into()),
                ..Machine::default()
            },
        );
        assert_eq!(old_machine_note(&f.data), None);
        let o = crate::generate(&f.data, crate::Units::Metric).unwrap();
        assert!(o.lines[0].contains("Mach3 / LinuxCNC"), "{}", o.lines[0]);
        // the list never takes an old machine copy in
        let mut ms = Machines::default();
        let old_copy = crate::load_project(old).unwrap().data;
        assert!(!ms.adopt_from_project(&old_copy) && ms.list.len() == 1);
        // the upstream app's GRBL project (v0.7.0, "post": ""): the same, not GRBL by default
        let grbl = crate::load_project(include_str!(
            "../../tests/fixtures/old-project/slow_inlay-v0.7.0.project.json"
        ))
        .unwrap()
        .data;
        assert!(old_machine_note(&grbl).is_some());
        assert!(crate::generate(&grbl, crate::Units::Metric)
            .unwrap_err()
            .contains("its post \"\" is not a post of this PatioCNC"));
    }

    #[test]
    fn an_old_project_without_a_machine_copy_but_with_a_job_dialect_is_old_too() {
        let load = |job: &str, machine: &str| {
            let j = format!(
                r#"{{"app":"patio-cnc","data":{{"stock":{{"w":100,"h":50,"t":10}},"job":{job}{machine}}}}}"#
            );
            crate::load_project(&j).unwrap().data
        };
        // nothing old: no machine copy, the default machine
        let d = load(r#"{"safe":5,"air":false}"#, "");
        assert!(d.machine.is_none() && old_machine_note(&d).is_none());
        // the job's dialect or line numbers of a version before 0.8.0, with no machine copy: a machine copy without a post, so the note
        for job in [
            r#"{"safe":5,"air":false,"post":"mach"}"#,
            r#"{"safe":5,"air":false,"numbered":true}"#,
            r#"{"safe":5,"post":""}"#,
        ] {
            let d = load(job, "");
            assert_eq!(
                d.machine.as_ref().map(|m| m.post.clone()),
                Some(None),
                "{job}"
            );
            assert!(old_machine_note(&d).is_some(), "{job}");
            assert!(
                crate::generate(&d, crate::Units::Metric)
                    .unwrap_err()
                    .contains("it names no post"),
                "{job}"
            );
        }
        // an old machine copy, with or without the job's keys: kept as it is
        let d = load(
            r#"{"safe":5,"air":false,"post":"mach"}"#,
            r#","machine":{"id":"m","name":"M","rapid":1000,"tsc":1,"x":1,"y":1,"z":1,"post":"marlin","arcs":true}"#,
        );
        let m = d.machine.as_ref().unwrap();
        assert_eq!(
            (m.post.as_deref(), m.post_props.is_empty()),
            (Some("marlin"), true)
        );
        assert!(old_machine_note(&d).is_some());
        // a machine copy in the current form: no note
        let d = load(
            r#"{"safe":5}"#,
            r#","machine":{"id":"m","name":"M","rapid":1000,"tsc":1,"x":1,"y":1,"z":1,"post":"builtin:marlin"}"#,
        );
        assert!(old_machine_note(&d).is_none());
    }

    #[test]
    fn old_tab_note_names_operations_with_index_anchored_tabs_only() {
        let legacy = r#"{"app":"patio-cnc","data":{"ops":[
            {"id":1,"name":"","p":{"type":"outside","tabPts":[{"l":0,"u":0.5,"v":0.0}]}},
            {"id":2,"name":"Inner cutout","p":{"type":"inside","tabPts":[{"l":1,"u":0.25,"v":1.0}]}},
            {"id":3,"name":"Modern","p":{"type":"outside","tabPts":[{"s":4,"u":0.5,"v":0.5}]}}
        ]}}"#;
        let note = old_tab_note(legacy).expect("legacy tabs produce a note");
        assert!(
            note.contains("Profile outside 1") && note.contains("Inner cutout"),
            "{note}"
        );
        assert!(
            !note.contains("Modern"),
            "id-anchored tabs are not flagged: {note}"
        );

        let modern = r#"{"app":"patio-cnc","data":{"ops":[
            {"id":1,"name":"Outer","p":{"type":"outside","tabPts":[{"s":1,"u":0.5,"v":0.0}]}}
        ]}}"#;
        assert_eq!(old_tab_note(modern), None);
        assert_eq!(old_tab_note("not json"), None);
    }

    #[test]
    fn properties_are_read_set_and_kept_minimal() {
        let mut m = Machine::default();
        assert_eq!(
            (bool_prop(&m, "line_numbers"), bool_prop(&m, "nope")),
            (Some(false), None)
        );
        set_prop(&mut m, "line_numbers", PropValue::Bool(true));
        assert_eq!(bool_prop(&m, "line_numbers"), Some(true));
        set_prop(&mut m, "line_numbers", PropValue::Bool(false));
        assert!(m.post_props.is_empty(), "the default is not stored");
        set_prop(&mut m, "start_code", PropValue::Text("M8".into()));
        assert_eq!(
            m.post_props.get("start_code"),
            Some(&PropValue::Text("M8".into()))
        );
    }

    #[test]
    fn default_has_one_machine() {
        let m = Machines::default();
        assert_eq!(m.list.len(), 1);
        assert_eq!(m.def, m.list[0].id);
    }

    #[test]
    fn add_duplicate_delete() {
        let mut m = Machines::default();
        let first = m.def.clone();
        let c = m.add(Some(&first), true);
        assert_eq!(m.get(&c).unwrap().name, "My CNC machine copy");
        let n = m.add(None, false);
        assert_eq!(m.get(&n).unwrap().name, "New machine");
        assert_eq!(m.list.len(), 3);
        m.delete(&c).unwrap();
        m.delete(&n).unwrap();
        assert!(m.delete(&first).is_err());
        assert_eq!(m.list.len(), 1);
    }

    #[test]
    fn repair_fixes_numbers_names_and_the_default() {
        let mut m = Machines::default();
        m.list[0].x = -5.0;
        m.list[0].name = "   ".into();
        m.def = "nope".into();
        m.repair();
        assert_eq!(m.list[0].x, 300.0);
        assert_eq!(m.list[0].name, "Machine");
        assert_eq!(m.def, m.list[0].id);
    }

    #[test]
    fn adopt_unknown_machine_once() {
        let mut m = Machines::default();
        let mut p = Machine::default();
        p.id = "other".into();
        p.name = "Shop router".into();
        assert!(m.adopt(&p));
        assert!(!m.adopt(&p));
        assert_eq!(m.resolve("other").name, "Shop router");
        assert_eq!(m.resolve("missing").id, m.def);
    }
}
