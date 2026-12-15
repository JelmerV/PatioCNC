//! Which of an operation's tools cuts: its tool, its second tool or its detail tool. The move record (`moves`), the simulation's tool
//! slots (`sim`), the toolpath checks (`checks`) and the summary (`summary`) name the tool by this role instead of the numbers 0, 1
//! and 2.
//!
//! A neutral home: the generator and the independent readers (`replay`, `verify`) both build moves, so the type cannot live in
//! `toolpath`. Plain data only; this module imports neither `toolpath` nor `post`. Which tool id a role names for an operation is read
//! from its settings here ([`ToolRole::tool_id`]); `replay` keeps its own mapping, read from the tool names in the text.

use crate::model::OpParams;

/// One of an operation's (up to) three tools. The discriminant is the tool's slot within its operation (`index`), the same order
/// the generator's resolved tools and the simulation's three slots per operation use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ToolRole {
    /// The operation's tool (`tool`).
    #[default]
    Main = 0,
    /// The second tool: the flat end mill of an inlay, plug, relief roughing or V-carve flat clearing (`tool2`), or the cleanup
    /// cutter of a pocket (`rest`).
    Second = 1,
    /// The third tool: the small ball nose that finishes the detail of a relief (`rest`).
    Detail = 2,
}

impl ToolRole {
    /// Every role, in slot order.
    pub const ALL: [ToolRole; 3] = [ToolRole::Main, ToolRole::Second, ToolRole::Detail];

    /// The tool's slot within its operation: 0, 1 or 2.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The role in slot `i`; `None` past the third.
    pub const fn from_index(i: usize) -> Option<ToolRole> {
        match i {
            0 => Some(ToolRole::Main),
            1 => Some(ToolRole::Second),
            2 => Some(ToolRole::Detail),
            _ => None,
        }
    }

    /// The id of the tool this role names in an operation with settings `p`, when the operation's kind has one
    /// ([`OpParams::second_tool`], [`OpParams::detail_tool`]).
    pub fn tool_id(self, p: &OpParams) -> Option<&str> {
        match self {
            ToolRole::Main => Some(p.tool.as_str()),
            ToolRole::Second => p.second_tool(),
            ToolRole::Detail => p.detail_tool(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opkind::OpKind;
    use crate::shapes::default_op_params;

    #[test]
    fn every_role_has_its_own_slot_and_comes_back_from_it() {
        assert_eq!(ToolRole::ALL.map(ToolRole::index), [0, 1, 2]);
        for role in ToolRole::ALL {
            assert_eq!(ToolRole::from_index(role.index()), Some(role));
        }
        assert_eq!(ToolRole::from_index(3), None);
        assert_eq!(ToolRole::default(), ToolRole::Main);
        // one byte, like the flags it replaces in the move record
        assert_eq!(std::mem::size_of::<ToolRole>(), 1);
        assert_eq!(std::mem::size_of::<Option<ToolRole>>(), 1);
    }

    #[test]
    fn each_role_names_the_tool_its_kind_uses() {
        let mut p = default_op_params("t1");
        p.tool2 = Some("t2".into());
        p.rest = Some("t3".into());
        // (kind, second, detail)
        let cases = [
            (OpKind::Outside, Some("t2"), None),
            (OpKind::Pocket, Some("t3"), None),
            (OpKind::VCarve, Some("t2"), None),
            (OpKind::Inlay, Some("t2"), None),
            (OpKind::Plug, Some("t2"), None),
            (OpKind::Relief, Some("t2"), Some("t3")),
        ];
        for (kind, second, detail) in cases {
            p.kind = kind;
            assert_eq!(ToolRole::Main.tool_id(&p), Some("t1"), "{kind:?}");
            assert_eq!(ToolRole::Second.tool_id(&p), second, "{kind:?}");
            assert_eq!(ToolRole::Detail.tool_id(&p), detail, "{kind:?}");
        }
        p.kind = OpKind::Relief;
        p.rest = None;
        p.tool2 = None;
        assert_eq!(ToolRole::Second.tool_id(&p), None);
        assert_eq!(ToolRole::Detail.tool_id(&p), None);
    }
}
