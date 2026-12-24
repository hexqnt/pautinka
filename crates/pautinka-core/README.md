# pautinka-core

UI-independent geometry, routing, snapping and spatial indexing for network diagrams. Depends on `emath`; usable without the [egui frontend](../pautinka-egui).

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

`EdgePath` supports lines, Bézier curves and polylines; `NodeShape`, `Anchor` and `Port` describe connection geometry. `SnapIndex` / `SnapGrid` provide snapping, `SpatialIndex<K>` provides dynamic BVH queries, and revisions / `GeometryChanges` support incremental updates.

Geometry uses `f32`; precise `HitPoint` queries use `f64`. Routing does not perform layout or obstacle avoidance; use `EdgePath::try_polyline` for external routes.

See the [API documentation](https://docs.rs/pautinka-core) and [shape gallery](../pautinka-egui/examples/shapes.rs). The API is experimental; no MSRV is declared. Licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE).
