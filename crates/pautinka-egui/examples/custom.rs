mod support;

use std::time::Duration;

use egui::{Align2, Color32, ComboBox, Stroke, Vec2};
use pautinka_egui::{
    BurstOptions, Canvas, ConveyorOptions, DashShiftOptions, DefaultRenderer, Edge, EdgeAnimation,
    EdgeEndFade, EdgeFraction, EdgeId, EdgeMotion, EdgePhase, EdgeProgress, EdgeStyle, EdgeTrack,
    ElementState, Geometry, GeometryPainter, Graph, LinePattern, Node, NodeGeometry, NodeId,
    NodeVisual, PacketOptions, ParticleOptions, PulseOptions, RenderContext, Renderer,
    RevealOptions, RouteOptions, RouteRepeat, RouteStep, Style, TravelDirection, TravelPace,
    WaveStep,
};

struct EquipmentRenderer {
    animation: Option<EdgeAnimation>,
    stagger: bool,
    fade: bool,
}

impl Default for EquipmentRenderer {
    fn default() -> Self {
        Self {
            animation: Some(EdgeAnimation::Conveyor(ConveyorOptions::default())),
            stagger: false,
            fade: false,
        }
    }
}

impl Renderer for EquipmentRenderer {
    fn node_hit_test(
        &self,
        index: usize,
        node: Node<'_>,
        _: NodeGeometry,
        point: pautinka_egui::HitPoint,
        _: f32,
    ) -> Option<bool> {
        (index == 1).then(|| {
            let d = point.relative_to(node.position);
            d.x.abs() / 40.0 + d.y.abs() / 20.0 <= 1.0
        })
    }
    fn draw_node(
        &self,
        context: &RenderContext<'_>,
        draw: &mut GeometryPainter<'_>,
        node: Node<'_>,
        visual: &NodeVisual,
    ) {
        if visual.index != 1 {
            DefaultRenderer.draw_node(context, draw, node, visual);
            return;
        }
        let r = visual.rect;
        let points = [
            r.center_top(),
            r.right_center(),
            r.center_bottom(),
            r.left_center(),
        ];
        if let Some(halo) = visual.style.halo {
            draw.draw(Geometry::ConvexPolygon {
                points: &points,
                fill: Color32::TRANSPARENT,
                stroke: Stroke::new(halo.width + 4.0, halo.color),
            });
        }
        draw.draw(Geometry::ConvexPolygon {
            points: &points,
            fill: visual.style.fill,
            stroke: visual.style.stroke,
        });
        if visual.show_label {
            draw.egui(|painter| {
                painter.text(
                    r.center_bottom() + Vec2::new(0.0, 8.0),
                    Align2::CENTER_TOP,
                    node.label,
                    visual.style.label_font.clone(),
                    visual.style.label_color,
                );
            });
        }
    }

    fn draw_edge_overlay(
        &self,
        _: &RenderContext<'_>,
        _: &mut GeometryPainter<'_>,
        _: usize,
        _: Edge<'_>,
        _: ElementState,
    ) {
    }

    fn edge_style(
        &self,
        index: usize,
        edge: Edge<'_>,
        state: ElementState,
        style: &Style,
    ) -> EdgeStyle {
        let mut result = DefaultRenderer.edge_style(index, edge, state, style);
        result.stroke.width = 3.0;
        result.pattern = match (index, self.animation) {
            (0, Some(EdgeAnimation::DashShift(_))) => LinePattern::Dashed {
                dash: 9.0,
                gap: 7.0,
            },
            (
                0,
                Some(
                    EdgeAnimation::Particles(_)
                    | EdgeAnimation::Pulse(_)
                    | EdgeAnimation::Bursts(_),
                ),
            ) => LinePattern::Solid,
            (0, _) => LinePattern::Dotted { gap: 5.0 },
            _ => LinePattern::DashDot {
                dash: 8.0,
                gap: 5.0,
            },
        };
        result
    }
    fn edge_label(&self, index: usize) -> Option<&str> {
        Some(["5 bar", "Planned connection"][index])
    }
    fn edge_motion(&self, index: usize, _: Edge<'_>, _: ElementState) -> Option<EdgeMotion> {
        let animation = self.animation.filter(|_| index == 0 || self.stagger)?;
        Some(EdgeMotion::Shared(EdgeTrack {
            animation,
            phase: if self.stagger {
                EdgePhase::ByEdgeId
            } else {
                EdgePhase::Aligned
            },
            end_fade: self.fade.then(|| EdgeEndFade::new(8.0, 16.0).unwrap()),
        }))
    }
    fn edge_screen_margin(&self, _: usize, _: Edge<'_>) -> f32 {
        140.0
    }
}

#[derive(Default)]
struct App {
    graph: support::Network,
    canvas: Canvas,
    renderer: EquipmentRenderer,
    loop_route: bool,
    progress: f32,
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        support::toolbar(ui, &mut self.canvas, &self.graph, "Equipment network");
        ui.horizontal(|ui| {
            let mut animate = self.canvas.edge_animations_enabled();
            if ui.checkbox(&mut animate, "Animate flow").changed() {
                self.canvas.set_edge_animations_enabled(animate);
            }
            let effects = [
                (
                    "Conveyor",
                    Some(EdgeAnimation::Conveyor(ConveyorOptions::default())),
                ),
                (
                    "Moving dashes",
                    Some(EdgeAnimation::DashShift(DashShiftOptions::default())),
                ),
                (
                    "Particles",
                    Some(EdgeAnimation::Particles(ParticleOptions::default())),
                ),
                (
                    "Particle bursts",
                    Some(EdgeAnimation::Bursts(BurstOptions::default())),
                ),
                (
                    "Pulse",
                    Some(EdgeAnimation::Pulse(
                        PulseOptions::new(48.0, 64.0, 20.0, Some(Stroke::new(3.0, Color32::WHITE)))
                            .unwrap(),
                    )),
                ),
                ("Static", None),
            ];
            let selected = effects
                .iter()
                .find(|(_, effect)| *effect == self.renderer.animation)
                .map_or("Conveyor", |(label, _)| *label);
            ComboBox::from_label("Flow effect")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (label, effect) in effects {
                        ui.selectable_value(&mut self.renderer.animation, effect, label);
                    }
                });
            ui.checkbox(&mut self.renderer.stagger, "Stagger phases");
            ui.checkbox(&mut self.renderer.fade, "Fade near ports");
            let mut paused = self.canvas.edge_playback_paused();
            if ui.checkbox(&mut paused, "Pause").changed() {
                self.canvas
                    .set_edge_playback_paused(ui.ctx(), paused)
                    .unwrap();
            }
        });
        ui.horizontal_wrapped(|ui| {
            let first = RouteStep::new(EdgeId::new(100), TravelDirection::Forward);
            let second = RouteStep::new(EdgeId::new(101), TravelDirection::Forward);
            if ui.button("Send packet").clicked() {
                let options = PacketOptions::new(140.0, 7.0, 22.0, Some(Color32::WHITE)).unwrap();
                self.canvas
                    .emit_edge_packet(ui.ctx(), &self.graph, first, options)
                    .unwrap();
            }
            if ui.button("Reveal edge").clicked() {
                self.canvas
                    .reveal_edge(ui.ctx(), &self.graph, first, RevealOptions::default())
                    .unwrap();
            }
            if ui.button("Run route").clicked() {
                self.canvas
                    .play_edge_route(
                        ui.ctx(),
                        &self.graph,
                        [first, second],
                        RouteOptions {
                            packet: PacketOptions::new(120.0, 7.0, 0.0, Some(Color32::GOLD))
                                .unwrap(),
                            repeat: if self.loop_route {
                                RouteRepeat::Loop
                            } else {
                                RouteRepeat::Once
                            },
                            ..RouteOptions::default()
                        },
                    )
                    .unwrap();
            }
            ui.checkbox(&mut self.loop_route, "Loop route");
            if ui.button("Stop route").clicked() {
                self.canvas.stop_edge_route();
            }
            if ui.button("Send wave").clicked() {
                let options = PacketOptions::default()
                    .with_pace(TravelPace::duration(Duration::from_millis(750)).unwrap());
                self.canvas
                    .play_edge_wave(
                        ui.ctx(),
                        &self.graph,
                        [
                            WaveStep::new(first, Duration::ZERO),
                            WaveStep::new(second, Duration::from_millis(750)),
                        ],
                        options,
                    )
                    .unwrap();
            }
            if ui.button("Morph path").clicked() {
                let from = self.graph.edge(1).path.clone();
                let node = NodeId::new(30);
                let mut position = self.graph.position(node).unwrap();
                position.y = -position.y;
                self.graph.move_node(node, position);
                self.canvas
                    .morph_edge(
                        ui.ctx(),
                        &self.graph,
                        second.edge,
                        &from,
                        RevealOptions::default(),
                    )
                    .unwrap();
            }
            if ui
                .add(egui::Slider::new(&mut self.progress, 0.0..=1.0).text("Progress"))
                .changed()
            {
                self.canvas.set_edge_progress(
                    first.edge,
                    EdgeProgress::new(
                        EdgeFraction::new(self.progress).unwrap(),
                        TravelDirection::Forward,
                        Stroke::new(4.0, Color32::GOLD),
                    ),
                );
            }
        });
        self.canvas.options.interaction = pautinka_egui::InteractionOptions::read_only();
        let result = self.canvas.show_with(ui, &self.graph, &self.renderer);
        result.context_menu(|ui| {
            ui.label(format!(
                "Target: {:?}; world: {:?}",
                result.context_target, result.context_position
            ));
        });
    }
}
fn main() -> eframe::Result {
    support::run("Custom technological network", App::default())
}
