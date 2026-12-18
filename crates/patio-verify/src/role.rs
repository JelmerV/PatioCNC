//! Which of an operation's tools cuts: its main tool, its second tool or its detail tool.
//!
//! Plain neutral data shared by the move record (`moves`), simulation, checks, and replay without
//! depending on project or operation types.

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_role_has_its_own_slot() {
        assert_eq!(ToolRole::ALL.map(ToolRole::index), [0, 1, 2]);
        assert_eq!(ToolRole::default(), ToolRole::Main);
        // one byte, like the flags it replaces in the move record
        assert_eq!(std::mem::size_of::<ToolRole>(), 1);
        assert_eq!(std::mem::size_of::<Option<ToolRole>>(), 1);
    }
}
