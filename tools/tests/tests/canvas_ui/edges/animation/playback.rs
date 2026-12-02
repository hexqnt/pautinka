use std::time::Duration;

use pautinka_egui::{
    BurstOptions, EdgeEndFade, EdgeFraction, EdgeMotion, EdgePhase, EdgeProgress, EdgeTrack,
    PacketOptions, PlaybackError, PlaybackRate, RevealEasing, RevealOptions, RouteOptions,
    RouteRepeat, RouteStep, TravelDirection, TravelPace, WaveStep,
};

use super::*;

const FIRST: RouteStep = RouteStep::new(EdgeId::new(0), TravelDirection::Forward);
const SECOND: RouteStep = RouteStep::new(EdgeId::new(1), TravelDirection::Reverse);

fn triggered(
    state: State,
    ui_actions: impl FnMut(&mut State, &egui::Context, f64) + 'static,
) -> Harness<'static, State> {
    triggered_with(state, DefaultRenderer, ui_actions)
}

fn triggered_with(
    state: State,
    renderer: impl Renderer + 'static,
    mut ui_actions: impl FnMut(&mut State, &egui::Context, f64) + 'static,
) -> Harness<'static, State> {
    Harness::builder()
        .with_context_setup(pautinka_test_support::probe::install)
        .with_size(Vec2::new(640.0, 480.0))
        .build_ui_state(
            move |ui, state| {
                ui_actions(state, ui.ctx(), ui.input(|input| input.time));
                state.canvas.show_with(ui, &state.graph, &renderer);
            },
            state,
        )
}

#[test]
fn revealed_dots_keep_their_positions_when_the_edge_becomes_static() {
    struct Dotted;
    impl Renderer for Dotted {
        fn edge_style(
            &self,
            index: usize,
            edge: Edge<'_>,
            state: ElementState,
            style: &Style,
        ) -> EdgeStyle {
            EdgeStyle {
                pattern: LinePattern::Dotted { gap: 7.0 },
                ..DefaultRenderer.edge_style(index, edge, state, style)
            }
        }
    }

    let mut harness = triggered_with(scene(), Dotted, |state, ctx, time| {
        if time == 1.0 {
            state
                .canvas
                .reveal_edge(
                    ctx,
                    &state.graph,
                    FIRST,
                    RevealOptions::new(Duration::from_secs(1), RevealEasing::Linear).unwrap(),
                )
                .unwrap();
        }
    });
    add_crossing(&mut harness);
    harness.state_mut().canvas.set_edge_crossings(
        EdgeId::new(1),
        Some(EdgeCrossings {
            priority: 1,
            options: None,
        }),
    );
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    let after_gap = |harness: &Harness<'_, State>| {
        dots(harness, Color32::LIGHT_GREEN)
            .into_iter()
            .filter(|pos| (20.0..75.0).contains(&(pos.x - center.x)))
            .collect::<Vec<_>>()
    };
    frame(&mut harness, 1.9);
    let revealed = after_gap(&harness);
    frame(&mut harness, 2.0);
    let settled = after_gap(&harness);
    assert!(settled.len() > 5);
    assert_eq!(revealed.len(), settled.len());
    assert!(
        revealed
            .iter()
            .zip(&settled)
            .all(|(a, b)| a.distance(*b) < 0.01)
    );
}

fn dots(harness: &Harness<'_, State>, color: Color32) -> Vec<Pos2> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match shape.shape {
            Shape::Circle(circle) if circle.fill == color => Some(circle.center),
            _ => None,
        })
        .collect()
}

#[test]
fn bursts_repeat_with_distinct_inner_spacing_and_gap() {
    let style = ParticleOptions::new(48.0, 10.0, 5.0, Some(Color32::MAGENTA)).unwrap();
    let bursts = BurstOptions::new(std::num::NonZeroU16::new(3).unwrap(), style, 32.0).unwrap();
    let mut harness = harness_with(EdgeAnimation::Bursts(bursts), LinePattern::Solid);
    frame(&mut harness, 1.0);
    let before = dots(&harness, Color32::MAGENTA);
    assert!(
        before
            .array_windows()
            .any(|[a, b]| (b.x - a.x - 10.0).abs() < 0.01)
    );
    assert!(
        before
            .array_windows()
            .any(|[a, b]| (b.x - a.x - 32.0).abs() < 0.01)
    );
    frame(&mut harness, 1.125);
    let after = dots(&harness, Color32::MAGENTA);
    assert!(
        before[2..6]
            .iter()
            .all(|pos| { after.iter().any(|next| (next.x - pos.x - 6.0).abs() < 0.01) })
    );
}

#[test]
fn event_packets_travel_in_parallel_then_expire() {
    let mut harness = triggered(scene(), |state, ctx, time| {
        if time == 1.0 {
            for direction in [TravelDirection::Forward, TravelDirection::Reverse] {
                state
                    .canvas
                    .emit_edge_packet(
                        ctx,
                        &state.graph,
                        RouteStep::new(FIRST.edge, direction),
                        PacketOptions::new(120.0, 6.0, 24.0, Some(Color32::MAGENTA)).unwrap(),
                    )
                    .unwrap();
            }
        }
    });
    frame(&mut harness, 1.0);
    frame(&mut harness, 1.5);
    let center = harness.get_by_label("Graph canvas").rect().center();
    let head = dots(&harness, Color32::MAGENTA);
    assert_eq!(
        head,
        [center - Vec2::new(60.0, 0.0), center + Vec2::new(60.0, 0.0)]
    );
    assert_ne!(
        colored_segments(&harness, Color32::MAGENTA.gamma_multiply(0.5)),
        [] as [[Pos2; 2]; 0]
    );
    frame(&mut harness, 3.25);
    assert_eq!(dots(&harness, Color32::MAGENTA), []);
    harness.run();
}

#[test]
fn reveal_starts_at_the_requested_end_and_restores_the_full_edge() {
    let mut harness = triggered(scene(), |state, ctx, time| {
        if time == 1.0 {
            state
                .canvas
                .reveal_edge(
                    ctx,
                    &state.graph,
                    RouteStep::new(FIRST.edge, TravelDirection::Reverse),
                    RevealOptions::new(Duration::from_secs(1), RevealEasing::Linear).unwrap(),
                )
                .unwrap();
        }
    });
    frame(&mut harness, 1.0);
    assert_eq!(
        colored_segments(&harness, Color32::LIGHT_GREEN),
        [] as [[Pos2; 2]; 0]
    );
    frame(&mut harness, 1.5);
    let center = harness.get_by_label("Graph canvas").rect().center();
    assert_eq!(
        colored_segments(&harness, Color32::LIGHT_GREEN)
            .into_iter()
            .filter(|[a, b]| a.y == b.y)
            .collect::<Vec<_>>(),
        [[center, center + Vec2::new(120.0, 0.0)]],
    );
    frame(&mut harness, 2.25);
    assert!(
        colored_segments(&harness, Color32::LIGHT_GREEN)
            .iter()
            .any(|[a, b]| a.distance(*b) == 240.0)
    );
}

#[test]
fn looping_route_waits_at_ports_transfers_follows_reverse_steps_and_can_stop() {
    let mut state = scene();
    state.graph.second_is_loop = false;
    state.graph.edges = [
        EdgePath::try_line(pos2(-120.0, 0.0), pos2(-20.0, 0.0)).unwrap(),
        EdgePath::try_line(pos2(120.0, 0.0), pos2(20.0, 0.0)).unwrap(),
    ];
    let mut harness = triggered(state, |state, ctx, time| {
        if time == 1.0 {
            let options = RouteOptions {
                packet: PacketOptions::new(100.0, 7.0, 0.0, Some(Color32::MAGENTA))
                    .unwrap()
                    .with_pace(TravelPace::duration(Duration::from_millis(2400)).unwrap()),
                pause: Duration::from_millis(500),
                repeat: RouteRepeat::Loop,
            };
            state
                .canvas
                .play_edge_route(ctx, &state.graph, [FIRST, SECOND], options)
                .unwrap();
            let missing = EdgeId::new(99);
            assert_eq!(
                state.canvas.play_edge_route(
                    ctx,
                    &state.graph,
                    [RouteStep::new(missing, TravelDirection::Forward)],
                    options
                ),
                Err(PlaybackError::MissingEdge(missing))
            );
        }
        if time >= 5.0 {
            state.canvas.stop_edge_route();
        }
    });
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    for (time, x) in [
        (1.25, -95.0),
        (2.25, -20.0),
        (2.7, 0.0),
        (3.15, 45.0),
        (4.65, -95.0),
    ] {
        frame(&mut harness, time);
        assert_eq!(
            dots(&harness, Color32::MAGENTA),
            [center + Vec2::new(x, 0.0)],
            "{time}"
        );
    }
    frame(&mut harness, 5.0);
    assert_eq!(dots(&harness, Color32::MAGENTA), []);
    harness.run();
}

#[test]
fn one_shot_route_finishes_without_a_pause_at_the_last_port() {
    let mut harness = triggered(scene(), |state, ctx, time| {
        if time == 1.0 {
            let options = RouteOptions {
                packet: PacketOptions::new(120.0, 6.0, 0.0, Some(Color32::MAGENTA)).unwrap(),
                pause: Duration::from_secs(3),
                repeat: RouteRepeat::Once,
            };
            state
                .canvas
                .play_edge_route(ctx, &state.graph, [FIRST], options)
                .unwrap();
        }
    });
    frame(&mut harness, 1.0);
    frame(&mut harness, 2.75);
    assert_eq!(dots(&harness, Color32::MAGENTA).len(), 1);
    frame(&mut harness, 3.0);
    assert_eq!(dots(&harness, Color32::MAGENTA), []);
    harness.run();
}

#[test]
fn event_packet_follows_a_bridge_and_is_hidden_in_a_gap() {
    for (mode, priority) in [(CrossingMode::Gap, 1), (CrossingMode::Bridge, 0)] {
        let mut harness = triggered(scene(), |state, ctx, time| {
            if time == 1.0 {
                state
                    .canvas
                    .emit_edge_packet(
                        ctx,
                        &state.graph,
                        FIRST,
                        PacketOptions::new(120.0, 6.0, 0.0, Some(Color32::MAGENTA)).unwrap(),
                    )
                    .unwrap();
            }
        });
        add_crossing(&mut harness);
        let state = harness.state_mut();
        state.canvas.style.crossings.mode = mode;
        state.canvas.style.crossings.bridge_height = CrossingPoints::new(16.0).unwrap();
        state.canvas.set_edge_crossings(
            EdgeId::new(1),
            Some(EdgeCrossings {
                priority,
                options: None,
            }),
        );
        frame(&mut harness, 1.0);
        frame(&mut harness, 2.0);
        let center = harness.get_by_label("Graph canvas").rect().center();
        let marker = dots(&harness, Color32::MAGENTA);
        if mode == CrossingMode::Bridge {
            assert_eq!(marker.len(), 1);
            assert!(marker[0].distance(center - Vec2::new(0.0, 16.0)) < 0.03);
        } else {
            assert_eq!(marker, []);
        }
    }
}

#[test]
fn directional_tracks_use_independent_phases_and_fade_near_ports() {
    struct Tracks;
    impl Renderer for Tracks {
        fn edge_motion(&self, _: usize, _: Edge<'_>, _: ElementState) -> Option<EdgeMotion> {
            let particles = |speed, color| {
                EdgeAnimation::Particles(
                    ParticleOptions::new(speed, 40.0, 6.0, Some(color)).unwrap(),
                )
            };
            Some(EdgeMotion::Directional {
                forward: Some(EdgeTrack {
                    animation: particles(40.0, Color32::MAGENTA),
                    phase: EdgePhase::Offset(EdgeFraction::new(0.5).unwrap()),
                    end_fade: EdgeEndFade::new(10.0, 20.0),
                }),
                reverse: Some(EdgeTrack::new(particles(80.0, Color32::GOLD))),
            })
        }
    }

    let mut state = scene();
    state.graph.direction = Direction::Both;
    let mut harness = triggered_with(state, Tracks, |_, _, _| {});
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    let gold = dots(&harness, Color32::GOLD);
    let full = dots(&harness, Color32::MAGENTA);
    let faded = dots(&harness, Color32::MAGENTA.gamma_multiply(0.5));
    assert!(gold.iter().all(|pos| pos.y < center.y));
    assert!(full.iter().all(|pos| pos.y > center.y));
    let xs = |points: Vec<Pos2>| {
        points
            .into_iter()
            .map(|pos| pos.x - center.x)
            .collect::<Vec<_>>()
    };
    assert_eq!(xs(full), [-60.0, -20.0, 20.0, 60.0]);
    assert_eq!(xs(faded), [-100.0, 100.0]);
    assert!(xs(gold).contains(&0.0));
    frame(&mut harness, 1.125);
    assert!(xs(dots(&harness, Color32::MAGENTA)).contains(&25.0));
    assert!(xs(dots(&harness, Color32::GOLD)).contains(&-10.0));
}

#[test]
fn progress_highlights_from_the_requested_end_without_a_timer() {
    let mut state = scene();
    state.canvas.set_edge_animations_enabled(false);
    state.canvas.set_edge_progress(
        FIRST.edge,
        EdgeProgress::new(
            EdgeFraction::new(0.25).unwrap(),
            TravelDirection::Reverse,
            Stroke::new(3.0, Color32::MAGENTA),
        ),
    );
    let mut harness = triggered(state, |_, _, _| {});
    harness.run();
    let center = harness.get_by_label("Graph canvas").rect().center();
    assert_eq!(
        colored_segments(&harness, Color32::MAGENTA),
        [[
            center + Vec2::new(60.0, 0.0),
            center + Vec2::new(120.0, 0.0),
        ]]
    );
    assert!(
        colored_segments(&harness, Color32::LIGHT_GREEN)
            .iter()
            .any(|[a, b]| a.distance(*b) == 240.0)
    );
    harness
        .state_mut()
        .canvas
        .set_edge_progress(FIRST.edge, None);
    harness.run();
    assert_eq!(
        colored_segments(&harness, Color32::MAGENTA),
        [] as [[Pos2; 2]; 0]
    );
}

#[test]
fn playback_clock_pauses_seeks_and_resumes_a_fixed_duration_packet() {
    let mut state = scene();
    state.canvas.camera.zoom = 2.0;
    let mut harness = triggered(state, |state, ctx, time| {
        let canvas = &mut state.canvas;
        match time {
            1.0 => canvas
                .emit_edge_packet(
                    ctx,
                    &state.graph,
                    FIRST,
                    PacketOptions::new(1.0, 6.0, 0.0, Some(Color32::MAGENTA))
                        .unwrap()
                        .with_pace(TravelPace::duration(Duration::from_secs(2)).unwrap()),
                )
                .unwrap(),
            1.5 => canvas.set_edge_playback_paused(ctx, true).unwrap(),
            2.25 => canvas.seek_edge_playback(ctx, 1.25).unwrap(),
            3.0 => {
                canvas
                    .set_edge_playback_rate(ctx, PlaybackRate::new(2.0).unwrap())
                    .unwrap();
                canvas.set_edge_playback_paused(ctx, false).unwrap();
            }
            _ => {}
        }
    });
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    for (time, x) in [
        (1.5, -120.0),
        (2.0, -120.0),
        (2.25, -180.0),
        (3.0, -180.0),
        (3.25, -60.0),
    ] {
        frame(&mut harness, time);
        assert_eq!(
            dots(&harness, Color32::MAGENTA),
            [center + Vec2::new(x, 0.0)],
            "{time}"
        );
    }
    frame(&mut harness, 4.0);
    assert_eq!(dots(&harness, Color32::MAGENTA), []);
}

#[test]
fn repeated_clock_settings_allow_the_canvas_to_idle() {
    let mut harness = triggered(scene(), |state, ctx, _| {
        state.canvas.set_edge_playback_paused(ctx, true).unwrap();
        state
            .canvas
            .set_edge_playback_rate(ctx, PlaybackRate::new(2.0).unwrap())
            .unwrap();
    });
    harness.run();
    assert!(harness.state_mut().canvas.edge_playback_paused());
}

#[test]
fn packet_wave_respects_delays_and_rejects_an_invalid_wave_atomically() {
    let mut state = scene();
    state.canvas.camera.zoom = 1.5;
    let mut harness = triggered(state, |state, ctx, time| {
        if time == 1.0 {
            let options = PacketOptions::new(1.0, 6.0, 0.0, Some(Color32::MAGENTA))
                .unwrap()
                .with_pace(TravelPace::world(240.0).unwrap());
            let forward = WaveStep::new(FIRST, Duration::from_millis(500));
            let reverse = WaveStep::new(
                RouteStep::new(FIRST.edge, TravelDirection::Reverse),
                Duration::from_millis(1500),
            );
            let invalid = EdgeId::new(99);
            assert_eq!(
                state.canvas.play_edge_wave(
                    ctx,
                    &state.graph,
                    [
                        forward,
                        WaveStep::new(
                            RouteStep::new(invalid, TravelDirection::Forward),
                            Duration::ZERO
                        ),
                    ],
                    options
                ),
                Err(PlaybackError::MissingEdge(invalid))
            );
            state
                .canvas
                .play_edge_wave(ctx, &state.graph, [forward, reverse], options)
                .unwrap();
        }
    });
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    assert_eq!(dots(&harness, Color32::MAGENTA), []);
    for (time, x) in [(1.75, -90.0), (2.75, 90.0)] {
        frame(&mut harness, time);
        assert_eq!(
            dots(&harness, Color32::MAGENTA),
            [center + Vec2::new(x, 0.0)]
        );
    }
    frame(&mut harness, 3.5);
    harness.run();
    assert_eq!(dots(&harness, Color32::MAGENTA), []);
}

#[test]
fn morph_draws_the_old_path_until_the_new_offscreen_path_takes_over() {
    let mut harness = triggered(scene(), |state, ctx, time| {
        if time == 1.0 {
            let from = std::mem::replace(
                &mut state.graph.edges[0],
                EdgePath::try_line(pos2(-120.0, 400.0), pos2(120.0, 400.0)).unwrap(),
            );
            state.graph.revision = state.graph.revision.next_geometry();
            state
                .canvas
                .morph_edge(
                    ctx,
                    &state.graph,
                    FIRST.edge,
                    &from,
                    RevealOptions::new(Duration::from_secs(1), RevealEasing::Linear).unwrap(),
                )
                .unwrap();
        }
    });
    frame(&mut harness, 1.0);
    let center = harness.get_by_label("Graph canvas").rect().center();
    for (time, y) in [(1.0, 0.0), (1.25, 100.0), (1.5, 200.0)] {
        if time > 1.0 {
            frame(&mut harness, time);
        }
        assert!(
            colored_segments(&harness, Color32::LIGHT_GREEN)
                .contains(&[center + Vec2::new(-120.0, y), center + Vec2::new(120.0, y),]),
            "{time}"
        );
    }
    frame(&mut harness, 2.0);
    assert_eq!(
        colored_segments(&harness, Color32::LIGHT_GREEN),
        [] as [[Pos2; 2]; 0]
    );
    harness.run();
}
