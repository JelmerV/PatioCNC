//! One egui pass without a window, for tests and headless checks. Since egui 0.33 a `FullOutput` dropped with texture changes
//! nobody painted panics in a debug build; no painter takes them here, so they are dropped on purpose.
use eframe::egui;

/// `Context::run_ui`, with the texture changes cleared.
pub(crate) fn run_ui(
    ctx: &egui::Context,
    input: egui::RawInput,
    run_ui: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut out = ctx.run_ui(input, run_ui);
    out.textures_delta.clear();
    out
}

/// `Context::run_pass`, with the texture changes cleared.
pub(crate) fn run_pass(
    ctx: &egui::Context,
    input: egui::RawInput,
    run_pass: impl FnMut(&egui::Context),
) -> egui::FullOutput {
    let mut out = ctx.run_pass(input, run_pass);
    out.textures_delta.clear();
    out
}
