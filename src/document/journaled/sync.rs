//! Automatic library updates stay outside gesture history and apply to the
//! clean comparison state when their caller asks to preserve the dirty flag.

use crate::history::journal::Journal;
use crate::model::{Machine, ProjectData, Tool};
use crate::{machines, toollib};

use super::SyncReport;

pub(super) struct LibrarySync {
    kind: SyncKind,
    pub(super) mark_dirty_if_changed: bool,
}

enum SyncKind {
    Tools(Vec<Tool>),
    Machine {
        machine: Box<Machine>,
        keep_post: Option<Box<Machine>>,
    },
}

impl LibrarySync {
    pub(super) fn tools(tools: Vec<Tool>, mark_dirty_if_changed: bool) -> Self {
        Self {
            kind: SyncKind::Tools(tools),
            mark_dirty_if_changed,
        }
    }

    pub(super) fn machine(
        machine: &Machine,
        keep_post: Option<&Machine>,
        mark_dirty_if_changed: bool,
    ) -> Self {
        Self {
            kind: SyncKind::Machine {
                machine: Box::new(machine.clone()),
                keep_post: keep_post.cloned().map(Box::new),
            },
            mark_dirty_if_changed,
        }
    }

    pub(super) fn rebase(&self, baseline: &mut ProjectData) {
        match &self.kind {
            SyncKind::Tools(tools) => {
                toollib::reassign_missing(&mut baseline.ops, tools);
                baseline.tools.clone_from(tools);
            }
            SyncKind::Machine { machine, keep_post } => {
                apply_machine(baseline, machine, keep_post.as_deref());
            }
        }
    }

    pub(super) fn apply(&self, data: &mut ProjectData, journal: &mut Journal) -> SyncReport {
        match &self.kind {
            SyncKind::Tools(tools) => {
                let tools_changed = data.tools != *tools;
                let reassigned: Vec<_> = data
                    .ops
                    .iter_mut()
                    .filter_map(|op| {
                        let id = op.id;
                        (toollib::reassign_missing(std::slice::from_mut(op), tools) != 0)
                            .then_some(id)
                    })
                    .collect();
                let changed = tools_changed || !reassigned.is_empty();
                let invalidated_steps = if changed {
                    let removed: Vec<_> = data
                        .tools
                        .iter()
                        .filter(|old| !tools.iter().any(|tool| old.id == tool.id))
                        .map(|tool| tool.id.as_str())
                        .collect();
                    journal.reconcile_tools(tools_changed, &reassigned, &removed)
                } else {
                    Vec::new()
                };
                if tools_changed {
                    data.tools.clone_from(tools);
                }
                SyncReport {
                    changed,
                    reassigned_operations: reassigned.len(),
                    invalidated_steps,
                }
            }
            SyncKind::Machine { machine, keep_post } => {
                let before = data.machine.take();
                let before_safe = data.job.safe.to_bits();
                apply_machine(data, machine, keep_post.as_deref());
                let machine_changed = data.machine != before;
                let safe_z_changed = data.job.safe.to_bits() != before_safe;
                let changed = machine_changed || safe_z_changed;
                let invalidated_steps = if changed {
                    journal.reconcile_machine(machine_changed, safe_z_changed)
                } else {
                    Vec::new()
                };
                SyncReport {
                    changed,
                    reassigned_operations: 0,
                    invalidated_steps,
                }
            }
        }
    }
}

fn apply_machine(data: &mut ProjectData, machine: &Machine, keep_post: Option<&Machine>) {
    match keep_post {
        Some(keep) => machines::apply_keeping_post(data, machine, keep),
        None => machines::apply_to_project(data, machine),
    }
}
