use std::{
    env,
    error::Error,
    time::{Duration, Instant},
};

use egui::{Pos2, Rect, Vec2};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use pautinka_egui::{
    Canvas, CrossingMode, DefaultRenderer, DetailLevel, Direction, Graph, RoutingMode,
};
use pautinka_stress::scene::{Load, Motion, Scene, SceneStyle, Topology};
use pautinka_test_support::cpu::CpuUiHarness;

const SIZE: [u32; 2] = [1440, 1000];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const WARMUP: usize = 15;
const SAMPLES: usize = 120;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Moving,
    Pan,
    LocalPan,
}

impl Action {
    const fn label(self) -> &'static str {
        match self {
            Self::Moving => "moving",
            Self::Pan => "pan",
            Self::LocalPan => "local_pan",
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Wgpu,
    CompareLod { enabled: bool },
}

impl Mode {
    const fn label(self) -> &'static str {
        match self {
            Self::Wgpu => "gpu_shapes",
            Self::CompareLod { enabled: false } => "gpu_lod_off",
            Self::CompareLod { enabled: true } => "gpu_lod_on",
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let (scenarios, modes): (&[(Action, usize)], &[Mode]) = match (args.next(), args.next()) {
        (None, _) => (
            &[
                (Action::Moving, 1_000),
                (Action::Moving, 5_000),
                (Action::Moving, 20_000),
                (Action::Pan, 20_000),
                (Action::LocalPan, 20_000),
            ],
            &[Mode::Wgpu],
        ),
        (Some(arg), None) if arg == "--compare-lod" => (
            &[(Action::Pan, 20_000), (Action::LocalPan, 20_000)],
            &[
                Mode::CompareLod { enabled: false },
                Mode::CompareLod { enabled: true },
            ],
        ),
        _ => return Err("Usage: wgpu [--compare-lod]".into()),
    };
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    let info = adapter.get_info();
    eprintln!("{} ({:?})", info.name, info.backend);
    let extent = wgpu::Extent3d {
        width: SIZE[0],
        height: SIZE[1],
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Pautinka profiling target"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut csv =
        String::from("scene,nodes,edges,renderer,phase,samples,p50_ms,p95_ms,p99_ms,max_ms\n");
    for &(action, nodes) in scenarios {
        for &mode in modes {
            samples(&device, &queue, &target, action, nodes, mode, &mut csv)?;
        }
    }
    print!("{csv}");
    Ok(())
}

fn samples(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &wgpu::TextureView,
    action: Action,
    nodes: usize,
    mode: Mode,
    csv: &mut String,
) -> Result<(), Box<dyn Error>> {
    let options = RendererOptions::default();
    let mut renderer = Renderer::new(device, FORMAT, options);
    let mut harness = CpuUiHarness::default();
    pautinka_egui::wgpu::install(harness.context(), device, FORMAT, &options);
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(SIZE[0] as f32, SIZE[1] as f32));
    let screen = ScreenDescriptor {
        size_in_pixels: SIZE,
        pixels_per_point: 1.0,
    };
    let step = Duration::from_secs_f64(1.0 / 60.0);
    let mut style = SceneStyle::default();
    if action != Action::Moving {
        style.routing = RoutingMode::Straight;
    }
    if matches!(mode, Mode::CompareLod { .. }) {
        style.direction = Direction::Both;
    }
    let mut scene = Scene::with_options(42, Load::new(nodes, 3.0)?, style, Topology::default());
    let mut canvas = Canvas::default();
    canvas.set_labels(false);
    canvas.options.lod.enabled = matches!(mode, Mode::CompareLod { enabled: true });
    canvas.options.navigator.enabled = false;
    canvas.style.crossings.mode = CrossingMode::None;
    let mut frame_times = Vec::with_capacity(SAMPLES);
    let mut cpu_times = Vec::with_capacity(SAMPLES);
    let mut tessellation_times = Vec::with_capacity(SAMPLES);
    let mut detail = DetailLevel::Full;
    for frame in 0..WARMUP + SAMPLES {
        let start = Instant::now();
        if action == Action::Moving {
            scene.advance(step, Motion::default());
            canvas.prepare(&scene)?;
        } else if frame >= 2 {
            if action == Action::LocalPan && frame == 2 {
                canvas.camera.center = scene.node(nodes / 2).position;
                canvas.camera.zoom = 1.0;
            }
            canvas.camera.center.x += if frame % 2 == 0 { 3.0 } else { -3.0 } / canvas.camera.zoom;
        }
        let mut output = harness.run(viewport, Vec::new(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let response = canvas.show_with(ui, &scene, &DefaultRenderer);
                assert!(
                    response.error.is_none(),
                    "Cannot render the benchmark scene"
                );
                detail = response.detail;
            });
        });
        let tessellation = Instant::now();
        let jobs = harness
            .context()
            .tessellate(output.shapes, output.pixels_per_point);
        let tessellation = tessellation.elapsed();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(device, queue, *id, delta);
            }
        }
        let extra = renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        let submission = queue.submit(extra.into_iter().chain([encoder.finish()]));
        let cpu = start.elapsed();
        device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })?;
        let total = start.elapsed();
        for id in &output.textures_delta.free {
            renderer.free_texture(id);
        }
        output.textures_delta.clear();
        if frame == WARMUP {
            let has_callback = jobs
                .iter()
                .any(|job| matches!(job.primitive, egui::epaint::Primitive::Callback(_)));
            assert!(
                has_callback,
                "Missing wgpu batch for {} with {nodes} nodes",
                action.label()
            );
            let expected = if canvas.options.lod.enabled && action == Action::Pan {
                DetailLevel::Overview
            } else {
                DetailLevel::Full
            };
            assert_eq!(detail, expected, "Wrong LOD for {}", action.label());
        }
        if frame >= WARMUP {
            frame_times.push(total);
            cpu_times.push(cpu);
            tessellation_times.push(tessellation);
        }
    }
    let prefix = format!(
        "{},{nodes},{},{}",
        action.label(),
        scene.edge_count(),
        mode.label()
    );
    pautinka_profiling::row(csv, &prefix, "complete", &mut frame_times);
    pautinka_profiling::row(csv, &prefix, "submit", &mut cpu_times);
    pautinka_profiling::row(csv, &prefix, "tessellation", &mut tessellation_times);
    Ok(())
}
