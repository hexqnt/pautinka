# pautinka-egui

[English](README.md) · [Русский](README.ru.md)

An interactive `egui` canvas for network diagrams. Implement `Graph` for your data: the widget borrows labels and paths, while your application owns layout, routes and editing history. Shared geometry and routing live in [pautinka-core](../pautinka-core).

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

Selection, dragging, nested groups, custom rendering, labels, animated edges, crossing gaps/bridges, minimap, grids and snapping. Picking and culling use incremental spatial caches; SVG/PNG export needs no window or GPU.

Run any example with `cargo run -p pautinka-egui --example <name>`:

| Example | Demonstrates |
| --- | --- |
| [basic](examples/basic.rs) | Routing and camera controls |
| [custom](examples/custom.rs) | Equipment symbols, ports and styled connections |
| [shapes](examples/shapes.rs) | Node shapes and contour-based connections |
| [editing](examples/editing.rs) | Moving selected nodes, cancellation and Undo |
| [petgraph](examples/petgraph.rs) | Adapting a sparse `StableDiGraph` |
| [groups](examples/groups.rs) | Nested groups, dragging and collapsed views |
| [labels](examples/labels.rs) | Automatic label placement |

Drag the background to pan, scroll/pinch to zoom, double-click or Home to fit. Ctrl/Command + click toggles selection; Shift + drag selects a region. Arrows navigate, Ctrl/Command + A selects all, F focuses selection, and Escape cancels the gesture or clears selection.

## Integration

- `Graph` uses dense indices and stable IDs. Increment topology revision for insertion/deletion/reordering, geometry revision for positions/routes/bounds, and appearance revision for visual changes that preserve bounds. Cache routes and bounds outside rendering.
- Apply `CanvasEvent`s to your model before the next show clears them. Node drag events contain positions; group drag deltas are total offsets from gesture start. Keep a snapshot for cancellation. The canvas never mutates the graph.
- Call `Canvas::reset` when switching documents; use separate `ui.push_id` scopes for multiple canvases. `try_show` / `try_show_with` return errors; `show` / `show_with` display them.
- Custom `Renderer` bounds and hit-testing must match drawing. Declare screen margins, update its revision when geometry changes, and use `HitPoint::relative_to` for precise picking. Use the same renderer for preparation and drawing.
- `Graph::geometry_changes` enables local updates. `PreparedGraph` supports worker-thread preparation; install it only for the same graph instance and revision. `Canvas::stats()` exposes cache statistics.

Call `show` on each egui frame; a static canvas does not request continuous repaints. Avoid unconditional `Context::request_repaint()` for idle applications; after external model changes, update the graph revision and request a repaint. Pause edge playback with `Canvas::set_edge_playback_paused`. Each `show` call rebuilds drawing commands, including frames requested by other widgets.

The application owns connection editing and layout. Routing does not avoid obstacles; geometry uses `f32`, so choose suitable origins and units. See the [API reference](https://docs.rs/pautinka-egui) for full contracts.

## Appearance and motion

- Return `NodeShape` from `Graph::node_shape` for circles, ellipses and polygons with optional rounded corners.
- Set `EdgeStyle::pattern` for dashed/dotted lines and `Style::crossings` for gaps or bridges. `Canvas::set_edge_crossings` overrides individual edges; loops, self-intersections and overlaps are excluded.
- `Renderer::edge_animation` supports chevrons, shifting dashes, particles, bursts and pulses. `edge_motion` adds per-direction tracks, phases and end fades. Include their `screen_margin()` in renderer bounds.
- `Canvas` methods `emit_edge_packet`, `reveal_edge`, `play_edge_route`, `play_edge_wave` and `morph_edge` trigger animations; `set_edge_progress` displays application-controlled progress. Playback supports pause, rate changes and seeking. See [custom](examples/custom.rs).
- Enable automatic labels with `canvas.options.labels = Some(labels::LabelLayoutOptions::default())`. They avoid nodes and other labels, but not edges. Custom node drawing must respect `show_label`.
- `canvas.style.label` sets font, color, halo and background; override `Renderer::node_style` or `edge_label_style` per element. Use `LabelStyle::draw` or `draw_galley` in custom drawing. See [labels](examples/labels.rs).

Submit custom `Geometry` through `GeometryPainter`; use its `egui()` painter for text and widgets in drawing order. For custom MSAA/depth settings, use `wgpu::install` with the renderer's actual configuration.

## Groups, camera and snapping

Return borrowed `Group` views from `Graph::group`, outer frames first, and include frames in `Graph::bounds`. Handle group drag and collapse events in the application; update geometry revisions and journals when frames change. Group dragging does not snap. See [groups](examples/groups.rs).

Enable the minimap with `canvas.options.navigator.enabled = true`. Grid display and snapping are independent and configured through `CanvasOptions`:

```rust
use pautinka_egui::{Canvas, GridOptions, GridSnapMode, SnapKinds};

let mut canvas = Canvas::default();
canvas.options.navigator.enabled = true;
canvas.options.grid = Some(GridOptions::default());
canvas.options.interaction.snapping = true;
canvas.options.snapping.kinds = SnapKinds::AXES | SnapKinds::DIAGONALS;
canvas.options.grid_snap = GridSnapMode::Fixed;
```

Snapping is off by default. `Fixed` uses the base grid step, `Adaptive` the displayed step, and `Disabled` only vertex guides. `SnapKinds::NONE` enables grid-only snapping. Drag events contain snapped positions; apply the leader's displacement to the other selected nodes.

## One-shot pings

`ping_element(ElementId)` highlights a node, edge or group; `ping_at(Pos2)` targets a world position. `focus_and_ping_id(id, graph)` focuses before pinging and returns `false` for a missing ID. Configure duration, color and size through `canvas.options.ping` (`PingOptions`). Defaults are one second, gold and 32 screen points.

Pings leave selection unchanged, work with custom renderers and are omitted from exports. Repeating a target restarts its effect. Offscreen or removed targets cancel it; `clear_pings()` and `reset()` clear all pings.

## SVG and PNG export

Enable `svg` for the `export` module, or `png` for both formats. The facade crate `pautinka` forwards these features. Export returns an SVG `String` or encoded PNG `Vec<u8>` for the application to save.

```rust
# #[cfg(feature = "png")]
# fn save(graph: &impl pautinka_egui::Graph) -> Result<(), Box<dyn std::error::Error>> {
use pautinka_egui::{DefaultRenderer, Style, export::{ExportOptions, Exporter}};

let exporter = Exporter::default();
let options = ExportOptions::new(2.0, 24.0)?;
let style = Style::default();
std::fs::write("diagram.svg", exporter.svg(graph, &DefaultRenderer, &style, &options)?)?;
std::fs::write("diagram.png", exporter.png(graph, &DefaultRenderer, &style, &options, 2.0)?)?;
# Ok(())
# }
```

`ExportOptions` controls scale, padding, cropping, background, labels and loops. Use `with_label_layout(Some(options))?` for automatic labels. Export omits controls, selection and animations. SVG supports `Geometry` and text outlines; other egui shapes return `ExportError::UnsupportedShape`. PNG rasterizes the SVG. Pass custom fonts to `Exporter::new`.

```sh
cargo run -p pautinka-egui --features png --example export -- /tmp/pautinka-export
```
