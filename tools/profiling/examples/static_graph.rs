use std::{env, error::Error, num::NonZeroUsize};

use egui::{Pos2, Rect, Vec2};
use pautinka_egui::{Canvas, CrossingMode, Graph, GridOptions, RoutingMode};
use pautinka_stress::scene::{Load, Scene, SceneStyle, Topology};
use pautinka_test_support::cpu::CpuUiHarness;

fn main() -> Result<(), Box<dyn Error>> {
    let mut frames = None;
    let mut pointer = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--pointer" if !pointer => pointer = true,
            _ if frames.is_none() => frames = Some(arg.parse::<NonZeroUsize>()?),
            _ => return Err("Usage: static_graph [frames=120] [--pointer]".into()),
        }
    }
    let frames = frames.map_or(120, NonZeroUsize::get);
    // Конечная нагрузка growth_static: те же стадии роста сохраняют исходное размещение вершин.
    let mut scene = Scene::with_options(
        42,
        Load::new(1_000, 3)?,
        SceneStyle {
            routing: RoutingMode::Straight,
            ..SceneStyle::default()
        },
        Topology::MIXED,
    );
    while let Some(load) = scene.load().next_stage() {
        scene.reconfigure(load, Topology::MIXED);
    }
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0));
    let mut csv = String::from(
        "scene,nodes,edges,view,action,minimap,visible_nodes,visible_edges,shapes,vertices,phase,samples,p50_ms,p95_ms,p99_ms,max_ms\n",
    );
    #[cfg(feature = "count-allocations")]
    eprintln!("view,action,minimap,frame,allocations,bytes_total,bytes_current,bytes_max");
    for minimap in [false, true] {
        for local in [false, true] {
            for action in ["idle", "pan", "zoom"] {
                let mut canvas = Canvas::default();
                canvas.options.navigator.enabled = minimap;
                canvas.options.grid = Some(GridOptions::default());
                canvas.style.label_min_zoom = 0.6;
                canvas.style.crossings.mode = CrossingMode::None;
                let mut harness = CpuUiHarness::default();
                if pointer {
                    harness.frame(
                        viewport,
                        vec![egui::Event::PointerMoved(viewport.center())],
                        |_| {},
                    );
                }
                #[cfg(feature = "count-allocations")]
                let mut allocations = Vec::with_capacity(frames + 10);
                let mut frame = |canvas: &mut Canvas| {
                    let mut draw = || {
                        harness.frame(viewport, Vec::new(), |ui| {
                            egui::CentralPanel::default().show(ui, |ui| {
                                canvas.show(ui, &scene);
                            });
                        })
                    };
                    #[cfg(feature = "count-allocations")]
                    {
                        let mut sample = None;
                        allocations.push(allocation_counter::measure(|| sample = Some(draw())));
                        sample.unwrap()
                    }
                    #[cfg(not(feature = "count-allocations"))]
                    draw()
                };
                let mut warmup = Vec::with_capacity(10);
                for _ in 0..5 {
                    let sample = frame(&mut canvas);
                    warmup.push(sample.ui + sample.tessellation);
                }
                if local {
                    canvas.camera.zoom = 1.0;
                    canvas.camera.center = scene.node(scene.node_count() / 2).position;
                }
                for _ in 0..5 {
                    let sample = frame(&mut canvas);
                    warmup.push(sample.ui + sample.tessellation);
                }
                let samples = Vec::from_fn(frames, |index| {
                    match action {
                        "pan" => {
                            let direction = if index % 2 == 0 { 1.0 } else { -1.0 };
                            canvas.camera.center +=
                                Vec2::new(3.0, 1.0) * direction / canvas.camera.zoom;
                        }
                        "zoom" => canvas.camera.zoom_at(
                            viewport.center(),
                            if index % 2 == 0 { 1.02 } else { 1.0 / 1.02 },
                            viewport,
                        ),
                        _ => {}
                    }
                    frame(&mut canvas)
                });
                let last = samples.last().unwrap();
                let stats = canvas.stats();
                let view = if local { "local" } else { "fit" };
                let prefix = format!(
                    "static_graph,{},{},{view},{action},{minimap},{},{},{},{}",
                    scene.node_count(),
                    scene.edge_count(),
                    stats.node_candidates,
                    stats.edge_candidates,
                    last.shapes,
                    last.vertices,
                );
                pautinka_profiling::frame_rows(&mut csv, &prefix, "ui", &samples);
                pautinka_profiling::row(&mut csv, &prefix, "warmup_cpu_total", &mut warmup);
                #[cfg(feature = "count-allocations")]
                for (index, info) in allocations.into_iter().enumerate() {
                    eprintln!(
                        "{view},{action},{minimap},{index},{},{},{},{}",
                        info.count_total, info.bytes_total, info.bytes_current, info.bytes_max,
                    );
                }
            }
        }
    }
    print!("{csv}");
    Ok(())
}
