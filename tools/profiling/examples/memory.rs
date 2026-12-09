use std::{env, error::Error, num::NonZeroUsize, time::Instant};

use pautinka_egui::{Canvas, CrossingMode};
use pautinka_test_support::canvas::{Scene, SceneKind};

fn main() -> Result<(), Box<dyn Error>> {
    let check = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--check" => true,
        _ => return Err("Usage: memory [--check]".into()),
    };
    println!("scene,nodes,spatial_cache_bytes,crossing_entries,crossing_bytes,prepare_ms");
    for (kind, large) in [(SceneKind::Straight, 100_000), (SceneKind::Network, 10_000)] {
        let mut canvas = Canvas::default();
        if kind == SceneKind::Straight {
            canvas.style.crossings.mode = CrossingMode::None;
        }
        let mut large_bytes = [0; 2];
        for nodes in [large, 100, large, 100] {
            let scene = Scene::new(kind, NonZeroUsize::new(nodes).unwrap());
            let start = Instant::now();
            canvas.prepare(&scene)?;
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let stats = canvas.stats();
            println!(
                "{kind},{nodes},{},{},{},{ms:.6}",
                stats.spatial_cache_bytes, stats.crossing_entries, stats.crossing_bytes
            );
            let bytes = [stats.spatial_cache_bytes, stats.crossing_bytes];
            if nodes == large {
                large_bytes = bytes;
            } else if check {
                for (bytes, large) in bytes.into_iter().zip(large_bytes) {
                    assert!(
                        large == 0 || bytes < large / 4,
                        "Oversized CPU caches must be released"
                    );
                }
            }
        }
    }
    Ok(())
}
