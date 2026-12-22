use std::time::Duration;

use egui::{Shape, epaint::CircleShape};
use pautinka_egui::{Camera, DefaultRenderer, EdgeId, ElementId, NodeId, PingOptions, Renderer};

use super::*;

const FIRST_NODE: ElementId = ElementId::Node(NodeId::new(0));
const SECOND_NODE: ElementId = ElementId::Node(NodeId::new(1));
const FIRST_EDGE: ElementId = ElementId::Edge(EdgeId::new(0));

fn harness() -> Harness<'static, State> {
    harness_with(DefaultRenderer)
}

fn harness_with(renderer: impl Renderer + 'static) -> Harness<'static, State> {
    let mut state = State::default();
    state.canvas.options.camera.limit_zoom_out_to_fit = false;
    state.canvas.options.ping =
        PingOptions::new(Duration::from_secs(1), Color32::MAGENTA, 32.0).unwrap();
    state.canvas.set_camera(Camera {
        center: Pos2::ZERO,
        zoom: 1.0,
        fit: false,
    });
    pautinka_test_support::harness(Vec2::new(800.0, 600.0)).build_ui_state(
        move |ui, state| {
            state.canvas.show_with(ui, &state.graph, &renderer);
        },
        state,
    )
}

#[test]
fn ping_uses_custom_renderer_geometry_and_survives_overview_mode() {
    struct OffsetNode;
    impl Renderer for OffsetNode {
        fn node_geometry(
            &self,
            _: usize,
            _: Node<'_>,
            _: pautinka_egui::NodeGeometry,
        ) -> pautinka_egui::NodeGeometry {
            pautinka_egui::NodeGeometry::screen(Rect::from_min_max(
                pos2(20.0, -10.0),
                pos2(100.0, 10.0),
            ))
            .unwrap()
        }
    }
    let mut harness = harness_with(OffsetNode);
    harness
        .state_mut()
        .canvas
        .options
        .lod
        .overview_above_elements = 0;
    harness.state_mut().canvas.ping_element(FIRST_NODE);
    frame(&mut harness, 1.0);
    let viewport = harness.get_by_label("Graph canvas").rect();
    let node = harness
        .state()
        .canvas
        .camera
        .to_screen(pos2(-100.0, 0.0), viewport);
    let circles = rings(&harness, 1.0);
    assert_eq!(circles.len(), 2);
    assert_eq!(circles[0].center, node + Vec2::new(60.0, 0.0));
    assert!((circles[0].radius - (Vec2::new(80.0, 20.0).length() * 0.5 + 35.0)).abs() < 0.001);
}

#[test]
fn curved_edge_pings_preserve_control_points_and_put_rings_on_the_path() {
    for path in [
        EdgePath::try_quadratic([pos2(-100.0, 0.0), pos2(0.0, -80.0), pos2(100.0, 0.0)]).unwrap(),
        EdgePath::try_cubic([
            pos2(-100.0, 0.0),
            pos2(-50.0, -80.0),
            pos2(50.0, 80.0),
            pos2(100.0, 0.0),
        ])
        .unwrap(),
    ] {
        let mut harness = harness();
        let state = harness.state_mut();
        state.graph.edges[0] = path;
        state.graph.revision = state.graph.revision.next_geometry();
        state.canvas.ping_element(FIRST_EDGE);
        frame(&mut harness, 1.0);
        let viewport = harness.get_by_label("Graph canvas").rect();
        let screen = |point| harness.state().canvas.camera.to_screen(point, viewport);
        let path = &harness.state().graph.edges[0];
        let matches =
            harness
                .output()
                .shapes
                .iter()
                .any(|shape| match (&shape.shape, path.curve()) {
                    (Shape::QuadraticBezier(curve), pautinka_egui::Curve::Quadratic(points)) => {
                        curve.stroke.color == egui::epaint::ColorMode::Solid(Color32::MAGENTA)
                            && curve.points == points.map(screen)
                    }
                    (Shape::CubicBezier(curve), pautinka_egui::Curve::Cubic(points)) => {
                        curve.stroke.color == egui::epaint::ColorMode::Solid(Color32::MAGENTA)
                            && curve.points == points.map(screen)
                    }
                    _ => false,
                });
        assert!(matches);
        assert_eq!(rings(&harness, 1.0)[0].center, screen(path.midpoint()));
    }
}

fn frame(harness: &mut Harness<'_, State>, time: f64) {
    harness.input_mut().time = Some(time);
    harness.step();
}

fn all_rings<'a>(harness: &'a Harness<'_, State>) -> impl Iterator<Item = CircleShape> + 'a {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            Shape::Circle(circle)
                if circle.stroke.width == 2.5 && circle.fill == Color32::TRANSPARENT =>
            {
                Some(*circle)
            }
            _ => None,
        })
}

fn rings(harness: &Harness<'_, State>, opacity: f32) -> Vec<CircleShape> {
    all_rings(harness)
        .filter(|circle| circle.stroke.color == Color32::MAGENTA.gamma_multiply(opacity))
        .collect()
}

#[test]
fn ping_contracts_fades_restarts_and_expires_without_changing_navigation() {
    let mut harness = harness();
    frame(&mut harness, 1.0);
    let camera = harness.state().canvas.camera;
    let revision = harness.state().canvas.selection_revision();
    harness.state_mut().canvas.ping_element(FIRST_NODE);
    frame(&mut harness, 2.0);
    let initial = rings(&harness, 1.0);
    assert_eq!(initial.len(), 2);
    frame(&mut harness, 2.5);
    let faded = rings(&harness, 0.5);
    assert_eq!(faded.len(), 2);
    assert!(faded[0].radius < initial[0].radius);
    harness.state_mut().canvas.set_highlighted([SECOND_NODE]);
    harness.state_mut().canvas.ping_element(FIRST_NODE);
    frame(&mut harness, 2.75);
    assert_eq!(rings(&harness, 1.0), initial);
    frame(&mut harness, 3.75);
    assert_eq!(all_rings(&harness).count(), 0);
    assert_eq!(harness.state().canvas.camera, camera);
    assert_eq!(harness.state().canvas.selection_revision(), revision);
    assert!(harness.state().canvas.is_highlighted(SECOND_NODE));
    assert_eq!(harness.state().canvas.events(), []);
}

#[test]
fn ping_tracks_stable_ids_and_updated_geometry_then_cancels_deleted_targets() {
    let mut harness = harness();
    harness.state_mut().canvas.ping_element(FIRST_NODE);
    frame(&mut harness, 1.0);
    let initial = rings(&harness, 1.0)[0].center;
    let calls = harness.state().graph.resolve_calls.get();
    frame(&mut harness, 1.125);
    assert_eq!(harness.state().graph.resolve_calls.get(), calls);
    let state = harness.state_mut();
    state.graph.nodes.swap(0, 1);
    state.graph.node_ids.swap(0, 1);
    state.graph.nodes[1].y += 50.0;
    state.graph.revision = state.graph.revision.next_topology();
    frame(&mut harness, 1.5);
    assert_eq!(
        rings(&harness, 0.5)[0].center,
        initial + Vec2::new(0.0, 50.0)
    );
    let state = harness.state_mut();
    state.graph.nodes.pop();
    state.graph.node_ids.pop();
    state.graph.revision = state.graph.revision.next_topology();
    frame(&mut harness, 1.75);
    assert_eq!(all_rings(&harness).count(), 0);
}

#[test]
fn multiple_targets_use_screen_sizes_and_can_be_cleared() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.canvas.ping_at(Pos2::ZERO);
    state.canvas.ping_element(FIRST_NODE);
    state.canvas.ping_at(pos2(f32::NAN, 0.0));
    state.canvas.ping_element(ElementId::Node(NodeId::new(99)));
    frame(&mut harness, 1.0);
    let initial = rings(&harness, 1.0);
    assert_eq!(initial.len(), 4);
    let state = harness.state_mut();
    state.canvas.camera.zoom = 2.0;
    state.canvas.ping_at(Pos2::ZERO);
    state.canvas.ping_element(FIRST_NODE);
    frame(&mut harness, 1.25);
    let zoomed = rings(&harness, 1.0);
    assert_eq!(
        zoomed.iter().map(|c| c.radius).collect::<Vec<_>>(),
        initial.iter().map(|c| c.radius).collect::<Vec<_>>()
    );
    harness.state_mut().canvas.clear_pings();
    frame(&mut harness, 1.5);
    assert_eq!(all_rings(&harness).count(), 0);
    harness.state_mut().canvas.ping_at(Pos2::ZERO);
    harness.state_mut().canvas.reset();
    frame(&mut harness, 2.0);
    assert_eq!(all_rings(&harness).count(), 0);
}

#[test]
fn edge_ping_outlines_the_path_and_respects_hidden_loops() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.graph.edges[0] = EdgePath::try_line(state.graph.nodes[0], state.graph.nodes[1]).unwrap();
    state.graph.revision = state.graph.revision.next_geometry();
    state.canvas.set_show_loops(false, &state.graph);
    state.canvas.ping_element(FIRST_EDGE);
    state.canvas.ping_element(ElementId::Edge(EdgeId::new(1)));
    frame(&mut harness, 1.0);
    assert_eq!(rings(&harness, 1.0).len(), 2);
    let outlines: Vec<_> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match shape.shape {
            Shape::LineSegment { points, stroke } if stroke.color == Color32::MAGENTA => {
                Some(points)
            }
            _ => None,
        })
        .collect();
    assert_eq!(outlines.len(), 1);
    assert!((outlines[0][0].distance(outlines[0][1]) - 200.0).abs() < 0.01);
    assert!(!harness.state().canvas.show_loops());
}

#[test]
fn offscreen_targets_are_cancelled_and_stop_requesting_repaints() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.canvas.camera.center = pos2(10_000.0, 10_000.0);
    state.canvas.ping_element(FIRST_NODE);
    state.canvas.ping_element(FIRST_EDGE);
    state.canvas.ping_at(Pos2::ZERO);
    frame(&mut harness, 1.0);
    assert_eq!(all_rings(&harness).count(), 0);
    harness.run();
    harness.state_mut().canvas.camera.center = Pos2::ZERO;
    frame(&mut harness, 1.25);
    assert_eq!(all_rings(&harness).count(), 0);
}

#[test]
fn leaving_the_viewport_cancels_an_active_ping() {
    let mut harness = harness();
    harness.state_mut().canvas.ping_element(FIRST_NODE);
    harness.state_mut().canvas.ping_element(FIRST_EDGE);
    harness.state_mut().canvas.ping_at(Pos2::ZERO);
    frame(&mut harness, 1.0);
    assert_eq!(rings(&harness, 1.0).len(), 6);
    harness.state_mut().canvas.camera.center = pos2(10_000.0, 10_000.0);
    frame(&mut harness, 1.125);
    assert_eq!(all_rings(&harness).count(), 0);
    harness.run();
    harness.state_mut().canvas.camera.center = Pos2::ZERO;
    frame(&mut harness, 1.25);
    assert_eq!(all_rings(&harness).count(), 0);
}

#[test]
fn hidden_loop_ping_is_cancelled_instead_of_waiting_for_visibility() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.canvas.set_show_loops(false, &state.graph);
    state.canvas.ping_element(ElementId::Edge(EdgeId::new(1)));
    frame(&mut harness, 1.0);
    harness.run();
    let state = harness.state_mut();
    state.canvas.set_show_loops(true, &state.graph);
    frame(&mut harness, 1.25);
    assert_eq!(all_rings(&harness).count(), 0);
}

#[test]
fn an_edge_with_only_its_bounds_in_view_is_not_pinged() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.graph.edges[0] = EdgePath::try_polyline([
        pos2(-1000.0, -1000.0),
        pos2(1000.0, -1000.0),
        pos2(1000.0, 1000.0),
        pos2(-1000.0, 1000.0),
    ])
    .unwrap();
    state.graph.revision = state.graph.revision.next_geometry();
    state.canvas.ping_element(FIRST_EDGE);
    frame(&mut harness, 1.0);
    assert_eq!(all_rings(&harness).count(), 0);
    harness.run();
    harness.state_mut().canvas.camera.center = pos2(1000.0, 0.0);
    frame(&mut harness, 1.25);
    assert_eq!(all_rings(&harness).count(), 0);
}

#[test]
fn a_partially_visible_edge_is_pinged_even_with_its_midpoint_offscreen() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.graph.edges[0] = EdgePath::try_line(pos2(-100.0, 0.0), pos2(3000.0, 0.0)).unwrap();
    state.graph.revision = state.graph.revision.next_geometry();
    state.canvas.ping_element(FIRST_EDGE);
    frame(&mut harness, 1.0);
    assert_eq!(all_rings(&harness).count(), 0);
    assert!(harness.output().shapes.iter().any(|shape| matches!(
        shape.shape, Shape::LineSegment { stroke, .. } if stroke.color == Color32::MAGENTA
    )));
}

#[test]
fn node_visibility_uses_its_geometry_instead_of_the_ping_ring_bounds() {
    for (offset, visible) in [(3.0, true), (12.0, false)] {
        let mut harness = harness();
        let viewport = harness.get_by_label("Graph canvas").rect();
        let state = harness.state_mut();
        state.graph.nodes[0] = state
            .canvas
            .camera
            .to_world(pos2(viewport.max.x + offset, viewport.center().y), viewport);
        state.graph.revision = state.graph.revision.next_geometry();
        state.canvas.ping_element(FIRST_NODE);
        frame(&mut harness, 1.0);
        assert_eq!(all_rings(&harness).count(), if visible { 2 } else { 0 });
    }
}

#[test]
fn focus_and_ping_applies_the_camera_transition_before_visibility_and_restarts() {
    let mut harness = harness();
    for (step, target) in [FIRST_NODE, FIRST_EDGE, ElementId::Edge(EdgeId::new(1))]
        .into_iter()
        .enumerate()
    {
        let time = 1.0 + step as f64 * 2.0;
        let state = harness.state_mut();
        state.canvas.camera.center = pos2(10_000.0, 10_000.0);
        state.canvas.clear_pings();
        let calls = state.graph.resolve_calls.get();
        assert!(state.canvas.focus_and_ping_id(target, &state.graph));
        frame(&mut harness, time);
        assert_eq!(rings(&harness, 1.0).len(), 2);
        assert_eq!(harness.state().canvas.selected_id(), Some(target));
        assert_eq!(harness.state().graph.resolve_calls.get(), calls + 1);
        let camera = harness.state().canvas.camera;
        frame(&mut harness, time + 0.5);
        assert_eq!(rings(&harness, 0.5).len(), 2);
        let state = harness.state_mut();
        assert!(state.canvas.focus_and_ping_id(target, &state.graph));
        frame(&mut harness, time + 0.75);
        assert_eq!(rings(&harness, 1.0).len(), 2);
        assert_eq!(harness.state().canvas.camera, camera);
    }
    let state = harness.state_mut();
    let selected = state.canvas.selected_id();
    let camera = state.canvas.camera;
    assert!(
        !state
            .canvas
            .focus_and_ping_id(ElementId::Node(NodeId::new(99)), &state.graph)
    );
    assert_eq!(state.canvas.selected_id(), selected);
    assert_eq!(state.canvas.camera, camera);
}
