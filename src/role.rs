//! Which of an operation's tools cuts: its tool, its second tool or its detail tool. The move record (`moves`), the simulation's tool
//! slots (`sim`), the toolpath checks (`checks`) and the summary (`summary`) name the tool by this role instead of the numbers 0, 1
//! and 2. [`ToolRoles`] says which tool id fills each role in an operation, and what its second tool is for.
//!
//! A neutral home: the generator and the independent readers (`replay`, `verify`) both build moves, so the type cannot live in
//! `toolpath`. Plain data only; this module imports neither `toolpath` nor `post`. Which tool id a role names for an operation is read
//! from its settings here ([`ToolRoles::of`]), the one place that knows which field holds which kind's second and detail tool;
//! `replay` reads the roles from the tool names in the text.

use crate::model::OpParams;
use crate::opkind::OpKind;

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

    /// The id of the tool this role names in an operation with settings `p`, when the operation's kind has one ([`ToolRoles`]).
    pub fn tool_id(self, p: &OpParams) -> Option<&str> {
        ToolRoles::of(p).id(self)
    }
}

/// Which tool fills each of an operation's roles: the one resolver of `tool`, `tool2` and `rest` by kind. The generator resolves
/// an operation's tools from it (`toolpath::input`), and the checks, the simulation, the summary, the file split, the export review
/// and the backup read the same answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolRoles<'a> {
    /// The operation's tool (`tool`).
    pub main: &'a str,
    /// What its second tool is, for the kinds that have one.
    pub second: Second<'a>,
    /// A relief's detail tool (`rest`); `None` for every other kind.
    pub detail: Option<&'a str>,
}

/// An operation's second tool and what it does. Only the kinds below have one: a `tool2` or `rest` left over from another kind
/// (they are kept when the kind changes) names nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Second<'a> {
    /// The kind has no second tool, or none is chosen.
    None,
    /// A pocket's cleanup cutter for the corners and narrow parts (`rest`).
    Rest(&'a str),
    /// The flat end mill that clears a V-carve's floor (`tool2`). `clears` is false while no flat depth is set: the tool is chosen
    /// but the V-bit cuts everything.
    Clear { id: &'a str, clears: bool },
    /// The flat end mill that clears an inlay's or a plug's pocket (`tool2`).
    Flat(&'a str),
    /// The flat end mill that roughs a relief (`tool2`), whether or not roughing is on.
    Rough(&'a str),
}

impl<'a> Second<'a> {
    /// The tool id, whatever it does.
    pub fn id(self) -> Option<&'a str> {
        match self {
            Second::None => None,
            Second::Rest(id) | Second::Clear { id, .. } | Second::Flat(id) | Second::Rough(id) => {
                Some(id)
            }
        }
    }
}

impl<'a> ToolRoles<'a> {
    /// The roles of an operation with settings `p`.
    pub fn of(p: &'a OpParams) -> Self {
        let tool2 = p.tool2.as_deref();
        let rest = p.rest.as_deref();
        let second = match p.kind {
            OpKind::Pocket => rest.map(Second::Rest),
            OpKind::VCarve => tool2.map(|id| Second::Clear {
                id,
                clears: p.flat.is_some_and(|f| f > 1e-6),
            }),
            OpKind::Inlay | OpKind::Plug => tool2.map(Second::Flat),
            OpKind::Relief => tool2.map(Second::Rough),
            OpKind::Outside
            | OpKind::Inside
            | OpKind::Online
            | OpKind::Drill
            | OpKind::Bore
            | OpKind::Draw
            | OpKind::Photo
            | OpKind::Flute => None,
        }
        .unwrap_or(Second::None);
        ToolRoles {
            main: p.tool.as_str(),
            second,
            detail: if p.kind == OpKind::Relief { rest } else { None },
        }
    }

    /// The tool id `role` names, if the operation has that role.
    pub fn id(&self, role: ToolRole) -> Option<&'a str> {
        match role {
            ToolRole::Main => Some(self.main),
            ToolRole::Second => self.second.id(),
            ToolRole::Detail => self.detail,
        }
    }

    /// The flat end mill that clears a V-carve's floor ("Clear with"), when a flat depth puts it to work.
    pub fn flat_mill(&self) -> Option<&'a str> {
        match self.second {
            Second::Clear { id, clears: true } => Some(id),
            _ => None,
        }
    }

    /// Every tool id the operation cuts with or names in a role, in role order.
    pub fn ids(&self) -> impl Iterator<Item = &'a str> {
        let (main, second, detail) = (self.main, self.second.id(), self.detail);
        std::iter::once(main).chain(second).chain(detail)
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
        p.flat = Some(1.0);
        // (kind, second, detail): a `tool2` or `rest` the kind does not use (kept from another kind) names nothing
        let cases = [
            (OpKind::Outside, Second::None, None),
            (OpKind::Inside, Second::None, None),
            (OpKind::Online, Second::None, None),
            (OpKind::Pocket, Second::Rest("t3"), None),
            (
                OpKind::VCarve,
                Second::Clear {
                    id: "t2",
                    clears: true,
                },
                None,
            ),
            (OpKind::Drill, Second::None, None),
            (OpKind::Bore, Second::None, None),
            (OpKind::Inlay, Second::Flat("t2"), None),
            (OpKind::Plug, Second::Flat("t2"), None),
            (OpKind::Relief, Second::Rough("t2"), Some("t3")),
            (OpKind::Photo, Second::None, None),
            (OpKind::Flute, Second::None, None),
            (OpKind::Draw, Second::None, None),
        ];
        assert_eq!(cases.len(), OpKind::ALL.len(), "every kind is listed");
        for (kind, second, detail) in cases {
            p.kind = kind;
            let r = ToolRoles::of(&p);
            assert_eq!(
                (r.main, r.second, r.detail),
                ("t1", second, detail),
                "{kind:?}"
            );
            assert_eq!(ToolRole::Main.tool_id(&p), Some("t1"), "{kind:?}");
            assert_eq!(ToolRole::Second.tool_id(&p), second.id(), "{kind:?}");
            assert_eq!(ToolRole::Detail.tool_id(&p), detail, "{kind:?}");
            assert_eq!(
                r.ids().collect::<Vec<_>>(),
                std::iter::once("t1")
                    .chain(second.id())
                    .chain(detail)
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                r.flat_mill(),
                (kind == OpKind::VCarve).then_some("t2"),
                "{kind:?}"
            );
        }
        p.kind = OpKind::Relief;
        p.rest = None;
        p.tool2 = None;
        assert_eq!(ToolRole::Second.tool_id(&p), None);
        assert_eq!(ToolRole::Detail.tool_id(&p), None);
    }

    /// A V-carve's clearing tool is its second tool whether or not a flat depth is set (the strategy says to set one), but it is
    /// its flat mill only with a flat depth.
    #[test]
    fn a_v_carve_clears_with_its_second_tool_only_with_a_flat_depth() {
        let mut p = default_op_params("v");
        p.kind = OpKind::VCarve;
        p.tool2 = Some("f".into());
        for (flat, clears) in [
            (None, false),
            (Some(0.0), false),
            (Some(1e-7), false),
            (Some(0.5), true),
        ] {
            p.flat = flat;
            let r = ToolRoles::of(&p);
            assert_eq!(r.second, Second::Clear { id: "f", clears }, "{flat:?}");
            assert_eq!(r.id(ToolRole::Second), Some("f"));
            assert_eq!(r.flat_mill(), clears.then_some("f"));
        }
    }
}
