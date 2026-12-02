use egui::{Color32, Pos2, Rect, Stroke, StrokeKind};
use smallvec::SmallVec;

use crate::{Geometry, GeometryPainter, NodeShape, NodeVisual, ShapeKind};

pub(super) fn paint(
    painter: &mut GeometryPainter<'_>,
    opacity: f32,
    visual: &NodeVisual,
    stroke: Stroke,
) {
    let style = &visual.style;
    if let Some(halo) = style.halo {
        paint_shape(
            painter,
            visual.shape,
            visual.rect.expand(4.0),
            StrokeKind::Outside,
            Ink {
                fill: Color32::TRANSPARENT,
                stroke: halo,
                separate: false,
            },
        );
    }
    let separate = !stroke.is_empty()
        && style.fill != Color32::TRANSPARENT
        && (!style.fill.is_opaque() || !stroke.color.is_opaque() || opacity != 1.0);
    paint_shape(
        painter,
        visual.shape,
        visual.rect,
        StrokeKind::Inside,
        Ink {
            fill: style.fill,
            stroke,
            separate,
        },
    );
}

struct Ink {
    fill: Color32,
    stroke: Stroke,
    separate: bool,
}

impl Ink {
    fn draw<'a>(
        self,
        painter: &mut GeometryPainter<'_>,
        shape: impl Fn(Color32, Stroke) -> Geometry<'a>,
    ) {
        let fill = if self.separate {
            painter.draw(shape(self.fill, Stroke::NONE));
            Color32::TRANSPARENT
        } else {
            self.fill
        };
        painter.draw(shape(fill, self.stroke));
    }
}

fn paint_shape(
    painter: &mut GeometryPainter<'_>,
    node: Option<NodeShape>,
    rect: Rect,
    placement: StrokeKind,
    ink: Ink,
) {
    let center = rect.center();
    let size = rect.size();
    let radius = size * 0.5;
    let circle = |fill, stroke| Geometry::circle(center, radius.x, fill, stroke);
    let Some(node) = node else {
        ink.draw(painter, circle);
        return;
    };
    match node.kind() {
        ShapeKind::Circle => ink.draw(painter, circle),
        ShapeKind::Ellipse => ink.draw(painter, |fill, stroke| Geometry::Ellipse {
            center,
            radius,
            fill,
            stroke,
        }),
        ShapeKind::Rectangle if node.corner_radius().get() == 0.0 => {
            ink.draw(painter, |fill, stroke| Geometry::Rectangle {
                rect,
                radius: 0,
                fill,
                stroke,
                placement,
            });
        }
        _ => {
            let mut outline = SmallVec::<[Pos2; 8]>::with_capacity(node.outline_capacity());
            node.outline(|point| {
                outline.push(center + point.to_vec2() / node.size() * size);
            });
            ink.draw(painter, |fill, stroke| Geometry::ConvexPolygon {
                points: &outline,
                fill,
                stroke,
            });
        }
    }
}
