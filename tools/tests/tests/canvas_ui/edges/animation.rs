use egui::{Shape, Stroke};
use pautinka_egui::{
    Camera, ConveyorOptions, CrossingMode, CrossingPoints, CrossingSize, DashShiftOptions,
    DefaultRenderer, Direction, EdgeAnimation, EdgeCrossings, EdgeId, EdgeStyle, ElementId,
    ElementState, LinePattern, ParticleOptions, PulseOptions, Renderer, Style,
};

use super::*;

#[path = "animation/playback.rs"]
mod playback;

struct Animated {
    animation: EdgeAnimation,
    pattern: LinePattern,
}

impl Renderer for Animated {
    fn edge_style(
        &self,
        index: usize,
        edge: Edge<'_>,
        state: ElementState,
        style: &Style,
    ) -> EdgeStyle {
        let mut edge_style = DefaultRenderer.edge_style(index, edge, state, style);
        if index == 0 {
            edge_style.pattern = self.pattern;
        }
        edge_style
    }

    fn edge_animation(&self, index: usize, _: Edge<'_>, _: ElementState) -> Option<EdgeAnimation> {
        (index == 0).then_some(self.animation)
    }
}

fn harness() -> Harness<'static, State> {
    harness_with(
        EdgeAnimation::Conveyor(
            ConveyorOptions::new(
                48.0,
                24.0,
                Vec2::splat(7.0),
                Some(Stroke::new(1.8, Color32::MAGENTA)),
            )
            .unwrap(),
        ),
        LinePattern::Solid,
    )
}

fn harness_with(animation: EdgeAnimation, pattern: LinePattern) -> Harness<'static, State> {
    Harness::builder()
        .with_context_setup(pautinka_test_support::probe::install)
        .with_size(Vec2::new(640.0, 480.0))
        .build_ui_state(
            move |ui, state| {
                state
                    .canvas
                    .show_with(ui, &state.graph, &Animated { animation, pattern });
            },
            scene(),
        )
}

fn scene() -> State {
    let mut state = State::default();
    state.graph.edges[0] = EdgePath::try_line(pos2(-120.0, 0.0), pos2(120.0, 0.0)).unwrap();
    state.canvas.set_show_loops(false, &state.graph);
    state.canvas.options.camera.limit_zoom_out_to_fit = false;
    state.canvas.set_camera(Camera {
        center: Pos2::ZERO,
        zoom: 1.0,
        fit: false,
    });
    state
}

fn colored_segments(harness: &Harness<'_, State>, color: Color32) -> Vec<[Pos2; 2]> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| {
            if let Shape::LineSegment { points, stroke } = shape.shape
                && stroke.color == color
            {
                Some(points)
            } else {
                None
            }
        })
        .collect()
}

fn frame(harness: &mut Harness<'_, State>, time: f64) {
    harness.input_mut().time = Some(time);
    harness.step();
}

fn add_crossing(harness: &mut Harness<'_, State>) {
    let state = harness.state_mut();
    state.graph.second_is_loop = false;
    state.graph.edges[1] = EdgePath::try_line(pos2(0.0, -100.0), pos2(0.0, 100.0)).unwrap();
    state.graph.revision = state.graph.revision.next_geometry();
    state.canvas.style.crossings.size = CrossingSize::Fixed(CrossingPoints::new(32.0).unwrap());
}

fn marks<'a>(harness: &'a Harness<'_, State>) -> impl Iterator<Item = [Pos2; 2]> + 'a {
    harness.output().shapes.iter().filter_map(|shape| {
        if let Shape::LineSegment { points, stroke } = shape.shape
            && stroke.color == Color32::MAGENTA
        {
            Some(points)
        } else {
            None
        }
    })
}

#[test]
fn conveyor_follows_direction_at_constant_screen_speed_and_can_be_disabled() {
    let mut harness = harness();
    let mut time = 1.0;
    for (direction, sign, zoom) in [
        (Direction::Forward, 1.0, 1.0),
        (Direction::Reverse, -1.0, 1.5),
    ] {
        let state = harness.state_mut();
        state.graph.direction = direction;
        state.canvas.camera.zoom = zoom;
        frame(&mut harness, time);
        let [back, tip] = marks(&harness).nth(4).unwrap();
        assert_eq!((tip.x - back.x).signum(), sign);
        frame(&mut harness, time + 0.125);
        assert!(marks(&harness).any(|[_, next]| (next.x - tip.x - sign * 6.0).abs() < 0.01));
        time += 1.0;
    }

    harness.state_mut().graph.direction = Direction::Both;
    frame(&mut harness, time);
    let center = harness.get_by_label("Graph canvas").rect().center();
    assert!(marks(&harness).any(|[back, tip]| tip.x > back.x && tip.y > center.y));
    assert!(marks(&harness).any(|[back, tip]| tip.x < back.x && tip.y < center.y));

    harness.state_mut().graph.direction = Direction::Undirected;
    harness.run();
    assert!(marks(&harness).next().is_none());
    harness.state_mut().graph.direction = Direction::Both;
    harness
        .state_mut()
        .canvas
        .set_edge_animations_enabled(false);
    harness.run();
    assert!(marks(&harness).next().is_none());
}

#[test]
fn conveyor_keeps_phase_across_gaps_and_follows_bridge_arcs() {
    let mut harness = harness();
    add_crossing(&mut harness);
    let state = harness.state_mut();
    state.canvas.set_edge_crossings(
        EdgeId::new(1),
        Some(EdgeCrossings {
            priority: 1,
            options: None,
        }),
    );
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    let centers: Vec<_> = marks(&harness)
        .map(|[_, tip]| tip.x - center.x - 3.5)
        .collect();
    assert!(centers.iter().all(|x| x.abs() >= 16.0));
    assert!(
        centers.iter().any(|x| (x - 24.0).abs() < 0.01),
        "{centers:?}"
    );
    assert!(
        centers.iter().any(|x| (x + 24.0).abs() < 0.01),
        "{centers:?}"
    );

    let state = harness.state_mut();
    state.canvas.set_edge_crossings(EdgeId::new(1), None);
    state.canvas.style.crossings.mode = CrossingMode::Bridge;
    state.canvas.style.crossings.bridge_height = CrossingPoints::new(16.0).unwrap();
    let mut on_bridge = false;
    for step in 0..8 {
        frame(&mut harness, 2.0 + f64::from(step) / 16.0);
        on_bridge |= marks(&harness)
            .any(|[_, tip]| (tip.x - center.x).abs() < 12.0 && tip.y < center.y - 10.0);
    }
    assert!(on_bridge);
}

#[test]
fn conveyor_animates_accented_curves_in_overview_and_idles_offscreen() {
    let mut harness = harness();
    let state = harness.state_mut();
    state.graph.edges[0] =
        EdgePath::try_quadratic([pos2(-120.0, 0.0), pos2(0.0, -160.0), pos2(120.0, 0.0)]).unwrap();
    state.graph.revision = state.graph.revision.next_geometry();
    state.canvas.options.lod.overview_below_zoom = 2.0;
    harness.run();
    assert!(marks(&harness).next().is_none());
    harness
        .state_mut()
        .canvas
        .set_highlighted([ElementId::Edge(EdgeId::new(0))]);
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    assert!(marks(&harness).any(|[_, tip]| tip.y < center.y - 70.0));
    harness.state_mut().canvas.camera.center = pos2(1000.0, 0.0);
    harness.run();
    assert!(marks(&harness).next().is_none());
}

#[test]
fn dash_shift_moves_the_pattern_and_halo_together_and_falls_back_to_static() {
    let effect = EdgeAnimation::DashShift(DashShiftOptions::default());
    let mut harness = harness_with(
        effect,
        LinePattern::DashDot {
            dash: 8.0,
            gap: 5.0,
        },
    );
    harness
        .state_mut()
        .canvas
        .set_highlighted([ElementId::Edge(EdgeId::new(0))]);
    let dashes = |harness: &Harness<'_, State>, color| {
        colored_segments(harness, color)
            .into_iter()
            .filter(|[a, b]| a.y == b.y && (a.distance(*b) - 8.0).abs() < 0.01)
            .collect::<Vec<_>>()
    };
    frame(&mut harness, 1.0);
    let initial = dashes(&harness, Color32::LIGHT_GREEN);
    assert_eq!(initial, dashes(&harness, Color32::GOLD));
    let [a, b] = initial[2];
    frame(&mut harness, 1.0625);
    assert!(
        dashes(&harness, Color32::LIGHT_GREEN)
            .iter()
            .any(|[new_a, new_b]| {
                (new_a.x - a.x - 3.0).abs() < 0.01 && (new_b.x - b.x - 3.0).abs() < 0.01
            })
    );
    let dots = |color| {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| {
                if let Shape::Circle(circle) = shape.shape
                    && circle.fill == color
                {
                    Some(circle.center)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    assert_ne!(dots(Color32::LIGHT_GREEN), []);
    assert_eq!(dots(Color32::LIGHT_GREEN), dots(Color32::GOLD));

    harness.state_mut().graph.direction = Direction::Reverse;
    frame(&mut harness, 2.0);
    let [a, b] = dashes(&harness, Color32::LIGHT_GREEN)[2];
    frame(&mut harness, 2.0625);
    assert!(
        dashes(&harness, Color32::LIGHT_GREEN)
            .iter()
            .any(|[new_a, new_b]| {
                (new_a.x - a.x + 3.0).abs() < 0.01 && (new_b.x - b.x + 3.0).abs() < 0.01
            })
    );

    harness.state_mut().graph.direction = Direction::Both;
    harness.run();
    let static_dashes = dashes(&harness, Color32::LIGHT_GREEN);
    frame(&mut harness, 3.0625);
    assert_eq!(dashes(&harness, Color32::LIGHT_GREEN), static_dashes);
    let mut solid = harness_with(effect, LinePattern::Solid);
    solid.run();
    assert!(
        colored_segments(&solid, Color32::LIGHT_GREEN)
            .iter()
            .any(|[a, b]| a.distance(*b) == 240.0)
    );
}

#[test]
fn dash_shift_replaces_the_static_pattern_on_bridge_arcs() {
    let mut harness = harness_with(
        EdgeAnimation::DashShift(DashShiftOptions::default()),
        LinePattern::Dotted { gap: 8.0 },
    );
    add_crossing(&mut harness);
    let style = &mut harness.state_mut().canvas.style;
    style.crossings.mode = CrossingMode::Bridge;
    style.crossings.bridge_height = CrossingPoints::new(16.0).unwrap();
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    let bridge_dots = |harness: &Harness<'_, State>| {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| {
                if let Shape::Circle(circle) = shape.shape
                    && circle.fill == Color32::LIGHT_GREEN
                    && circle.center.y < center.y - 6.0
                    && (circle.center.x - center.x).abs() < 16.0
                {
                    Some(circle.center)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    let before = bridge_dots(&harness);
    frame(&mut harness, 1.0625);
    let after = bridge_dots(&harness);
    assert_ne!(before, []);
    assert_ne!(after, []);
    assert!(before.iter().all(|dot| !after.contains(dot)));
}

#[test]
fn particles_move_in_opposite_lanes_and_pulses_use_their_own_stroke() {
    let particles = ParticleOptions::new(48.0, 28.0, 6.0, Some(Color32::MAGENTA)).unwrap();
    let mut harness = harness_with(EdgeAnimation::Particles(particles), LinePattern::Solid);
    harness.state_mut().graph.direction = Direction::Both;
    let centers = |harness: &Harness<'_, State>| {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| {
                if let Shape::Circle(circle) = shape.shape
                    && circle.fill == Color32::MAGENTA
                {
                    assert_eq!(circle.radius, 3.0);
                    Some(circle.center)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    let before = centers(&harness);
    frame(&mut harness, 1.125);
    let after = centers(&harness);
    for sign in [-1.0, 1.0] {
        let particle = before
            .iter()
            .find(|pos| (pos.y - center.y).signum() == sign && (pos.x - center.x).abs() < 40.0)
            .unwrap();
        assert!(
            after
                .iter()
                .any(|pos| (pos.x - particle.x - sign * 6.0).abs() < 0.01 && pos.y == particle.y)
        );
    }

    let pulse =
        PulseOptions::new(48.0, 64.0, 20.0, Some(Stroke::new(3.0, Color32::MAGENTA))).unwrap();
    let mut harness = harness_with(EdgeAnimation::Pulse(pulse), LinePattern::Solid);
    frame(&mut harness, 1.0);
    assert!(
        colored_segments(&harness, Color32::LIGHT_GREEN)
            .iter()
            .any(|[a, b]| a.distance(*b) == 240.0)
    );
    assert!(marks(&harness).next().is_some());
    assert_ne!(
        colored_segments(&harness, Color32::MAGENTA.gamma_multiply(0.5)),
        [] as [[Pos2; 2]; 0]
    );
}
