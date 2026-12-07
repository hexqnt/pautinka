use std::ops::Range;

use egui::{Align2, Pos2, Rect, Stroke};
use smallvec::SmallVec;

use crate::{
    Canvas, CrossingOptions, DetailLevel, Direction, Edge, EdgeMotion, EdgeStyle, EdgeTrack,
    ElementId, Geometry, GeometryPainter, RenderContext, TravelDirection,
    crossings::{AnimationSection, BridgeScratch, CrossingView, EdgeSections},
    geometry::Curve,
    playback::{Morph, PlaybackFrame, RouteFrame},
    render::bezier,
};

use super::{
    animation::{Flow, Mark, curve_segments, measured_length},
    pattern::Pattern,
};

const BRIDGE_BACKGROUND_PADDING: f32 = 3.0;

struct AnimatedBridge {
    edge: usize,
    start: f32,
    marks: Range<usize>,
    replaces_pattern: bool,
    hide_underlay: bool,
}

struct FlowMark {
    mark: Mark,
    outline: bool,
}

struct EdgeFlow {
    flow: Flow,
    route: bool,
}

struct EdgePaint<'a, 'b> {
    context: &'a RenderContext<'a>,
    draw: &'a mut GeometryPainter<'b>,
}

#[derive(Default)]
struct AnimationMarks {
    body: smallvec::SmallVec<[Mark; 16]>,
    bridge_marks: smallvec::SmallVec<[FlowMark; 8]>,
    bridges: smallvec::SmallVec<[AnimatedBridge; 4]>,
    route_head: Option<Mark>,
}

impl AnimationMarks {
    fn flush_body(draw: &mut GeometryPainter<'_>, marks: &mut SmallVec<[Mark; 16]>) {
        if !marks.is_empty() {
            draw.extend(marks.drain(..).map(|mark| mark.geometry(None)));
        }
    }

    fn paint_flows(
        &mut self,
        EdgePaint { context, draw }: EdgePaint<'_, '_>,
        index: usize,
        sections: &EdgeSections<'_>,
        options: CrossingOptions,
        flows: &mut [EdgeFlow],
        style: EdgeStyle,
    ) -> bool {
        let replaces_pattern = flows.iter().any(|flow| flow.flow.replaces_pattern());
        let revealing = flows.iter().any(|flow| flow.flow.is_reveal());
        let halo = style.halo.filter(|_| replaces_pattern);
        // При выделении откладываем основной рисунок, чтобы весь halo лежал под ним.
        sections.animated(options, context.camera.zoom, |section| match section {
            AnimationSection::Body(curve) => {
                flow_marks(
                    context,
                    curve,
                    flows,
                    &mut self.route_head,
                    |FlowMark { mark, outline }| {
                        if let Some(halo) = halo {
                            if outline {
                                draw.draw(mark.geometry(Some(halo)));
                            }
                        } else if self.body.len() == self.body.inline_size() {
                            // Сбрасываем отметки, пока они помещаются во встроенном буфере.
                            Self::flush_body(draw, &mut self.body);
                        }
                        self.body.push(mark);
                    },
                );
            }
            AnimationSection::Gap(length) => {
                let length = f64::from(length) * f64::from(context.camera.zoom);
                for flow in &mut *flows {
                    flow.flow.advance(length);
                }
            }
            AnimationSection::Bridge { start, points } => {
                let first = self.bridge_marks.len();
                flow_marks(
                    context,
                    Curve::Polyline(points),
                    flows,
                    &mut self.route_head,
                    |mark| self.bridge_marks.push(mark),
                );
                let end = self.bridge_marks.len();
                if replaces_pattern || first < end {
                    self.bridges.push(AnimatedBridge {
                        edge: index,
                        start,
                        marks: first..end,
                        replaces_pattern,
                        hide_underlay: revealing && first == end,
                    });
                }
            }
        });
        Self::flush_body(draw, &mut self.body);
        flows.iter().any(|flow| flow.flow.visible)
    }

    fn bridge(&self, edge: usize, start: f32) -> Option<&AnimatedBridge> {
        // Рёбра и дуги добавляются в порядке индексов и расстояний.
        let index = self
            .bridges
            .binary_search_by(|bridge| {
                bridge
                    .edge
                    .cmp(&edge)
                    .then_with(|| bridge.start.total_cmp(&start))
            })
            .ok()?;
        self.bridges.get(index)
    }
}

impl Canvas {
    pub(super) fn paint_edges(
        &self,
        graph: &(impl crate::Graph + ?Sized),
        renderer: &(impl crate::Renderer + ?Sized),
        context: &RenderContext<'_>,
        playback_frame: Option<PlaybackFrame>,
        draw: &mut GeometryPainter<'_>,
        bridge_scratch: &mut BridgeScratch,
    ) -> Option<Mark> {
        let viewport = context.viewport;
        let painter = context.painter;
        let feathering = painter
            .ctx()
            .tessellation_options(|options| options.feathering_size_in_pixels.max(0.0));
        let feather_margin =
            std::f32::consts::SQRT_2 * (1.0 + feathering) / painter.ctx().pixels_per_point();
        let bridge_margin = self.crossing_margin();
        let bridge_crowds = bridge_scratch.start(&self.crossings, bridge_margin > 0.0);
        let width = |index| self.crossing_width(graph, renderer, index);
        let crossings = crate::crossings::CrossingView {
            graph,
            defaults: self.style.crossings,
            overrides: &self.crossing_overrides,
            zoom: self.camera.zoom,
            width: &width,
            bridge_crowds,
        };
        let mut time = playback_frame.map(|frame| frame.time);
        let playback = self.playback.as_deref().zip(time);
        let route = playback_frame.and_then(|frame| frame.route);
        let motion_margin = playback_frame.map_or(0.0, |frame| frame.margin);
        let mut repaint = playback_frame.is_some_and(|frame| frame.repaint);
        let morphs = playback_frame.is_some_and(|frame| frame.morphs);
        // Маркеры мостиков рисуются после их подложки в порядке рёбер и расстояний.
        let mut marks = AnimationMarks::default();
        let mut flows = smallvec::SmallVec::<[EdgeFlow; 3]>::new();
        if let Some(RouteFrame::Transfer {
            edge_index,
            position,
            options,
        }) = route
        {
            let edge = graph.edge(edge_index);
            let color = options.color().unwrap_or_else(|| {
                let state = self.element_state(ElementId::Edge(edge.id));
                renderer
                    .edge_style(edge_index, edge, state, &self.style)
                    .stroke
                    .color
            });
            marks.route_head = Some(Mark::Circle {
                center: context.camera.to_screen(position, viewport),
                radius: options.diameter() * 0.5,
                color,
            });
        }
        let mut section_scratch = crate::crossings::SectionScratch::default();
        for &index in &self.spatial.visible_edges {
            let edge = graph.edge(index);
            let state = self.element_state(ElementId::Edge(edge.id));
            let style = renderer.edge_style(index, edge, state, &self.style);
            let options = crossings.options(index);
            let events = playback
                .and_then(|(playback, now)| playback.edge(edge.id).map(|events| (events, now)));
            let morph = events.and_then(|(events, now)| events.morph(now));
            let margin = graph
                .edge_screen_margin(index)
                .max(style.arrow_size.length())
                .max(style.outer_width())
                .max(motion_margin)
                + options.margin()
                + feather_margin;
            let clip = viewport.expand(margin);
            let bounds = self.camera.rect_to_world(clip, viewport);
            if !bounds.intersects(morph.map_or_else(|| edge.path.bounds(), Morph::bounds)) {
                continue;
            }
            let full = self.detail == DetailLevel::Full || state.emphasized();
            if let Some(morph) = morph {
                paint_morph(context, edge, style, clip, full, morph, draw);
                if full && self.labels {
                    paint_label(
                        context,
                        renderer,
                        index,
                        edge,
                        state,
                        morph.midpoint(),
                        draw,
                    );
                }
                continue;
            }
            let sections = self
                .crossings
                .sections(index, edge, &crossings, &mut section_scratch);
            let reveal = events.and_then(|(events, now)| events.reveal(now));
            flows.clear();
            let mut measured = None;
            let mut length =
                || *measured.get_or_insert_with(|| measured_length(context, &sections, options));
            if let Some((direction, progress)) = reveal {
                flows.push(EdgeFlow {
                    flow: Flow::reveal(context, style, length(), direction, progress),
                    route: false,
                });
            } else {
                if self.edge_animations_enabled
                    && full
                    && !edge.direction.arrows().is_empty()
                    && let Some(motion) = renderer.edge_motion(index, edge, state)
                {
                    let now = *time.get_or_insert_with(|| {
                        self.edge_playback_time(painter.ctx()).unwrap_or(f64::NAN)
                    });
                    append_motion(context, edge, style, motion, now, &mut length, &mut flows);
                }
                if let Some(&progress) = self
                    .edge_progress
                    .as_deref()
                    .and_then(|edges| edges.get(&edge.id))
                {
                    flows.push(EdgeFlow {
                        flow: Flow::progress(context, length(), progress),
                        route: false,
                    });
                }
                if let Some((events, now)) = events {
                    flows.extend(events.packets(now).filter_map(|packet| {
                        Flow::packet(context, length(), style.stroke.color, packet)
                            .map(|flow| EdgeFlow { flow, route: false })
                    }));
                }
                if let Some(RouteFrame::Edge(id, packet)) = route
                    && id == edge.id
                    && let Some(flow) = Flow::packet(context, length(), style.stroke.color, packet)
                {
                    flows.push(EdgeFlow { flow, route: true });
                }
            }
            let animated_pattern = flows.iter().any(|flow| flow.flow.replaces_pattern());
            let arrows = if full {
                arrow_segments(context, edge, style, clip, reveal, None)
            } else {
                smallvec::SmallVec::new()
            };
            if !animated_pattern {
                paint_static_edge(context, &sections, style, bounds, &arrows, draw);
            }
            if !flows.is_empty() {
                repaint |= marks.paint_flows(
                    EdgePaint { context, draw },
                    index,
                    &sections,
                    options,
                    &mut flows,
                    style,
                );
                if animated_pattern {
                    for stroke in style.strokes() {
                        paint_arrows(draw, &arrows, stroke);
                    }
                }
            }
            if full && self.labels && reveal.is_none_or(|(_, progress)| progress >= 0.5) {
                paint_label(
                    context,
                    renderer,
                    index,
                    edge,
                    state,
                    edge.path.midpoint(),
                    draw,
                );
            }
            if reveal.is_none() {
                renderer.draw_edge_overlay(context, draw, index, edge, state);
            }
        }
        if bridge_margin > 0.0 {
            for &index in &self.spatial.visible_edges {
                let options = crossings.options(index);
                if options.mode != crate::CrossingMode::Bridge {
                    continue;
                }
                let edge = graph.edge(index);
                if morphs
                    && playback.is_some_and(|(playback, now)| {
                        playback
                            .edge(edge.id)
                            .is_some_and(|events| events.morph(now).is_some())
                    })
                {
                    continue;
                }
                let state = self.element_state(ElementId::Edge(edge.id));
                let style = renderer.edge_style(index, edge, state, &self.style);
                let margin = graph
                    .edge_screen_margin(index)
                    .max(style.outer_width())
                    .max(motion_margin)
                    + options.margin()
                    + feather_margin
                    + BRIDGE_BACKGROUND_PADDING;
                let clip = viewport.expand(margin);
                self.paint_bridges(
                    EdgePaint { context, draw },
                    index,
                    style,
                    self.camera.rect_to_world(clip, viewport),
                    &crossings,
                    &marks,
                );
            }
        }
        if repaint && !self.edge_playback_paused() {
            painter.ctx().request_repaint();
        }
        marks.route_head
    }

    fn paint_bridges<G: crate::Graph + ?Sized>(
        &self,
        EdgePaint { context, draw }: EdgePaint<'_, '_>,
        index: usize,
        style: EdgeStyle,
        bounds: Rect,
        crossings: &CrossingView<'_, G>,
        animation: &AnimationMarks,
    ) {
        let pattern = Pattern::new(style.pattern, style.stroke.width);
        self.crossings
            .bridge_sections(index, None, crossings, |start, points| {
                if !bounds.intersects(Rect::from_points(points)) {
                    return;
                }
                let bridge = animation.bridge(index, start);
                if bridge.is_some_and(|bridge| bridge.hide_underlay) {
                    return;
                }
                let points: smallvec::SmallVec<[_; 32]> = points
                    .iter()
                    .map(|&p| context.camera.to_screen(p, context.viewport))
                    .collect();
                // Подложка скрывает нижнее ребро; её рисуем до halo и основного штриха.
                draw.draw(Geometry::Polyline(
                    &points,
                    egui::Stroke::new(
                        style.outer_width() + BRIDGE_BACKGROUND_PADDING,
                        self.style.background,
                    ),
                ));
                let marks = bridge.map_or(&[][..], |bridge| {
                    &animation.bridge_marks[bridge.marks.clone()]
                });
                if bridge.is_some_and(|bridge| bridge.replaces_pattern) {
                    if let Some(halo) = style.halo {
                        for mark in marks.iter().filter(|mark| mark.outline) {
                            draw.draw(mark.mark.geometry(Some(halo)));
                        }
                    }
                } else {
                    for stroke in style.strokes() {
                        pattern.paint(draw, &points, stroke);
                    }
                }
                for mark in marks {
                    draw.draw(mark.mark.geometry(None));
                }
            });
    }
}

fn flow_marks(
    context: &RenderContext<'_>,
    curve: Curve<'_>,
    flows: &mut [EdgeFlow],
    route_head: &mut Option<Mark>,
    mut emit: impl FnMut(FlowMark),
) {
    for flow in &mut *flows {
        flow.flow.begin_section();
    }
    curve_segments(context, curve, |segment| {
        for flow in &mut *flows {
            let outline = flow.flow.replaces_pattern();
            let route = flow.route;
            flow.flow.segment(&segment, |mark| {
                if route && matches!(mark, Mark::Circle { .. }) {
                    *route_head = Some(mark);
                } else {
                    emit(FlowMark { mark, outline });
                }
            });
        }
    });
}

fn append_motion(
    context: &RenderContext<'_>,
    edge: Edge<'_>,
    style: EdgeStyle,
    motion: EdgeMotion,
    time: f64,
    mut length: impl FnMut() -> f64,
    flows: &mut smallvec::SmallVec<[EdgeFlow; 3]>,
) {
    let mut add = |track: EdgeTrack, direction| {
        if let Some(flow) =
            Flow::periodic(context, track, edge, style, time, direction, &mut length)
        {
            flows.push(EdgeFlow { flow, route: false });
        }
    };
    match motion {
        EdgeMotion::Shared(track) => add(track, None),
        EdgeMotion::Directional { forward, reverse } => {
            if matches!(edge.direction, Direction::Forward | Direction::Both)
                && let Some(track) = forward
            {
                add(track, Some(TravelDirection::Forward));
            }
            if matches!(edge.direction, Direction::Reverse | Direction::Both)
                && let Some(track) = reverse
            {
                add(track, Some(TravelDirection::Reverse));
            }
        }
    }
}

fn arrow_segments(
    context: &RenderContext<'_>,
    edge: Edge<'_>,
    style: EdgeStyle,
    clip: Rect,
    reveal: Option<(TravelDirection, f64)>,
    morph: Option<&Morph>,
) -> smallvec::SmallVec<[[Pos2; 2]; 4]> {
    let mut arrows = smallvec::SmallVec::new();
    for &reverse in edge.direction.arrows() {
        if let Some((direction, progress)) = reveal {
            let arrow = if reverse { 0.2 } else { 0.8 };
            if direction.path_fraction(arrow) > progress {
                continue;
            }
        }
        let sample = morph.map_or_else(
            || edge.path.arrow_sample(reverse),
            |morph| morph.arrow(reverse),
        );
        let tip = context.camera.to_screen(sample.position, context.viewport);
        if clip.contains(tip) {
            let back = tip - sample.tangent * style.arrow_size.x;
            let normal = sample.tangent.rot90() * style.arrow_size.y;
            arrows.extend([[back + normal, tip], [back - normal, tip]]);
        }
    }
    arrows
}

fn paint_morph(
    context: &RenderContext<'_>,
    edge: Edge<'_>,
    style: EdgeStyle,
    clip: Rect,
    full: bool,
    morph: &Morph,
    draw: &mut GeometryPainter<'_>,
) {
    let pattern = Pattern::new(style.pattern, style.stroke.width);
    let points: smallvec::SmallVec<[_; 64]> = morph
        .points()
        .iter()
        .map(|&point| context.camera.to_screen(point, context.viewport))
        .collect();
    let arrows = if full {
        arrow_segments(context, edge, style, clip, None, Some(morph))
    } else {
        smallvec::SmallVec::new()
    };
    for stroke in style.strokes() {
        pattern.paint(draw, &points, stroke);
        paint_arrows(draw, &arrows, stroke);
    }
}

fn paint_label(
    context: &RenderContext<'_>,
    renderer: &(impl crate::Renderer + ?Sized),
    index: usize,
    edge: Edge<'_>,
    state: crate::ElementState,
    position: Pos2,
    draw: &mut GeometryPainter<'_>,
) {
    let Some(label) = renderer.edge_label(index).filter(|label| !label.is_empty()) else {
        return;
    };
    let style = renderer.edge_label_style(index, edge, state, context.style);
    let galley = style.layout(context.painter, label);
    let position = Align2::CENTER_BOTTOM
        .anchor_size(
            context.camera.to_screen(position, context.viewport),
            galley.size(),
        )
        .min;
    let rect = style.bounds(&galley).translate(position.to_vec2());
    if galley.mesh_bounds.is_finite()
        && rect.is_finite()
        && rect.size().is_finite()
        && rect.is_positive()
    {
        renderer.draw_edge_label(
            context,
            draw,
            edge,
            &crate::labels::EdgeLabelVisual {
                index,
                state,
                position,
                galley: &galley,
                rect,
                style: &style,
            },
        );
    }
}

fn paint_arrows(draw: &mut GeometryPainter<'_>, arrows: &[[Pos2; 2]], stroke: Stroke) {
    if !arrows.is_empty() {
        draw.extend(arrows.iter().map(|&points| Geometry::Line(points, stroke)));
    }
}

fn paint_static_edge(
    context: &RenderContext<'_>,
    sections: &EdgeSections<'_>,
    style: EdgeStyle,
    bounds: Rect,
    arrows: &[[Pos2; 2]],
    draw: &mut GeometryPainter<'_>,
) {
    let screen = |point| context.camera.to_screen(point, context.viewport);
    let pattern = Pattern::new(style.pattern, style.stroke.width);
    let mut flattened = SmallVec::<[SmallVec<[Pos2; 32]>; 2]>::new();
    for stroke in style.strokes() {
        let mut section = 0;
        sections.curves(|curve| {
            let controls = match curve {
                Curve::Polyline([a, b]) if pattern.is_solid() => {
                    if bounds.intersects(Rect::from_two_pos(*a, *b)) {
                        draw.draw(Geometry::Line([screen(*a), screen(*b)], stroke));
                    }
                    return;
                }
                Curve::Polyline(points) => {
                    if bounds.intersects(Rect::from_points(points)) {
                        let points: SmallVec<[_; 8]> = points.iter().copied().map(screen).collect();
                        pattern.paint(draw, &points, stroke);
                    }
                    return;
                }
                Curve::Quadratic(points) => {
                    let points = points.map(screen);
                    if pattern.is_solid() {
                        draw.draw(Geometry::Quadratic(points, stroke));
                        return;
                    }
                    bezier::cubic(points)
                }
                Curve::Cubic(points) => {
                    let points = points.map(screen);
                    if pattern.is_solid() {
                        draw.draw(Geometry::Cubic(points, stroke));
                        return;
                    }
                    points
                }
            };
            if flattened.len() == section {
                let mut points = SmallVec::from_slice(&controls[..1]);
                bezier::flatten(controls, 0.25, |point| points.push(point));
                flattened.push(points);
            }
            pattern.paint(draw, &flattened[section], stroke);
            section += 1;
        });
        paint_arrows(draw, arrows, stroke);
    }
}
