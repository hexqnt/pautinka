pub mod canvas;
pub mod cpu;
pub mod probe;

#[cfg(feature = "ui-tests")]
pub fn harness<State>(size: egui::Vec2) -> egui_kittest::HarnessBuilder<State> {
    egui_kittest::Harness::builder()
        .with_context_setup(probe::install)
        .with_size(size)
}
