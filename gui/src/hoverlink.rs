//! Transient hover emphasis. Kept in the egui context, never in project or selection state.
use eframe::egui;
use patiocnc_core::ids::OperationId;
fn set(ctx: &egui::Context, key: &str, ids: Vec<OperationId>) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(key), (frame, ids)));
}
fn get(ctx: &egui::Context, key: &str) -> Vec<OperationId> {
    ctx.data(|d| d.get_temp::<(u64, Vec<OperationId>)>(egui::Id::unique(key)))
        .filter(|(frame, _)| ctx.cumulative_frame_nr().saturating_sub(*frame) <= 1)
        .map_or_else(Vec::new, |(_, ids)| ids)
}
pub fn operation(ctx: &egui::Context, id: Option<OperationId>) {
    set(ctx, "hover_operation", id.into_iter().collect());
}
/// The operation whose card the pointer is over, if any.
pub fn hovered_operation(ctx: &egui::Context) -> Option<OperationId> {
    get(ctx, "hover_operation").first().copied()
}
pub fn shape(ctx: &egui::Context, ids: Vec<OperationId>) {
    set(ctx, "hover_shape", ids);
}
pub fn ids(ctx: &egui::Context) -> Vec<OperationId> {
    let mut ids = get(ctx, "hover_operation");
    ids.extend(get(ctx, "hover_shape"));
    ids.sort_unstable();
    ids.dedup();
    ids
}
pub fn active(ctx: &egui::Context, id: OperationId) -> bool {
    get(ctx, "hover_operation").contains(&id) || get(ctx, "hover_shape").contains(&id)
}
/// Shapes (by index) the pointer is over in the object list: drawn emphasised on the canvas for this frame and the next.
pub fn loops(ctx: &egui::Context, shapes: Vec<usize>) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("hover_loops"), (frame, shapes)));
}
pub fn hovered_loops(ctx: &egui::Context) -> Vec<usize> {
    ctx.data(|d| d.get_temp::<(u64, Vec<usize>)>(egui::Id::unique("hover_loops")))
        .filter(|(frame, _)| ctx.cumulative_frame_nr().saturating_sub(*frame) <= 1)
        .map_or_else(Vec::new, |(_, s)| s)
}
/// Outlines to draw dashed on the canvas for this frame and the next: where shapes would go back to (the History window's preview).
pub fn ghosts(ctx: &egui::Context, shapes: Vec<patiocnc_core::model::LoopData>) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("hover_ghosts"), (frame, shapes)));
}
pub fn hovered_ghosts(ctx: &egui::Context) -> Vec<patiocnc_core::model::LoopData> {
    ctx.data(|d| {
        d.get_temp::<(u64, Vec<patiocnc_core::model::LoopData>)>(egui::Id::unique("hover_ghosts"))
    })
    .filter(|(frame, _)| ctx.cumulative_frame_nr().saturating_sub(*frame) <= 1)
    .map_or_else(Vec::new, |(_, s)| s)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emphasis_handles_shared_shapes_and_expires() {
        let ctx = egui::Context::default();
        shape(
            &ctx,
            vec![
                OperationId::from_wire(1).unwrap(),
                OperationId::from_wire(2).unwrap(),
            ],
        );
        assert!(
            active(&ctx, OperationId::from_wire(1).unwrap())
                && active(&ctx, OperationId::from_wire(2).unwrap())
        );
        assert!(!active(&ctx, OperationId::from_wire(3).unwrap()));
        operation(&ctx, Some(OperationId::from_wire(3).unwrap()));
        assert!(active(&ctx, OperationId::from_wire(3).unwrap()));
        for _ in 0..3 {
            let _ = crate::headless::run_pass(&ctx, Default::default(), |_| {});
        }
        assert!(
            !active(&ctx, OperationId::from_wire(1).unwrap())
                && !active(&ctx, OperationId::from_wire(3).unwrap())
        );
    }
}
