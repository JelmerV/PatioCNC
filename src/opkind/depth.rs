//! What an operation's card says about the depth that is set, before there is a program to check.
use super::{shows, Setting};
use crate::checks::into_table;
use crate::model::OpParams;

/// Whether the depth set for the operation, typed or with *Cut through* and its offset, goes too far below a stock of `stock_t` mm: by
/// the limit of the generator's note and of the check of the program. A pen has no such depth, and a chamfer's is its width.
pub fn too_deep_for_stock(p: &OpParams, stock_t: f64) -> bool {
    if p.kind.is_pen() || shows(p.kind, Setting::Overrun, p) {
        return false;
    }
    into_table(p.effective_depth(stock_t), stock_t)
}
