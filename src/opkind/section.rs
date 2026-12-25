//! The section of the operation inspector each setting sits in (workspace plan U3b, `docs/plans/workspace-layout.md`, "Operation
//! settings"). Every kind uses the same sections in the same order and leaves out what it does not have; [`section`] is the one place
//! that says where a setting goes, beside [`super::group`] (which says whether it is advanced: *Advanced* is a filter, not a section).
use super::{Card, Setting};
use crate::i18n::{n_, tr};

/// A section of the operation inspector, in the order it shows (the header above the body).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    /// The inspector's header: the operation's name and kind, and the preset it was made from.
    Header,
    /// What is cut: the shapes, the layers, a plug's separate piece.
    Shapes,
    /// With what: the tools and their feeds.
    Tool,
    /// How deep.
    Depth,
    /// How the cutter moves.
    Path,
    /// Entry and holding: how the cutter goes in and what holds the part.
    Entry,
    /// At the machine: an air cut, a pause afterwards.
    Machine,
}

impl Section {
    /// Every section, in the order it shows.
    pub const ALL: [Section; 7] = [
        Section::Header,
        Section::Shapes,
        Section::Tool,
        Section::Depth,
        Section::Path,
        Section::Entry,
        Section::Machine,
    ];

    /// The sections of the body (all but the header), in order: the ones that fold and show their values in one line when closed.
    pub const BODY: [Section; 6] = [
        Section::Shapes,
        Section::Tool,
        Section::Depth,
        Section::Path,
        Section::Entry,
        Section::Machine,
    ];

    /// The untranslated title (a key for `tr`).
    pub const fn label_key(self) -> &'static str {
        match self {
            Section::Header => n_("Operation"),
            Section::Shapes => n_("Shapes"),
            Section::Tool => n_("Tool"),
            Section::Depth => n_("Depth"),
            Section::Path => n_("Path"),
            Section::Entry => n_("Entry and holding"),
            Section::Machine => n_("At the machine"),
        }
    }

    /// The title, translated.
    pub fn label(self) -> &'static str {
        tr(self.label_key())
    }
}

/// The section a setting sits in, whatever the kind (a kind that lacks the setting does not show it: [`super::shows`]). A field within
/// a row sits where its row does ([`Setting::row`]).
///
/// This is the plan's recommended table (`docs/plans/workspace-layout.md`, "Operation settings"; its "Rough…, Finish…" are the relief
/// steps' rows, which also hold a photo V-carve's line spacing and direction). The one row it does not name, the bore's helix angle
/// (`BoreAngle`), is how the cutter moves down the hole, so *Path*, not *Entry* (where the helical entry of other kinds is). `Preset`
/// is in the [`Section::Header`].
pub const fn section(s: Setting) -> Section {
    use Section as X;
    use Setting as S;
    match s {
        S::Preset => X::Header,
        S::Shapes | S::Layers | S::Sheet | S::SheetStock => X::Shapes,
        S::Tool | S::Tool2 | S::Rest | S::Custom | S::Custom2 => X::Tool,
        S::CutThrough
        | S::ThroughOffset
        | S::Depth
        | S::PassDepth
        | S::Flat
        | S::FlatPass
        | S::VbitPass
        | S::Lift
        | S::FinishPass
        | S::Overrun => X::Depth,
        S::Dir
        | S::Corners
        | S::WallLeave
        | S::Fit
        | S::FlatStock
        | S::FlatCusp
        | S::Join
        | S::Hatch
        | S::HatchLines
        | S::HatchAngle
        | S::HatchGap
        | S::Repeat
        | S::Dwell
        | S::BoreAngle
        | S::ChamferSide
        | S::Rough
        | S::RoughStepover
        | S::RoughLeave
        | S::Finish
        | S::FinishStepover
        | S::FinishLines
        | S::DetailStepover
        | S::FluteProfile
        | S::FlutePattern
        | S::Clearing
        | S::Adaptive
        | S::Trochoidal
        | S::CornerSlow => X::Path,
        S::Ramp
        | S::Tabs
        | S::TabLayout
        | S::TabCount
        | S::TabWidth
        | S::TabHeight
        | S::Helix
        | S::HelixCircle
        | S::HelixAngle
        | S::Lead => X::Entry,
        S::Air | S::Pause => X::Machine,
    }
}

/// The section a setting is drawn in on a card of kind `card`: its own ([`section`]), except that a relief's two steps keep their own
/// bodies inside *Path*, their tools, feeds and pass depths with them. The relief's total depth stays in *Depth*.
pub fn section_on(card: Card, s: Setting) -> Section {
    let x = section(s);
    if card == Card::Relief && matches!(x, Section::Tool | Section::Depth) && s != Setting::Depth {
        Section::Path
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relief_keeps_its_steps_tools_and_pass_depths_in_path() {
        use Section as X;
        use Setting as S;
        for (s, relief, other) in [
            (S::Tool, X::Path, X::Tool),
            (S::Custom2, X::Path, X::Tool),
            (S::PassDepth, X::Path, X::Depth),
            (S::Depth, X::Depth, X::Depth),
            (S::Shapes, X::Shapes, X::Shapes),
            (S::Air, X::Machine, X::Machine),
        ] {
            assert_eq!(section_on(Card::Relief, s), relief, "{s:?}");
            for c in [Card::Cut, Card::Picture, Card::Flute] {
                assert_eq!(section_on(c, s), other, "{c:?} {s:?}");
            }
        }
    }

    #[test]
    fn every_row_has_one_section_and_every_section_a_row() {
        // `section` is a total function, so each row has exactly one; check the rows are distinct so none is counted twice
        let mut rows = Setting::ROWS.to_vec();
        rows.sort();
        rows.dedup();
        assert_eq!(rows.len(), Setting::ROWS.len(), "a row is listed twice");
        for x in Section::ALL {
            let n = Setting::ROWS.iter().filter(|&&s| section(s) == x).count();
            assert!(n > 0, "{x:?} has no row");
        }
        let total: usize = Section::ALL
            .iter()
            .map(|&x| Setting::ROWS.iter().filter(|&&s| section(s) == x).count())
            .sum();
        assert_eq!(total, Setting::ROWS.len());
        assert_eq!(
            Setting::ROWS
                .iter()
                .filter(|&&s| section(s) == Section::Header)
                .collect::<Vec<_>>(),
            [&Setting::Preset],
            "only the preset is in the header"
        );
    }

    #[test]
    fn a_field_sits_where_its_row_does() {
        for s in Setting::ALL {
            assert_eq!(section(s), section(s.row()), "{s:?}");
        }
    }

    #[test]
    fn the_sections_follow_the_plan_order() {
        assert_eq!(&Section::ALL[1..], &Section::BODY);
        let mut sorted = Section::ALL;
        sorted.sort();
        assert_eq!(sorted, Section::ALL, "ALL is in declaration order");
        let labels: Vec<&str> = Section::BODY.iter().map(|x| x.label_key()).collect();
        assert_eq!(
            labels,
            [
                "Shapes",
                "Tool",
                "Depth",
                "Path",
                "Entry and holding",
                "At the machine"
            ]
        );
    }

    #[test]
    fn the_plan_assignment() {
        use Section as X;
        use Setting as S;
        // every setting the plan's table names (docs/plans/workspace-layout.md, "Operation settings"), and the header's preset
        let table: [(X, &[S]); 7] = [
            (X::Header, &[S::Preset]),
            (X::Shapes, &[S::Shapes, S::Layers, S::Sheet, S::SheetStock]),
            (
                X::Tool,
                &[S::Tool, S::Tool2, S::Rest, S::Custom, S::Custom2],
            ),
            (
                X::Depth,
                &[
                    S::CutThrough,
                    S::Depth,
                    S::PassDepth,
                    S::Flat,
                    S::FlatPass,
                    S::VbitPass,
                    S::Lift,
                    S::FinishPass,
                    S::Overrun,
                ],
            ),
            (
                X::Path,
                &[
                    S::Dir,
                    S::ChamferSide,
                    S::Corners,
                    S::WallLeave,
                    S::Fit,
                    S::FlatStock,
                    S::FlatCusp,
                    S::Join,
                    S::Hatch,
                    S::HatchLines,
                    S::Repeat,
                    S::Dwell,
                    S::Rough,
                    S::RoughStepover,
                    S::RoughLeave,
                    S::Finish,
                    S::FinishStepover,
                    S::FinishLines,
                    S::DetailStepover,
                    S::FluteProfile,
                    S::FlutePattern,
                    S::Clearing,
                    S::Adaptive,
                    S::Trochoidal,
                    S::CornerSlow,
                ],
            ),
            (
                X::Entry,
                &[S::Ramp, S::Tabs, S::TabLayout, S::Helix, S::Lead],
            ),
            (X::Machine, &[S::Air, S::Pause]),
        ];
        for (x, rows) in table {
            for &s in rows {
                assert_eq!(section(s), x, "{s:?}");
            }
        }
        let named: usize = table.iter().map(|(_, r)| r.len()).sum();
        // the one row the plan leaves to this function
        assert_eq!(section(S::BoreAngle), X::Path);
        assert_eq!(named + 1, Setting::ROWS.len());
    }
}
