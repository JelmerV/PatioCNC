//! What an operation's card says about the depth that is set, before there is a program to check.
use super::{shows, supports_through, Setting};
use crate::model::OpParams;

/// How far below the stock a cut that is meant to go through it may reach before it is too much for the table (mm): a through cut
/// needs 0.1 to 0.3 mm (`checks::Kind::Spoilboard`).
const THROUGH_REACH: f64 = 0.5;

/// Whether the depth set for the operation goes too far below a stock of `stock_t` mm. A depth that was typed must not pass the
/// bottom at all; *Cut through* has an offset for that. A pen has no such depth, and a chamfer's is its width.
pub fn too_deep_for_stock(p: &OpParams, stock_t: f64) -> bool {
    if p.kind.is_pen() || shows(p.kind, Setting::Overrun, p) {
        return false;
    }
    let through = p.through && supports_through(p.kind);
    let reach = if through { THROUGH_REACH } else { 0.0 };
    p.effective_depth(stock_t) > stock_t + reach + 1e-6
}
