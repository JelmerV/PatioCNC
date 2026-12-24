//! How the window looked for each project, so reopening a design puts it back: the view's position and zoom, the step, the 2D + 3D split of
//! `Operations` and its orientation, which operation cards were folded, what was shown (toolpaths, rapids, rulers...), the folded side-panel sections and the
//! tab of `Export`'s panel. It is the user's own arrangement, so it is kept in the settings folder (`workspaces.json`, keyed by the project's
//! path), never in the project file that is shared with others. The 40 projects used last are kept.
use crate::ids::OperationId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The number of projects remembered.
pub const KEEP: usize = 40;
const FILE: &str = "workspaces.json";

/// What is shown on the drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub toolpath: bool,
    pub rapids: bool,
    pub machine_area: bool,
    pub rulers: bool,
    pub axes: bool,
    pub badges: bool,
    pub clamps: bool,
}

impl Default for Shown {
    fn default() -> Self {
        Shown {
            toolpath: true,
            rapids: false,
            machine_area: true,
            rulers: true,
            axes: false,
            badges: true,
            clamps: true,
        }
    }
}

/// One project's window arrangement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Workspace {
    /// The 2D view: pixels per millimetre and the pan offset.
    pub scale: f32,
    pub offset: [f32; 2],
    /// The step (`workflow::Step::as_str`; anything else opens in `Design`).
    pub step: String,
    /// The 3D preview beside or below the drawing in `Operations`.
    pub ops_split: bool,
    pub split_vertical: bool,
    /// The operation cards folded away (operation ids).
    pub collapsed: Vec<OperationId>,
    pub shown: Shown,
    /// The folded sections of the side panels.
    pub sidebar_collapsed: Vec<String>,
    /// The tab of `Export`'s panel: "export", "gcode" or "notes".
    pub export_tab: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    at: u64,
    ws: Workspace,
}

/// Every remembered project, by its path.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Store {
    projects: BTreeMap<String, Entry>,
}

/// The key of a project: its full path, so the same file opened by another relative path is the same project. It is worked out
/// from the text alone: the key is asked for on the UI thread, and the project's disk may not answer.
pub fn key(path: &str) -> String {
    std::path::absolute(path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.to_string())
}

impl Store {
    /// The remembered workspaces in `dir` (none when the file is missing or unreadable: a damaged file never stops a project opening).
    pub fn load(dir: &Path) -> Store {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let p = dir.join(FILE);
        crate::persist::write_atomic(
            &p,
            serde_json::to_string_pretty(self)
                .unwrap_or_default()
                .as_bytes(),
        )?;
        Ok(p)
    }
    /// Remembers `ws` for the project at `path` (at time `now`, seconds), forgetting the projects used longest ago beyond `KEEP`.
    pub fn remember(&mut self, path: &str, ws: Workspace, now: u64) {
        if path.trim().is_empty() {
            return;
        }
        self.projects.insert(key(path), Entry { at: now, ws });
        while self.projects.len() > KEEP {
            let Some(oldest) = self
                .projects
                .iter()
                .min_by_key(|(_, e)| e.at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.projects.remove(&oldest);
        }
    }
    /// The workspace remembered for the project at `path`.
    pub fn recall(&self, path: &str) -> Option<&Workspace> {
        self.projects.get(&key(path)).map(|e| &e.ws)
    }
    pub fn len(&self) -> usize {
        self.projects.len()
    }
    pub fn is_empty(&self) -> bool {
        self.projects.is_empty()
    }
}

/// Seconds since 1970, for `remember`.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(scale: f32) -> Workspace {
        Workspace {
            scale,
            offset: [12.0, -40.0],
            step: "operations".into(),
            ops_split: true,
            split_vertical: true,
            collapsed: vec![
                OperationId::from_wire(3).unwrap(),
                OperationId::from_wire(5).unwrap(),
            ],
            shown: Shown {
                rapids: true,
                rulers: false,
                ..Default::default()
            },
            sidebar_collapsed: vec!["stock".into()],
            export_tab: "gcode".into(),
        }
    }

    #[test]
    fn a_workspace_comes_back_for_its_project_after_saving_and_loading() {
        let dir = std::env::temp_dir().join(format!("patiocnc-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(Store::load(&dir).is_empty(), "no file: nothing remembered");
        let mut s = Store::default();
        s.remember("/projects/sign.json", ws(3.5), 100);
        s.remember("", ws(9.0), 100);
        assert_eq!(
            s.len(),
            1,
            "an unsaved project has no path to remember it by"
        );
        s.save(&dir).unwrap();
        let back = Store::load(&dir);
        assert_eq!(back.recall("/projects/sign.json"), Some(&ws(3.5)));
        assert_eq!(back.recall("/projects/other.json"), None);
        std::fs::write(dir.join(FILE), "{ damaged").unwrap();
        assert!(Store::load(&dir).is_empty(), "a damaged file is ignored");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_projects_used_last_are_kept() {
        let mut s = Store::default();
        for i in 0..(KEEP as u64 + 5) {
            s.remember(&format!("/p/{i}.json"), ws(i as f32), i);
        }
        assert_eq!(s.len(), KEEP);
        assert!(s.recall("/p/0.json").is_none() && s.recall("/p/4.json").is_none());
        assert!(s.recall("/p/5.json").is_some());
        // remembering an old one again makes it recent
        s.remember("/p/5.json", ws(1.0), 1000);
        s.remember("/p/new.json", ws(1.0), 1001);
        assert!(s.recall("/p/5.json").is_some() && s.recall("/p/6.json").is_none());
    }

    #[test]
    fn old_or_partial_entries_read_with_defaults() {
        let w: Workspace = serde_json::from_str(r#"{"scale": 2.0}"#).unwrap();
        assert_eq!(w.scale, 2.0);
        assert!(w.shown.toolpath && !w.shown.rapids);
        // a workspace from before the steps is not converted: its view and right tab are dropped and it opens in Design
        let w: Workspace =
            serde_json::from_str(r#"{"scale": 2.0, "view": "preview", "right_tab": "gcode"}"#)
                .unwrap();
        assert_eq!(
            crate::workflow::Step::parse(&w.step),
            crate::workflow::Step::Design
        );
        assert!(w.export_tab.is_empty() && !w.ops_split);
    }
}
