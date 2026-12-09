use std::{env, error::Error, hint::black_box, num::NonZeroUsize, time::Instant};

use pautinka_egui::{
    DefaultRenderer, Graph, Style,
    export::{ExportOptions, Exporter},
};
use pautinka_test_support::canvas::{Scene, SceneKind};

fn main() -> Result<(), Box<dyn Error>> {
    let frames = env::args()
        .nth(1)
        .map(|arg| arg.parse::<NonZeroUsize>())
        .transpose()?
        .map_or(9, NonZeroUsize::get);
    let mut csv = String::from(
        "nodes,labels,format,output_bytes,phase,samples,p50_ms,p95_ms,p99_ms,max_ms\n",
    );
    for nodes in [100, 1000] {
        let scene = Scene::new(SceneKind::Network, NonZeroUsize::new(nodes).unwrap());
        let exporter = Exporter::new(egui::FontDefinitions::default())?;
        let bounds = scene.bounds();
        let scale = (1440.0 / bounds.width()).min(1000.0 / bounds.height());
        for labels in [false, true] {
            let options = ExportOptions::new(scale, 0.0)?
                .with_region(bounds)?
                .with_labels(labels);
            for format in ["svg", "png"] {
                let export = || {
                    if format == "svg" {
                        exporter
                            .svg(&scene, &DefaultRenderer, &Style::default(), &options)
                            .map(|data| black_box(data).len())
                    } else {
                        exporter
                            .png(&scene, &DefaultRenderer, &Style::default(), &options, 1.0)
                            .map(|data| black_box(data).len())
                    }
                };
                for _ in 0..2 {
                    export()?;
                }
                let mut bytes = 0;
                let mut samples = Vec::with_capacity(frames);
                for _ in 0..frames {
                    let start = Instant::now();
                    bytes = export()?;
                    samples.push(start.elapsed());
                }
                pautinka_profiling::row(
                    &mut csv,
                    &format!("{nodes},{labels},{format},{bytes}"),
                    "export",
                    &mut samples,
                );
            }
        }
    }
    print!("{csv}");
    Ok(())
}
