//! What a plan says, and what it takes from the shapes it changes: that is said after the step.
use super::{NoteLevel, PlanEdit, Removed, ToolPlan};
use crate::document::places::Instead;
use crate::ids::ObjectId;
use crate::model::LoopData;

impl ToolPlan {
    /// The shapes the plan turns from a curve into a polyline, in place.
    pub(crate) fn straightened(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.edits.iter().filter_map(|e| match e {
            PlanEdit::Replace { id, shape } if !shape.is_native() => Some(*id),
            PlanEdit::Beside { id, shapes, .. } if !shapes.iter().all(LoopData::is_native) => {
                Some(*id)
            }
            _ => None,
        })
    }

    /// The shapes the plan makes curves beside them of.
    pub(crate) fn beside(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.edits.iter().filter_map(|e| match e {
            PlanEdit::Beside { id, shapes, .. } if shapes.iter().all(LoopData::is_native) => {
                Some(*id)
            }
            _ => None,
        })
    }

    /// The shapes the plan removes while it adds shapes that are not curves: what Combine makes
    /// its polyline results from (native curves CV4a), and its [`ToolPlan::to_polyline`]. Empty when it adds none
    /// and has none.
    pub fn consumed(&self) -> Vec<ObjectId> {
        let adds_polyline = self
            .edits
            .iter()
            .any(|e| matches!(e, PlanEdit::Add { shape, .. } if !shape.is_native()));
        let removed = self.edits.iter().filter_map(|e| match e {
            PlanEdit::Remove { id, .. } if adds_polyline => Some(*id),
            _ => None,
        });
        let mut ids = self.to_polyline.clone();
        ids.extend(removed.filter(|id| !self.to_polyline.contains(id)));
        ids
    }

    /// The notes as one text; `None` when there are none.
    pub fn message(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let texts: Vec<&str> = self.notes.iter().map(|n| n.text.as_str()).collect();
        Some(texts.join(" "))
    }

    /// The warnings as one text: what the tool says about a plan before it is applied (an info note tells what the tool did,
    /// which is only true afterwards). `None` when there are none.
    pub fn warning(&self) -> Option<String> {
        let texts: Vec<&str> = self
            .notes
            .iter()
            .filter(|n| n.level == NoteLevel::Warning)
            .map(|n| n.text.as_str())
            .collect();
        (!texts.is_empty()).then(|| texts.join(" "))
    }

    /// True when a note tells what went wrong or was left out.
    pub fn warns(&self) -> bool {
        self.notes.iter().any(|n| n.level == NoteLevel::Warning)
    }

    /// The ids of the notes, in order.
    pub fn note_ids(&self) -> Vec<&'static str> {
        self.notes.iter().map(|n| n.id).collect()
    }

    /// The shapes the plan takes away for another one or for those it adds.
    pub(crate) fn copies(&self) -> impl Iterator<Item = (ObjectId, Instead)> + '_ {
        self.edits.iter().filter_map(|e| match e {
            PlanEdit::Remove { id, to } => match to {
                Removed::Into(to) | Removed::CopyOf(to) => Some((*id, Instead::Shape(*to))),
                Removed::Joined => Some((*id, Instead::New)),
                Removed::Remade | Removed::Gone => None,
            },
            _ => None,
        })
    }
}
