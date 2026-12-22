use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::{
    Canvas, Curve, Edge, Geometry, GeometryPainter, Graph, RenderContext, Renderer, Selection,
};

use super::{PingOptions, Target};

const STROKE_WIDTH: f32 = 2.5;
const TARGET_GAP: f32 = 3.0;
const EDGE_PADDING: f32 = 3.0;
const FRAME_RADIUS: u8 = 4;

#[derive(Clone, Copy)]
struct PingVisual {
    stroke: Stroke,
    inset: f32,
}

impl PingVisual {
    fn new(options: PingOptions, remaining: f32) -> Self {
        Self {
            stroke: Stroke::new(STROKE_WIDTH, options.color.gamma_multiply(remaining)),
            inset: options.size * remaining.powi(2),
        }
    }

    fn point(self, draw: &mut GeometryPainter<'_>, point: Pos2, viewport: Rect) {
        self.rings(draw, Rect::from_center_size(point, Vec2::ZERO), viewport);
    }

    fn rings(self, draw: &mut GeometryPainter<'_>, rect: Rect, viewport: Rect) {
        let base = rect.size().length() * 0.5 + TARGET_GAP;
        for offset in [self.inset, self.inset * 0.5] {
            let radius = base + offset;
            let bounds = Rect::from_center_size(
                rect.center(),
                Vec2::splat(2.0 * (radius + self.stroke.width)),
            );
            if bounds.is_finite() && viewport.intersects(bounds) {
                draw.draw(Geometry::circle(
                    rect.center(),
                    radius,
                    Color32::TRANSPARENT,
                    self.stroke,
                ));
            }
        }
    }

    fn group(self, draw: &mut GeometryPainter<'_>, rect: Rect, viewport: Rect) {
        let rect = rect.expand(TARGET_GAP + self.inset);
        if rect.is_finite() && viewport.intersects(rect) {
            draw.draw(Geometry::Rectangle {
                rect,
                radius: FRAME_RADIUS,
                fill: Color32::TRANSPARENT,
                stroke: self.stroke,
                placement: StrokeKind::Outside,
            });
        }
    }

    fn edge(
        self,
        context: &RenderContext<'_>,
        draw: &mut GeometryPainter<'_>,
        edge: Edge<'_>,
        width: f32,
    ) {
        let viewport = context.viewport;
        let screen = |point| context.camera.to_screen(point, viewport);
        let outline = Stroke::new(width + EDGE_PADDING, self.stroke.color);
        let bounds = context
            .camera
            .rect_to_world(viewport.expand(outline.width), viewport);
        if bounds.intersects(edge.path.bounds()) {
            match edge.path.curve() {
                Curve::Polyline(points) => {
                    draw.extend(
                        points
                            .array_windows()
                            .filter(|&&[a, b]| bounds.intersects(Rect::from_two_pos(a, b)))
                            .map(|&pair| Geometry::Line(pair.map(screen), outline)),
                    );
                }
                Curve::Quadratic(points) => {
                    draw.draw(Geometry::Quadratic(points.map(screen), outline));
                }
                Curve::Cubic(points) => {
                    draw.draw(Geometry::Cubic(points.map(screen), outline));
                }
            }
        }
        self.point(draw, screen(edge.path.midpoint()), viewport);
    }

    fn paint(
        self,
        canvas: &Canvas,
        ping: &mut super::Ping,
        graph: &(impl Graph + ?Sized),
        renderer: &(impl Renderer + ?Sized),
        draw: &mut GeometryPainter<'_>,
        viewport: Rect,
    ) -> bool {
        let screen = |point| canvas.camera.to_screen(point, viewport);
        let id = match ping.target {
            Target::Point(point) => {
                let point = screen(point);
                if !viewport.contains(point) {
                    return false;
                }
                self.point(draw, point, viewport);
                return true;
            }
            Target::Element(id) => id,
        };
        let Some(index) = ping.resolve(id, graph) else {
            return false;
        };
        if !canvas.spatial.is_visible_candidate(index) {
            return false;
        }
        match index {
            Selection::Node(index) => {
                let rect = graph.node_geometry(index).screen_rect(
                    graph.node(index).position,
                    canvas.camera,
                    viewport,
                );
                if !viewport.intersects(rect) {
                    return false;
                }
                self.rings(draw, rect, viewport);
            }
            Selection::Edge(index) => {
                let edge = graph.edge(index);
                let style =
                    renderer.edge_style(index, edge, canvas.element_state(id), &canvas.style);
                let bounds = canvas
                    .camera
                    .rect_to_world(viewport.expand(style.outer_width() * 0.5), viewport);
                if !edge
                    .path
                    .spatial_chunks()
                    .any(|chunk| bounds.intersects(chunk))
                {
                    return false;
                }
                self.edge(
                    &canvas.render_context(draw.painter(), viewport),
                    draw,
                    edge,
                    style.outer_width(),
                );
            }
            Selection::Group(index) => {
                let bounds = graph.group(index).frame.bounds();
                let rect = Rect::from_min_max(screen(bounds.min), screen(bounds.max));
                if !viewport.intersects(rect) {
                    return false;
                }
                self.group(draw, rect, viewport);
            }
        }
        true
    }
}

impl Canvas {
    pub(crate) fn paint_pings(
        &mut self,
        graph: &(impl Graph + ?Sized),
        renderer: &(impl Renderer + ?Sized),
        viewport: Rect,
        draw: &mut GeometryPainter<'_>,
    ) {
        if self.pings.is_empty() {
            return;
        }
        let now = draw.painter().ctx().input(|input| input.time);
        let mut pings = std::mem::take(&mut self.pings);
        pings.retain_mut(|ping| {
            ping.remaining(now).is_some_and(|remaining| {
                PingVisual::new(ping.options, remaining)
                    .paint(self, ping, graph, renderer, draw, viewport)
            })
        });
        self.pings = pings;
        if !self.pings.is_empty() {
            draw.painter().ctx().request_repaint();
        }
    }
}
