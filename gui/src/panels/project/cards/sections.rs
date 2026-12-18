//! The sections of an operation card (workspace plan U3b, `docs/plans/workspace-layout.md`, "Operation settings"): the body is
//! drawn in the order of `opkind::Section::BODY` (Shapes, Tool, Depth, Path, Entry and holding, At the machine), each with its
//! heading when it has rows. Which section a setting sits in is the core's (`opkind::section`); this file only says which of them
//! have a row on this card.

use eframe::egui::Ui;
use patiocnc_core::model::{OpParams, Tool};
use patiocnc_core::opkind::{self, Card, Section, Setting};

use super::super::row_on;

/// The section a setting is drawn in on the card of `p`: its own (`opkind::section`), except that a relief's two steps keep
/// their own bodies inside *Path* (their tools, feeds and pass depths with them).
pub(super) fn drawn_in(p: &OpParams, s: Setting) -> Section {
    let x = opkind::section(s);
    if p.kind.card() == Card::Relief
        && matches!(x, Section::Tool | Section::Depth)
        && s != Setting::Depth
    {
        Section::Path
    } else {
        x
    }
}

/// Whether the card of `p` has a row in section `x`, with *Advanced options* `adv`. *Shapes* always has the type.
pub(super) fn has(p: &OpParams, tools: &[Tool], adv: bool, x: Section) -> bool {
    x == Section::Shapes
        || Setting::ROWS
            .into_iter()
            .any(|s| drawn_in(p, s) == x && row_on(p, s, tools, adv))
}

/// Draws the heading of section `x` when the card has rows in it; returns whether it has. `first` is the first heading drawn.
pub(super) fn heading(
    ui: &mut Ui,
    p: &OpParams,
    tools: &[Tool],
    adv: bool,
    x: Section,
    first: &mut bool,
) -> bool {
    if !has(p, tools, adv, x) {
        return false;
    }
    crate::fields::row::heading(ui, x.label(), *first);
    *first = false;
    #[cfg(test)]
    super::HEADINGS.with(|h| h.borrow_mut().push(x));
    true
}
