use std::{env, error::Error, num::NonZeroUsize};

use egui::{Color32, Pos2, Rect, Vec2};
use pautinka_egui::{Canvas, CrossingMode, Graph, LabelBackground, LabelHalo, Renderer};
use pautinka_test_support::{
    canvas::{Scene, SceneKind},
    cpu::CpuUiHarness,
};

struct Labels(Vec<String>);

impl Renderer for Labels {
    fn edge_label(&self, index: usize) -> Option<&str> {
        Some(&self.0[index])
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let frames = env::args().nth(1).map_or(Ok(120), |value| {
        value.parse::<NonZeroUsize>().map(NonZeroUsize::get)
    })?;
    let scene = Scene::new(SceneKind::Straight, NonZeroUsize::new(1_000).unwrap());
    let renderer = Labels(
        (0..scene.edge_count())
            .map(|i| format!("Edge {i}"))
            .collect(),
    );
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0));
    let mut csv = String::from(
        "local,background,halo,changing_color,shapes,vertices,phase,samples,p50_ms,p95_ms,p99_ms,max_ms\n",
    );
    for background in [false, true] {
        for local in [false, true] {
            for halo in [false, true] {
                for changing_color in [false, true] {
                    let mut canvas = Canvas::default();
                    canvas.options.navigator.enabled = false;
                    canvas.options.lod.enabled = false;
                    canvas.style.crossings.mode = CrossingMode::None;
                    canvas.style.label_min_zoom = 0.0;
                    canvas.style.label.background =
                        background.then(|| LabelBackground::new(2.0, Color32::BLACK).unwrap());
                    canvas.style.label.halo =
                        halo.then(|| LabelHalo::new(1.0, Color32::BLACK).unwrap());
                    let mut harness = CpuUiHarness::default();
                    let mut frame = |canvas: &mut Canvas| {
                        harness.frame(viewport, Vec::new(), |ui| {
                            canvas.show_with(ui, &scene, &renderer);
                        })
                    };
                    for _ in 0..5 {
                        frame(&mut canvas);
                    }
                    if local {
                        canvas.camera.zoom = 1.0;
                        canvas.camera.center = scene.node(scene.node_count() / 2).position;
                    }
                    for _ in 0..5 {
                        frame(&mut canvas);
                    }
                    let samples = Vec::from_fn(frames, |index| {
                        if changing_color {
                            let red = (index % 256) as u8;
                            canvas.style.label.color = Color32::from_rgb(red, 180, 220);
                        }
                        frame(&mut canvas)
                    });
                    let last = samples.last().unwrap();
                    pautinka_profiling::frame_rows(
                        &mut csv,
                        &format!(
                            "{local},{background},{halo},{changing_color},{},{}",
                            last.shapes, last.vertices
                        ),
                        "ui",
                        &samples,
                    );
                }
            }
        }
    }
    print!("{csv}");
    Ok(())
}
