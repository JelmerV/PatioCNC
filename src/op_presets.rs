//! Reusable operation settings, independent of geometry and project IDs.
//!
//! An operation made from a preset (or saved as one) keeps a link to it by name (`OpParams::preset`). `status` says whether the operation
//! still matches its preset and, when it does not, which settings differ; `reapply` puts the preset's settings back on the operation and
//! `Preset::capture` under the same name updates the preset from it.
use crate::ids::OperationId;
use crate::model::{OpParams, Operation, ProjectData, Tool};
use crate::opkind::OpKind;
use crate::selection::Selection;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub params: OpParams,
    pub tools: Vec<Tool>,
}
pub fn supported(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::Outside
            | OpKind::Inside
            | OpKind::Online
            | OpKind::Pocket
            | OpKind::Drill
            | OpKind::Bore
            | OpKind::Chamfer
            | OpKind::VCarve
            | OpKind::Draw
    )
}

/// The settings of an operation that belong to its project, not to a preset: they are never compared, copied or overwritten.
fn reusable(p: &OpParams) -> OpParams {
    let mut p = p.clone();
    p.tab_pts = None;
    p.piece = None;
    p.surf = false;
    p.pause = None;
    p.preset = None;
    p.layers = vec![];
    crate::flute::unflipped(&mut p);
    p
}

/// The cutter fields of a set of settings.
fn tool_ids(p: &mut OpParams) -> impl Iterator<Item = &mut String> {
    std::iter::once(&mut p.tool)
        .chain(p.tool2.iter_mut())
        .chain(p.rest.iter_mut())
}

/// Two cutters are the same cutter when everything but their id agrees (a preset's cutter may have a new id in a project).
fn same_cutter(a: &Tool, b: &Tool) -> bool {
    let mut c = a.clone();
    c.id = b.id.clone();
    c == *b
}

/// Whether an operation matches the preset it is linked to.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Not made from a preset.
    None,
    /// Its settings and cutters are the preset's.
    Matches(String),
    /// It was changed since: the keys (as in the file) of the settings that differ, "tool" etc. for a cutter that differs.
    Differs(String, Vec<String>),
    /// The preset it names is gone (deleted or renamed).
    Missing(String),
}

/// How the operation stands against its preset, among `presets`.
pub fn status(op: &Operation, presets: &[Preset], d: &ProjectData) -> Status {
    let Some(name) = op.p.preset.clone() else {
        return Status::None;
    };
    let Some(pr) = presets.iter().find(|p| p.name == name) else {
        return Status::Missing(name);
    };
    let (mut mine, mut theirs) = (reusable(&op.p), reusable(&pr.params));
    // cutters are compared by what they are, not by their id
    let mut differs = Vec::new();
    for (key, a, b) in [
        ("tool", Some(mine.tool.clone()), Some(theirs.tool.clone())),
        ("tool2", mine.tool2.clone(), theirs.tool2.clone()),
        ("rest", mine.rest.clone(), theirs.rest.clone()),
    ] {
        let same = match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => match (
                d.tools.iter().find(|t| t.id == a),
                pr.tools.iter().find(|t| t.id == b),
            ) {
                (Some(x), Some(y)) => same_cutter(x, y),
                _ => a == b,
            },
            _ => false,
        };
        if !same {
            differs.push(key.to_string());
        }
    }
    for id in tool_ids(&mut mine) {
        id.clear();
    }
    for id in tool_ids(&mut theirs) {
        id.clear();
    }
    differs.extend(
        crate::changes::changed_settings(&theirs, &mine)
            .into_iter()
            .filter(|k| !["tool", "tool2", "rest"].contains(&k.as_str())),
    );
    if differs.is_empty() {
        Status::Matches(name)
    } else {
        Status::Differs(name, differs)
    }
}

impl Preset {
    pub fn capture(name: String, op: &Operation, d: &ProjectData) -> Option<Self> {
        if !supported(op.p.kind) || name.trim().is_empty() {
            return None;
        }
        let p = reusable(&op.p);
        let tools = d
            .tools
            .iter()
            .filter(|t| {
                t.id == p.tool || p.tool2.as_ref() == Some(&t.id) || p.rest.as_ref() == Some(&t.id)
            })
            .cloned()
            .collect();
        Some(Self {
            name: name.trim().into(),
            params: p,
            tools,
        })
    }
    /// The preset's settings with its cutters found or added in the project (an existing cutter of the same id that differs is never
    /// changed: an equal cutter is reused, or the preset's goes in under a new id). `None` when a cutter the preset names is missing.
    fn settings_for(&self, d: &mut ProjectData) -> Option<OpParams> {
        let mut p = reusable(&self.params);
        if std::iter::once(&p.tool)
            .chain(p.tool2.iter())
            .chain(p.rest.iter())
            .any(|id| !self.tools.iter().any(|t| t.id == *id))
        {
            return None;
        }
        for tool_id in tool_ids(&mut p) {
            let saved = self.tools.iter().find(|t| t.id == *tool_id)?;
            if d.tools.iter().any(|t| t.id == *tool_id && t != saved) {
                if let Some(existing) = d.tools.iter().find(|t| same_cutter(t, saved)) {
                    *tool_id = existing.id.clone();
                    continue;
                }
                let mut tool = saved.clone();
                let mut n = 1;
                while d
                    .tools
                    .iter()
                    .any(|t| t.id == format!("{}-preset-{n}", saved.id))
                {
                    n += 1;
                }
                tool.id = format!("{}-preset-{n}", saved.id);
                *tool_id = tool.id.clone();
                d.tools.push(tool);
            } else if !d.tools.iter().any(|t| t.id == *tool_id) {
                d.tools.push(saved.clone());
            }
        }
        p.preset = Some(self.name.clone());
        Some(p)
    }
    pub fn apply(&self, d: &mut ProjectData, sel: &Selection) -> Option<OperationId> {
        if !supported(self.params.kind)
            || crate::why::apply_preset(d, sel, self.params.kind).is_some()
        {
            return None;
        }
        let p = self.settings_for(d)?;
        let id = d.new_operation_id();
        d.ops.push(Operation {
            id,
            name: self.name.clone(),
            p,
        });
        let features = crate::parts::feature_ids(d, sel);
        let loose = d.loops.iter_mut().filter(|l| sel.contains(&l.id));
        let of_parts = d.parts.iter_mut().flat_map(|p| p.loops.iter_mut());
        for l in loose.chain(of_parts.filter(|l| features.contains(&l.id))) {
            l.add_operation(id);
        }
        d.act = Some(id);
        Some(id)
    }
    /// Puts the preset's settings and cutters back on operation `id`, keeping what belongs to the project (its shapes, tab positions, plug
    /// piece, pause). True when the operation changed.
    pub fn reapply(&self, d: &mut ProjectData, id: OperationId) -> bool {
        // A saved name may have been reused for a different operation kind.
        if self.params.kind == OpKind::Drill
            && d.loops
                .iter()
                .chain(d.parts.iter().flat_map(|part| &part.loops))
                .any(|l| l.uses_operation(id) && l.pt.is_none())
        {
            return false;
        }
        let Some(mut p) = self.settings_for(d) else {
            return false;
        };
        let Some(op) = d.ops.iter_mut().find(|o| o.id == id) else {
            return false;
        };
        p.tab_pts = op.p.tab_pts.clone();
        p.piece = op.p.piece.clone();
        p.surf = op.p.surf;
        p.pause = op.p.pause.clone();
        p.layers = op.p.layers.clone();
        let changed = op.p != p;
        op.p = p;
        changed
    }
}

/// Updates the preset an operation is linked to from that operation's settings (or makes it again, if it was deleted). True when the
/// list changed.
pub fn update_from(presets: &mut Vec<Preset>, op: &Operation, d: &ProjectData) -> bool {
    let Some(name) = op.p.preset.clone() else {
        return false;
    };
    let Some(new) = Preset::capture(name.clone(), op, d) else {
        return false;
    };
    match presets.iter_mut().find(|p| p.name == name) {
        Some(p) if *p == new => false,
        Some(p) => {
            *p = new;
            true
        }
        None => {
            presets.push(new);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_reuses_geometry_and_imports_tools_without_overwriting() {
        let mut d = crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let mut op = d.ops[0].clone();
        op.p.surf = true;
        let preset = Preset::capture("Rough cut".into(), &op, &d).unwrap();
        assert!(!preset.params.surf);
        assert!(preset.params.tab_pts.is_none());
        d.oid = 150;
        let old = d.loops.clone();
        let count = d.ops.len();
        let tool = d
            .tools
            .iter_mut()
            .find(|t| t.id == preset.params.tool)
            .unwrap();
        tool.dia += 1.0;
        let dia = tool.dia;
        let first = d.loops[0].id;
        let id = preset.apply(&mut d, &Selection::from([first])).unwrap();
        assert_eq!(id, crate::ids::OperationId::from_wire(151).unwrap());
        assert_eq!(d.oid, id.get());
        assert_eq!(d.ops.len(), count + 1);
        assert_eq!(d.loops.len(), old.len());
        assert!(d.loops[0].uses_operation(id));
        for id in &old[0].ops {
            assert!(d.loops[0].uses_operation(*id));
        }
        assert_ne!(d.ops.last().unwrap().p.tool, preset.params.tool);
        assert_eq!(
            d.tools
                .iter()
                .find(|t| t.id == preset.params.tool)
                .unwrap()
                .dia,
            dia
        );
        let cutters = d.tools.len();
        assert!(preset.apply(&mut d, &Selection::from([first])).is_some());
        assert_eq!(d.tools.len(), cutters);
        assert!(preset.apply(&mut d, &Selection::new()).is_none());
    }

    #[test]
    fn an_operation_knows_whether_it_still_matches_its_preset() {
        let mut d = crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let preset = Preset::capture("Rough cut".into(), &d.ops[0], &d).unwrap();
        let mut presets = vec![preset.clone()];
        assert_eq!(
            status(&d.ops[0], &presets, &d),
            Status::None,
            "not linked yet"
        );
        let first = d.loops[0].id;
        let id = preset.apply(&mut d, &Selection::from([first])).unwrap();
        let op = |d: &ProjectData| d.ops.iter().find(|o| o.id == id).unwrap().clone();
        assert_eq!(op(&d).p.preset.as_deref(), Some("Rough cut"));
        assert_eq!(
            status(&op(&d), &presets, &d),
            Status::Matches("Rough cut".into())
        );
        // the project's own things do not count
        d.ops.iter_mut().find(|o| o.id == id).unwrap().p.pause = Some("Turn the board".into());
        assert_eq!(
            status(&op(&d), &presets, &d),
            Status::Matches("Rough cut".into())
        );
        // a changed depth and another cutter do
        let other = d
            .tools
            .iter()
            .find(|t| t.id != op(&d).p.tool)
            .unwrap()
            .id
            .clone();
        {
            let o = d.ops.iter_mut().find(|o| o.id == id).unwrap();
            o.p.depth += 2.0;
            o.p.tool = other;
        }
        assert_eq!(
            status(&op(&d), &presets, &d),
            Status::Differs("Rough cut".into(), vec!["tool".into(), "depth".into()])
        );
        // reapply puts the preset back, keeping the pause
        assert!(preset.reapply(&mut d, id));
        assert_eq!(
            status(&op(&d), &presets, &d),
            Status::Matches("Rough cut".into())
        );
        assert_eq!(op(&d).p.pause.as_deref(), Some("Turn the board"));
        assert!(!preset.reapply(&mut d, id), "nothing left to change");
        // or the preset takes the operation's settings
        d.ops.iter_mut().find(|o| o.id == id).unwrap().p.depth = 9.0;
        assert!(update_from(&mut presets, &op(&d), &d));
        assert_eq!(presets[0].params.depth, 9.0);
        assert_eq!(
            status(&op(&d), &presets, &d),
            Status::Matches("Rough cut".into())
        );
        assert!(!update_from(&mut presets, &op(&d), &d));
        presets.clear();
        assert_eq!(
            status(&op(&d), &presets, &d),
            Status::Missing("Rough cut".into())
        );
    }

    #[test]
    fn a_new_operation_does_not_inherit_the_last_ones_preset() {
        let mut d = crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let preset = Preset::capture("Rough cut".into(), &d.ops[0], &d).unwrap();
        let (first, second) = (d.loops[0].id, d.loops[1].id);
        preset.apply(&mut d, &Selection::from([first]));
        crate::shapes::add_operation(&mut d, &Selection::from([second]), OpKind::Pocket);
        assert!(d.ops.last().unwrap().p.preset.is_none());
    }
}
