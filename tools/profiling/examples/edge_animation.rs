use std::{env, error::Error, num::NonZeroUsize};

use egui::{Pos2, Rect, Vec2};
use pautinka_egui::{
    Canvas, ConveyorOptions, CrossingMode, Edge, EdgeAnimation, ElementState, Graph, Renderer,
};
use pautinka_test_support::{
    canvas::{Scene, SceneKind},
    cpu::CpuUiHarness,
};

struct Effects(bool);

impl Renderer for Effects {
    fn edge_animation(&self, _: usize, _: Edge<'_>, _: ElementState) -> Option<EdgeAnimation> {
        self.0
            .then_some(EdgeAnimation::Conveyor(ConveyorOptions::default()))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let frames = env::args()
        .nth(1)
        .map(|arg| arg.parse::<NonZeroUsize>())
        .transpose()?
        .map_or(300, NonZeroUsize::get);
    let graph = Scene::new(SceneKind::Parallel, NonZeroUsize::new(1_000).unwrap());
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0));
    let mut csv = String::from(
        "mode,edges,visible,shapes,vertices,phase,frames,p50_ms,p95_ms,p99_ms,max_ms\n",
    );
    for (mode, renderer) in [("static", Effects(false)), ("conveyor", Effects(true))] {
        let mut canvas = Canvas::default();
        canvas.set_labels(false);
        canvas.style.crossings.mode = CrossingMode::None;
        canvas.options.lod.enabled = false;
        let mut harness = CpuUiHarness::default();
        let mut frame = || {
            harness.frame(viewport, Vec::new(), |ui| {
                canvas.show_with(ui, &graph, &renderer);
            })
        };
        for _ in 0..30 {
            frame();
        }
        let samples = Vec::from_fn(frames, |_| frame());
        let last = samples.last().unwrap();
        let prefix = format!(
            "{mode},{},{},{},{}",
            graph.edge_count(),
            canvas.stats().edge_candidates,
            last.shapes,
            last.vertices
        );
        pautinka_profiling::frame_rows(&mut csv, &prefix, "ui", &samples);
    }
    print!("{csv}");
    Ok(())
}
