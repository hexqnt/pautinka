pub fn app_creator<'a, App: eframe::App + 'static>(
    create: impl FnOnce() -> App + 'a,
) -> eframe::AppCreator<'a> {
    Box::new(move |cc| {
        let state = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("Expected the wgpu render state")?;
        pautinka::egui::wgpu::install_default(&cc.egui_ctx, state);
        Ok(Box::new(create()))
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn native_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 960.0])
            .with_min_inner_size([360.0, 480.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    }
}

#[cfg(target_arch = "wasm32")]
pub fn run_web<App, Create>(prepare: impl FnOnce() -> (Create, &'static str) + 'static)
where
    App: eframe::App + 'static,
    Create: FnOnce() -> App + 'static,
{
    use wasm_bindgen::JsCast as _;

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("Browser window is required")
            .document()
            .expect("Browser document is required");
        let canvas = document
            .get_element_by_id("pautinka")
            .expect("Canvas element is required")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("Element must be a canvas");
        let (create, error) = prepare();
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions {
                    renderer: eframe::Renderer::Wgpu,
                    ..Default::default()
                },
                app_creator(create),
            )
            .await;
        if let Some(loading) = document.get_element_by_id("loading") {
            if result.is_ok() {
                loading.remove();
            } else {
                loading.set_text_content(Some(error));
            }
        }
    });
}
