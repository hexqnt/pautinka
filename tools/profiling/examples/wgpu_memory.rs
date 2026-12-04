use std::{env, error::Error, num::NonZeroUsize, time::Instant};

use egui::UiBuilder;
use pautinka_egui::{Canvas, CrossingMode, geometry_probe::wgpu_storage};
use pautinka_profiling::gpu::{self, GpuUiHarness};
use pautinka_test_support::canvas::{Scene, SceneKind};

fn main() -> Result<(), Box<dyn Error>> {
    let check = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--check" => true,
        _ => return Err("Usage: wgpu_memory [--check]".into()),
    };
    let (device, queue) = gpu::device()?;
    let mut harness = GpuUiHarness::new(&device);
    let viewport = gpu::viewport();
    let mut canvases: [Canvas; 4] = std::array::from_fn(|_| {
        let mut canvas = Canvas::default();
        canvas.set_labels(false);
        canvas.options.navigator.enabled = false;
        canvas.options.lod.enabled = false;
        canvas.style.crossings.mode = CrossingMode::None;
        canvas
    });
    let mut large_bytes = 0;
    println!("stage,frame,nodes,canvases,slots,instance_buffer_bytes");
    for (stage, nodes, count) in [
        ("large", 20_000, 4),
        ("small", 100, 4),
        ("one_canvas", 100, 1),
        ("regrown", 20_000, 1),
        ("small_again", 100, 1),
    ] {
        let scene = Scene::new(SceneKind::Straight, NonZeroUsize::new(nodes).unwrap());
        for canvas in &mut canvases {
            canvas.camera.fit = true;
        }
        for frame in 0..4 {
            let start = Instant::now();
            let output = harness.ui.run(viewport, Vec::new(), |ui| {
                for (index, canvas) in canvases[..count].iter_mut().enumerate() {
                    let mut child =
                        ui.new_child(UiBuilder::new().id_salt(index).max_rect(viewport));
                    let response =
                        canvas.show_with(&mut child, &scene, &pautinka_egui::DefaultRenderer);
                    assert!(
                        response.error.is_none(),
                        "Cannot prepare the benchmark scene"
                    );
                }
            });
            harness.submit(&device, &queue, output, None, start)?;
            let storage = wgpu_storage(&harness.renderer);
            println!(
                "{stage},{frame},{nodes},{count},{},{}",
                storage.slots, storage.bytes
            );
            if stage == "large" {
                large_bytes = storage.bytes;
            } else if check && frame > 0 {
                assert_eq!(storage.slots, count, "Unused canvas slots must be released");
                if nodes == 100 {
                    assert!(
                        storage.bytes < large_bytes / 4,
                        "Oversized buffers must be released"
                    );
                }
            }
        }
    }
    Ok(())
}
