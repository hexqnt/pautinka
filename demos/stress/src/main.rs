#[path = "../../support.rs"]
mod support;

#[cfg(not(target_arch = "wasm32"))]
mod native;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    support::run_web(|| {
        (
            pautinka_stress::Demo::default,
            "Unable to start the demo. Enable WebGPU or WebGL2 and reload the page.",
        )
    });
}
