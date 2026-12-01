use egui::{
    Color32, Shape, Stroke, StrokeKind,
    epaint::{ColorMode, PathStroke},
};

use super::{ExportError, Fonts, circle, cubic, ellipse, path, points, quadratic, rectangle, text};

fn stroke(stroke: &PathStroke) -> Result<Stroke, ExportError> {
    let ColorMode::Solid(color) = stroke.color else {
        return Err(ExportError::UnsupportedShape("gradient strokes"));
    };
    if stroke.kind != StrokeKind::Middle {
        return Err(ExportError::UnsupportedShape("non-centered path strokes"));
    }
    Ok(Stroke::new(stroke.width, color))
}

pub(super) fn shape(out: &mut String, item: &Shape, fonts: &Fonts<'_>) -> Result<(), ExportError> {
    if !matches!(item, Shape::Noop | Shape::Vec(_)) && !item.visual_bounding_rect().is_finite() {
        return Err(ExportError::InvalidGeometry);
    }
    match item {
        Shape::Noop => {}
        Shape::Vec(shapes) => {
            for item in shapes {
                shape(out, item, fonts)?;
            }
        }
        Shape::Circle(s) => circle(out, s.center, s.radius, s.fill, s.stroke),
        Shape::Ellipse(s) => ellipse(out, s.center, s.radius, s.angle, s.fill, s.stroke),
        Shape::LineSegment { points: p, stroke } => path(
            out,
            |out| points(out, p, false),
            Color32::TRANSPARENT,
            *stroke,
        ),
        Shape::Path(s) => path(
            out,
            |out| points(out, &s.points, s.closed),
            s.fill,
            stroke(&s.stroke)?,
        ),
        Shape::QuadraticBezier(s) => quadratic(out, s.points, s.closed, s.fill, stroke(&s.stroke)?),
        Shape::CubicBezier(s) => cubic(out, s.points, s.closed, s.fill, stroke(&s.stroke)?),
        Shape::Rect(s) => {
            if s.brush.is_some() || s.blur_width != 0.0 {
                return Err(ExportError::UnsupportedShape(
                    "textured or blurred rectangles",
                ));
            }
            let radius = s.corner_radius;
            rectangle(
                out,
                s.rect,
                [radius.nw, radius.ne, radius.se, radius.sw],
                s.angle,
                s.stroke_kind,
                s.fill,
                s.stroke,
            );
        }
        Shape::Text(s) => text::paint(out, s, fonts)?,
        Shape::Mesh(_) => {
            return Err(ExportError::UnsupportedShape(
                "triangle meshes and textures",
            ));
        }
        Shape::Callback(_) => return Err(ExportError::UnsupportedShape("GPU callbacks")),
        Shape::Band(_) => return Err(ExportError::UnsupportedShape("variable-width bands")),
    }
    Ok(())
}
