use std::{env, error::Error, num::NonZeroUsize};

use egui::{Pos2, Rect, UiBuilder, Vec2};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use pautinka_egui::{Canvas, CrossingMode, geometry_probe::wgpu_storage};
use pautinka_test_support::{
    canvas::{Scene, SceneKind},
    cpu::CpuUiHarness,
};

fn main() -> Result<(), Box<dyn Error>> {
    let check = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--check" => true,
        _ => return Err("Usage: wgpu_memory [--check]".into()),
    };
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
    eprintln!(
        "{} ({:?})",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    let options = RendererOptions::default();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut renderer = Renderer::new(&device, format, options);
    let mut harness = CpuUiHarness::default();
    pautinka_egui::wgpu::install(harness.context(), &device, format, &options);
    let screen = ScreenDescriptor {
        size_in_pixels: [1440, 1000],
        pixels_per_point: 1.0,
    };
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0));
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
            let mut output = harness.run(viewport, Vec::new(), |ui| {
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
            let jobs = harness
                .context()
                .tessellate(output.shapes, output.pixels_per_point);
            for (id, deltas) in &output.textures_delta.set {
                for delta in deltas {
                    renderer.update_texture(&device, &queue, *id, delta);
                }
            }
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            // prepare/finish_prepare достаточно для выделения и загрузки буферов; растеризация здесь не измеряется.
            let extra = renderer.update_buffers(&device, &queue, &mut encoder, &jobs, &screen);
            let submission = queue.submit(extra.into_iter().chain([encoder.finish()]));
            device.poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })?;
            for id in &output.textures_delta.free {
                renderer.free_texture(id);
            }
            output.textures_delta.clear();
            let storage = wgpu_storage(&renderer);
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
