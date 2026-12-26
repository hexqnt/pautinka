# pautinka-egui

[English](README.md) · [Русский](README.ru.md)

An interactive `egui` canvas for network diagrams. Implement `Graph` for your data; your application owns layout, routes and editing history. Geometry lives in [pautinka-core](../pautinka-core).

## Getting started

The canvas requires wgpu. Use these dependencies for an `eframe` application.

```sh
cargo add pautinka-egui
cargo add egui@0.38
cargo add eframe@0.38 --no-default-features --features wgpu,wayland,x11
```

Keep `egui` and `eframe` on the compatible release line specified in Pautinka’s [workspace dependencies](../../Cargo.toml).

Select `eframe::Renderer::Wgpu` in `NativeOptions` or `WebOptions` and configure the canvas in the app creation callback before the first frame.

```rust
# fn configure_canvas(cc: &eframe::CreationContext<'_>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
let state = cc.wgpu_render_state.as_ref().ok_or("Expected the wgpu render state")?;
pautinka_egui::wgpu::install_default(&cc.egui_ctx, state);
# Ok(())
# }
```

Keep a `Canvas` between frames and prepare routes when data changes.

```rust
use pautinka_egui::{Canvas, Graph, InteractionOptions};

fn network_ui(ui: &mut egui::Ui, canvas: &mut Canvas, graph: &dyn Graph) {
    canvas.options.interaction = InteractionOptions::read_only();
    if let Err(error) = canvas.try_show(ui, graph) {
        eprintln!("Cannot display network: {error}");
    }
}
```

## Features and examples

Selection and dragging, groups, custom rendering, labels, animated edges, crossing bridges, minimap, grids and snapping.

Run: `cargo run -p pautinka-egui --example <name>`.

| Example                          | Demonstrates                        |
| -------------------------------- | ----------------------------------- |
| [basic](examples/basic.rs)       | Routing and camera                  |
| [custom](examples/custom.rs)     | Ports, styling and animations       |
| [shapes](examples/shapes.rs)     | Node shapes                         |
| [editing](examples/editing.rs)   | Moving nodes, cancellation and Undo |
| [petgraph](examples/petgraph.rs) | Adapting a `StableDiGraph`          |
| [groups](examples/groups.rs)     | Nested groups                       |
| [labels](examples/labels.rs)     | Automatic labels                    |

Drag the background to pan, scroll/pinch to zoom, Home to fit. Ctrl/Command + click toggles selection, Shift + drag selects a region, Escape cancels a gesture.

## Integration

- `Graph` uses dense indices and stable IDs. Update topology, geometry and appearance revisions for the corresponding changes; cache routes and bounds outside rendering.
- Apply `CanvasEvent`s before the next show. Node positions are absolute; group deltas are offsets from gesture start. Keep a snapshot for cancellation.
- Call `show` on each egui frame and `Canvas::reset` when switching documents. Use separate `ui.push_id` scopes for multiple canvases. After external changes, update the graph revision and request a repaint; static canvases need no continuous repaint.
- Custom `Renderer` bounds and hit-testing must match drawing and include screen margins. Use `Graph::geometry_changes` for local updates and `PreparedGraph` for worker-thread preparation.
- Submit geometry through `GeometryPainter` and labels through `LabelStyle::draw` / `draw_galley`. Label backgrounds, text and overlay effects follow geometry; export preserves this order. Call `flush_labels()` before inserting `egui()` content above labels. Use `wgpu::install` for custom MSAA/depth settings.

Routing does not avoid obstacles; geometry uses `f32`. See the [API documentation](https://docs.rs/pautinka-egui) for snapping, labels, animations and pings.

## SVG and PNG export

Enable `svg` for SVG or `png` for both formats. Export works without a window or GPU, returns data for the application to save, and omits controls, selection and animations. Custom drawing must use supported `Geometry` and text.

```sh
cargo run -p pautinka-egui --features png --example export -- /tmp/pautinka-export
```

See the [export example](examples/export.rs) and `export::Exporter` in the API documentation. The facade crate `pautinka` forwards these features.
