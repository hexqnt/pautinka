use egui::{
    Color32, Context, Shape,
    epaint::{CircleShape, CubicBezierShape, EllipseShape, QuadraticBezierShape, RectShape},
};
use pautinka_egui::Geometry;

/// Представляет команды холста как фигуры для проверок геометрии в `egui_kittest` без окна.
pub fn install(ctx: &Context) {
    pautinka_egui::geometry_probe::install(ctx, |painter, clip, geometry| {
        painter.with_clip_rect(clip).add(shape(geometry));
    });
}

fn shape(geometry: Geometry<'_>) -> Shape {
    match geometry {
        Geometry::Line(points, stroke) => Shape::line_segment(points, stroke),
        Geometry::Polyline(points, stroke) => Shape::line(points.to_vec(), stroke),
        Geometry::Quadratic(points, stroke) => Shape::QuadraticBezier(
            QuadraticBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke),
        ),
        Geometry::Cubic(points, stroke) => Shape::CubicBezier(
            CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke),
        ),
        Geometry::Circle {
            center,
            radius,
            fill,
            stroke,
        } => Shape::Circle(CircleShape {
            center,
            radius,
            fill,
            stroke,
        }),
        Geometry::Ellipse {
            center,
            radius,
            fill,
            stroke,
        } => Shape::Ellipse(EllipseShape {
            center,
            radius,
            fill,
            stroke,
            angle: 0.0,
        }),
        Geometry::Rectangle {
            rect,
            radius,
            fill,
            stroke,
            placement,
        } => Shape::Rect(RectShape::new(rect, radius, fill, stroke, placement)),
        Geometry::ConvexPolygon {
            points,
            fill,
            stroke,
        } => Shape::convex_polygon(points.to_vec(), fill, stroke),
    }
}
