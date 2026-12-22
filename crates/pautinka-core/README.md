# pautinka-core

UI-independent geometry, routing and spatial queries for positioned network diagrams. Depends on `emath`; usable without the [egui frontend](../pautinka-egui).

```sh
cargo add pautinka-core
```

```rust
use pautinka_core::{NodeShape, RoutingMode, Vec2, pos2};

let pump = NodeShape::rectangle(Vec2::new(80.0, 40.0))?;
let tank = NodeShape::circle(30.0)?;
let outlet = pump.anchor(pos2(0.0, 0.0), Vec2::X)?;
let inlet = tank.anchor(pos2(200.0, 80.0), -Vec2::X)?;
let path = RoutingMode::Curved.route_anchors(outlet, inlet, 40.0, 0.0)?;
assert_eq!(path.points()[0], outlet.position());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Building blocks

- `EdgePath`: lines, Bézier curves and polylines with bounds, length, sampling and distance queries. Lines and curves need no heap allocation.
- `RoutingMode`: straight, curved and angular routes, loops, oriented anchors and parallel ribbons.
- `NodeShape`, `Anchor`, `Port`: shape contours, rounded corners and typed connection points. See the [shape gallery](../pautinka-egui/examples/shapes.rs).
- `SnapIndex`, `SnapGrid`: axis, diagonal and grid snapping with hysteresis and allocation-free queries.
- `SpatialIndex<K>`: dynamic BVH with incremental and batched updates and generation-checked handles.
- Typed IDs, revisions and `GeometryChanges` for incremental consumers.

Geometry uses `f32`; precise `HitPoint` queries use `f64`. Routing does not perform layout or obstacle avoidance; use `EdgePath::try_polyline` for external routes. Spatial handles belong to one index and are invalidated by removal or full rebuild.

See the [API documentation](https://docs.rs/pautinka-core) for contracts. The API is experimental; no MSRV is declared. Licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE).
