use std::{env, error::Error, num::NonZeroUsize};

use egui::{Pos2, Rect, Vec2};
use pautinka_egui::{Canvas, CrossingMode, labels::LabelLayoutOptions};
use pautinka_test_support::{
    canvas::{Scene, SceneKind},
    cpu::CpuUiHarness,
};

fn main() -> Result<(), Box<dyn Error>> {
    let frames = env::args()
        .nth(1)
        .map_or(Ok(60), |s| s.parse::<NonZeroUsize>().map(NonZeroUsize::get))?;
    let scene = Scene::new(SceneKind::Straight, NonZeroUsize::new(1_000).unwrap());
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1_440.0, 1_000.0));
    let mut csv = String::from("budget,moving,placed,phase,samples,p50_ms,p95_ms,p99_ms,max_ms\n");
    for budget in [20, 1_000] {
        for moving in [false, true] {
            let mut canvas = Canvas::default();
            canvas.options.navigator.enabled = false;
            canvas.options.lod.enabled = false;
            canvas.style.crossings.mode = CrossingMode::None;
            canvas.style.label_min_zoom = 0.0;
            canvas.options.labels = Some(LabelLayoutOptions {
                max_labels: budget,
                ..Default::default()
            });
            let mut harness = CpuUiHarness::default();
            let mut draw = |canvas: &mut Canvas| {
                harness.frame(viewport, Vec::new(), |ui| {
                    canvas.show(ui, &scene);
                })
            };
            for _ in 0..10 {
                draw(&mut canvas);
            }
            #[cfg(feature = "count-allocations")]
            if !moving {
                let info = allocation_counter::measure(|| {
                    draw(&mut canvas);
                });
                eprintln!(
                    "budget={budget} idle allocations={} bytes={}",
                    info.count_total, info.bytes_total
                );
            }
            let samples = Vec::from_fn(frames, |i| {
                if moving {
                    canvas.camera.center.x += if i.is_multiple_of(2) { 3.0 } else { -3.0 };
                }
                draw(&mut canvas)
            });
            pautinka_profiling::frame_rows(
                &mut csv,
                &format!("{budget},{moving},{}", canvas.node_labels().len()),
                "ui",
                &samples,
            );
        }
    }
    print!("{csv}");
    Ok(())
}
