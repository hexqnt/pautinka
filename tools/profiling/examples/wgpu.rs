use std::{
    env,
    error::Error,
    time::{Duration, Instant},
};

use egui_wgpu::wgpu;
use pautinka_egui::{
    Canvas, CrossingMode, DefaultRenderer, DetailLevel, Direction, Graph, RoutingMode,
};
use pautinka_profiling::gpu::{self, FORMAT, GpuUiHarness, SIZE};
use pautinka_stress::scene::{Load, Motion, Scene, SceneStyle, Topology};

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
    Labels { background: bool },
}

impl Mode {
    const fn label(self) -> &'static str {
        match self {
            Self::Wgpu => "gpu_shapes",
            Self::Labels { background: false } => "gpu_labels",
            Self::Labels { background: true } => "gpu_labels_background",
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
        (Some(arg), None) if arg == "--labels" => (
            &[
                (Action::Pan, 1_000),
                (Action::Pan, 5_000),
                (Action::LocalPan, 5_000),
            ],
            &[
                Mode::Wgpu,
                Mode::Labels { background: false },
                Mode::Labels { background: true },
            ],
        ),
        _ => return Err("Usage: wgpu [--compare-lod | --labels]".into()),
    };
    let (device, queue) = gpu::device()?;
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
    let mut csv = String::from(
        "scene,nodes,edges,renderer,callbacks,phase,samples,p50_ms,p95_ms,p99_ms,max_ms\n",
    );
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
    let mut harness = GpuUiHarness::new(device);
    let viewport = gpu::viewport();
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
    canvas.set_labels(matches!(mode, Mode::Labels { .. }));
    canvas.style.label_min_zoom = 0.0;
    if matches!(mode, Mode::Labels { background: true }) {
        canvas.style.label.background =
            pautinka_egui::LabelBackground::new(2.0, egui::Color32::BLACK);
    }
    canvas.options.lod.enabled = matches!(mode, Mode::CompareLod { enabled: true });
    canvas.options.navigator.enabled = false;
    canvas.style.crossings.mode = CrossingMode::None;
    let mut frame_times = Vec::with_capacity(SAMPLES);
    let mut cpu_times = Vec::with_capacity(SAMPLES);
    let mut tessellation_times = Vec::with_capacity(SAMPLES);
    let mut detail = DetailLevel::Full;
    let mut callbacks = 0;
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
        let output = harness.ui.run(viewport, Vec::new(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let response = canvas.show_with(ui, &scene, &DefaultRenderer);
                assert!(
                    response.error.is_none(),
                    "Cannot render the benchmark scene"
                );
                detail = response.detail;
            });
        });
        callbacks = output
            .shapes
            .iter()
            .filter(|shape| matches!(shape.shape, egui::Shape::Callback(_)))
            .count();
        let sample = harness.submit(device, queue, output, Some(target), start)?;
        if frame == WARMUP {
            assert!(
                sample.has_callback,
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
            frame_times.push(sample.complete);
            cpu_times.push(sample.submit);
            tessellation_times.push(sample.tessellation);
        }
    }
    let prefix = format!(
        "{},{nodes},{},{},{callbacks}",
        action.label(),
        scene.edge_count(),
        mode.label()
    );
    pautinka_profiling::row(csv, &prefix, "complete", &mut frame_times);
    pautinka_profiling::row(csv, &prefix, "submit", &mut cpu_times);
    pautinka_profiling::row(csv, &prefix, "tessellation", &mut tessellation_times);
    Ok(())
}
