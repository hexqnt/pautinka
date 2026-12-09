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

- Multiple and rectangle selection, keyboard navigation, tooltips and context actions.
- Event-driven dragging, cancellation, pinned nodes and nested group frames.
- Custom renderers, node shapes, labels, patterned edges and crossing gaps or bridges.
- Pan, zoom, fit/focus, minimap, adaptive grids and axis, diagonal or grid snapping.
- Cached picking/culling, incremental spatial updates and background preparation.
- Optional SVG/PNG export without a window or GPU.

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

Drag the background to pan, scroll/pinch to zoom, and double-click the background or press Home to fit. Ctrl/Command + click toggles selection; Shift + click adds to it; Shift + drag selects a region. With canvas focus, arrows navigate, Ctrl/Command + A selects all, and F focuses the primary selection. Escape cancels a gesture; otherwise it clears selection.

## Integration

`Graph` uses dense, temporary indices and stable IDs. Increment topology revision for insertion/deletion/reordering, geometry revision for positions/routes/bounds, and appearance revision for visual changes that preserve bounds. Cache routes and `Graph::bounds` outside rendering. Call `Canvas::reset` when switching documents and use distinct `ui.push_id` scopes for multiple canvases.

Apply `CanvasEvent`s to your model and history before the next show clears the event buffer. The canvas never mutates your graph. `try_show` / `try_show_with` return errors; `show` / `show_with` display them. Connection creation and reconnection belong to the application; routing does not avoid obstacles. Geometry uses `f32`, so choose suitable origins and units.

A custom `Renderer` must provide bounds and hit-testing matching its painted geometry. Use the same renderer for preparation, picking and drawing; increment its revision when spatial geometry changes. In `node_hit_test`, use `HitPoint::relative_to(node.position)` to preserve pointer precision. Declare screen margins for painting outside element bounds.

`Graph::geometry_changes` enables local spatial updates. `PreparedGraph::new` can prepare an index in a worker thread; `Canvas::install_prepared` accepts it for the same graph instance and revision. `Canvas::stats()` exposes cache and index statistics.

## Shapes, edges and labels

Return a prepared `NodeShape` from `Graph::node_shape` for circles, ellipses, rectangles, triangles, diamonds or regular polygons. Dimensions use world coordinates; shapes with corners support rounding. Drawing, picking and `anchor` follow the contour.

```rust
use egui::Vec2;
use pautinka_egui::{CornerRadius, NodeShape};

let rectangle = NodeShape::rectangle(Vec2::new(80.0, 40.0))?
    .with_corner_radius(CornerRadius::try_from(12.0)?);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Set `EdgeStyle::pattern` in `Renderer::edge_style` to `LinePattern::{Solid, Dashed, Dotted, DashDot, DashDotDot}`. Dash and gap lengths use screen points. `Style::crossings` configures `CrossingMode::{None, Gap, Bridge}`, sizes and ordering for polylines and Bézier curves. `Canvas::set_edge_crossings` overrides priority and style by `EdgeId`. Loops, self-intersections and overlaps are excluded.

Return an `EdgeAnimation` from `Renderer::edge_animation`. Speed uses screen points per second. Sizes and spacing use screen points.

- `Conveyor(ConveyorOptions)` draws moving chevrons with configurable speed, spacing, size and stroke.
- `DashShift(DashShiftOptions)` shifts the `LinePattern` set in `Renderer::edge_style` at a configurable speed. Solid and bidirectional edges use their static pattern.
- `Particles(ParticleOptions)` draws moving dots with configurable speed, spacing, diameter and color.
- `Bursts(BurstOptions)` groups particles into bursts with a configurable count, spacing inside each group and gap between groups.
- `Pulse(PulseOptions)` draws moving highlights with fading tails. Configure the speed, spacing, tail length and stroke.

Bidirectional chevrons, particles and pulses travel on opposite sides of the line. Account for `EdgeAnimation::screen_margin()` in `Renderer::edge_screen_margin` when using large markers. In overview mode, effects run on emphasized edges. Use `Canvas::set_edge_animations_enabled(false)` to turn off motion. SVG and PNG exports show static arrows. The `custom` example has an effect selector.

Override `Renderer::edge_motion` for finer control. `EdgeMotion::Shared` applies one `EdgeTrack` to all directions, and `EdgeMotion::Directional` lets you style each direction independently or omit one. `EdgePhase::Offset` shifts the phase by a fraction of a cycle, and `EdgePhase::ByEdgeId` derives a stable phase from the edge ID. `EdgeEndFade` sets the padding and fade at either end for chevrons, particles and bursts. Use `EdgeMotion::screen_margin()` to account for both directions.

Trigger one-shot animations on `Canvas` with the current `egui::Context` and `Graph`. A `RouteStep` supplies a stable `EdgeId` and traversal direction.

- `emit_edge_packet` sends a packet with configurable speed, diameter, color and tail length. Multiple packets can travel on the same edge.
- `reveal_edge` progressively draws the edge from the chosen end with a duration and `RevealEasing`. The reveal takes precedence over other effects on that edge during playback.
- `play_edge_route` moves a packet through an ordered list of steps, pauses at edge ends and travels between the ports of consecutive steps. `RouteOptions` configures the packet, pause and repeat mode. `stop_edge_route` cancels the route.
- `play_edge_wave` sends packets over the supplied edges with a separate delay for each `WaveStep`. The canvas schedules a frame when the wave is due.
- `morph_edge` interpolates from a previous `EdgePath` to the current path in the graph. Save the old path and update the graph before calling it. The transition takes precedence over other effects on that edge. Picking and crossing calculations use the new path immediately.
- `set_edge_progress` highlights an application-controlled fraction of the path from the chosen end. Pass `None` to clear it. The highlight remains visible with animations disabled and updates on canvas draws without a timer. Export uses the static edge style.

Use `PacketOptions::with_pace` to select `TravelPace::screen`, `world` or `duration` for packets, waves and routes. Screen speed uses the zoom at launch. A fixed route duration includes port-to-port transfers, with pauses added separately.

Use `set_edge_playback_paused` to freeze the current phase, `set_edge_playback_rate` to change the speed multiplier and `seek_edge_playback` to scrub cycles and live events by absolute time in seconds. Completed events are removed. The global animation visibility switch leaves the playback clock running.

Enable automatic labels with `canvas.options.labels = Some(labels::LabelLayoutOptions::default())`. Placement avoids labels, nodes and viewport edges; edges are not obstacles. `Renderer::node_label_options` controls priority, positions and visibility. Custom `draw_node` implementations must respect `show_label = false`; automatic labels use `Renderer::draw_node_label`. `Canvas::node_labels()` exposes the resulting rectangles.

Set shared node and edge label appearance through `canvas.style.label`:

```rust
use egui::Color32;
use pautinka_egui::{Canvas, LabelBackground, LabelHalo};

let mut canvas = Canvas::default();
canvas.style.label.font.size = 14.0;
canvas.style.label.color = Color32::WHITE;
canvas.style.label.halo = LabelHalo::new(1.5, Color32::BLACK);
canvas.style.label.background = LabelBackground::new(3.0, Color32::from_black_alpha(180));
```

`LabelStyle` holds the font, color, halo and optional background with padding and `corner_radius`. `LabelHalo` and `LabelBackground` constructors return `None` for negative or nonfinite sizes. The halo draws eight offset copies of the same measured text; use a width of 1–2 screen points for a thin outline. Halos and backgrounds are disabled by default. The `labels` example includes font size, text color, halo and background controls.

Override `NodeStyle::label` in `Renderer::node_style` for individual nodes, or `Renderer::edge_label_style` for edges. Both methods receive the element state. `Renderer::edge_label` still supplies edge text; `Renderer::draw_edge_label` receives a measured `labels::EdgeLabelVisual` for custom drawing. Use `LabelStyle::draw` in custom `draw_node` implementations, or `draw_galley` to reuse measured text. Automatic placement includes halos and backgrounds; conflict backgrounds apply only when no explicit background is set. SVG and PNG share the drawing path, and full exports measure labels to reserve sufficient margins. Increase `node_screen_margin` or `edge_screen_margin` and update `Renderer::revision` when labels extend far beyond element geometry, so interactive viewport culling retains them.

To migrate, replace `Style::label_color` with `Style::label.color`, and `NodeStyle::label_color` / `label_font` with `NodeStyle::label.color` / `label.font`. `NodeLabelVisual::style` replaces its individual color and background fields.

## Groups

Implement `Graph::group_count` and `group` to return borrowed `Group` views, outer frames before inner ones. Build frames with `GroupFrame::new` or `GroupFrame::enclosing`. Groups support selection, focus, minimap and export; the application owns membership and hierarchy.

Header dragging emits `GroupDragStarted`, `GroupDragged`, then `GroupDragFinished` or `GroupDragCancelled`. Apply the total world-space `delta` against a snapshot from gesture start and restore it on cancellation. Group dragging does not snap. `Group::state` enables a collapse control that emits `GroupCollapseRequested`; the application rebuilds the visible graph and routes. The canvas does not move or hide elements itself.

Use `Graph::group_interaction` and global `interaction.group_drag`, `group_drag_modifier` and `group_toggle` to configure gestures. `read_only()` disables drag and collapse requests. Frame changes require a geometry revision and `Selection::Group(index)` in complete geometry journals. Include frames in `Graph::bounds`.

## Camera, grid and snapping

Enable the minimap with `canvas.options.navigator.enabled = true`; `navigator.corner` selects its corner. Clicking or dragging it pans the camera. `interaction.pan = false` makes it read only.

Set `canvas.options.grid = Some(GridOptions::default())` for an adaptive world-space grid. `GridKind::{Lines, Dots}`, colors and widths control appearance. `GridOptions::new(base_step, min_spacing)` accepts a positive finite world step and screen spacing of at least 8 points. Steps follow `base_step × 5ⁿ` as the camera zooms. Override `Renderer::draw_background` for a custom underlay; call `draw_grid` to retain the grid. This hook is not used by export.

```rust
use pautinka_egui::{Canvas, GridOptions, GridSnapMode, SnapKinds};

let mut canvas = Canvas::default();
canvas.options.grid = Some(GridOptions::default());
canvas.options.interaction.snapping = true;
canvas.options.snapping.kinds = SnapKinds::AXES | SnapKinds::DIAGONALS;
canvas.options.grid_snap = GridSnapMode::Fixed;
```

Snapping is off by default. `GridSnapMode::Fixed` uses the base step; `Adaptive` uses the rendered step; `Disabled` leaves only vertex guides. `SnapKinds::NONE` allows grid-only snapping. Grid visibility is independent: `grid.visible = false` retains settings, while `grid = None` uses default settings for snapping. Capture/release tolerances default to 6/9 screen points. Drag events contain snapped positions; the application applies the leader's displacement to other selected nodes.

## GPU rendering

Use `wgpu::install` with the renderer's actual MSAA and depth settings for custom configurations. The canvas submits graph geometry, the grid and the vector minimap directly to wgpu. The minimap can cache a texture for stationary graphs. Text, widget frames and interaction markers use egui.

Custom renderers can implement `Renderer::draw_node`, `draw_group` or `draw_edge_overlay` and submit `Geometry` through the provided `GeometryPainter`. Use `GeometryPainter::egui` to draw text and other egui elements in order with the geometry.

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

`ExportOptions` controls scale, padding, cropping, background, labels and loops. Automatic label placement is enabled separately with `with_label_layout(Some(options))?`. Export excludes interactive controls and selection. SVG records `Geometry` and converts egui text to glyph outlines. Pass `egui::FontDefinitions` to `Exporter::new` to use custom fonts. Other egui drawing returns `ExportError::UnsupportedShape`. PNG rasterizes the SVG.

```sh
cargo run -p pautinka-egui --features png --example export -- /tmp/pautinka-export
```
