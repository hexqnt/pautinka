#[path = "../../support.rs"]
mod support;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let demo = pautinka_demo::Demo::default();
    eframe::run_native(
        demo.language().app_title(),
        support::native_options(),
        support::app_creator(move || demo),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    support::run_web(|| {
        let demo = pautinka_demo::Demo::default();
        let error = match demo.language() {
            pautinka_demo::Language::English => {
                "Unable to start the demo. Enable WebGPU or WebGL2 and reload the page."
            }
            pautinka_demo::Language::Russian => {
                "Не удалось запустить демо. Включите WebGPU или WebGL2 и перезагрузите страницу."
            }
        };
        (move || demo, error)
    });
}
