use egui::{Align2, Pos2, Rect, Stroke};
use smallvec::SmallVec;

use crate::{
    Edge, EdgeStyle, Geometry, GeometryPainter, RenderContext, TravelDirection,
    crossings::EdgeSections, geometry::Curve, playback::Morph, render::bezier,
};

use super::super::pattern::Pattern;

pub(super) fn arrow_segments(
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

pub(super) fn paint_morph(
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

pub(super) fn paint_label(
    super::EdgePaint { context, draw }: super::EdgePaint<'_, '_>,
    labels: Option<&mut crate::labels::LabelFrame>,
    renderer: &(impl crate::Renderer + ?Sized),
    index: usize,
    edge: Edge<'_>,
    state: crate::ElementState,
    position: Pos2,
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
        if let Some(frame) = labels {
            frame.edge_label(rect);
        }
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

pub(super) fn paint_arrows(draw: &mut GeometryPainter<'_>, arrows: &[[Pos2; 2]], stroke: Stroke) {
    if !arrows.is_empty() {
        draw.extend(arrows.iter().map(|&points| Geometry::Line(points, stroke)));
    }
}

pub(super) fn paint_static_edge(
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
