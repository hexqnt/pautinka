mod bounds;
mod text;

use std::fmt::Write as _;

use egui::{Color32, FontDefinitions, Pos2, Rect, Stroke, StrokeKind, Vec2, emath::TSTransform};

use crate::Geometry;

use super::{
    ExportError,
    record::{Content, Fragment, Item},
};
use text::Fonts;

pub(super) fn document<'a>(
    items: impl Iterator<Item = Item<'a>>,
    bounds: Rect,
    background: Option<Color32>,
    fonts: &FontDefinitions,
) -> Result<String, ExportError> {
    let fonts = Fonts::new(fonts)?;
    let mut out = String::new();
    write!(out, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">", bounds.width(), bounds.height(), bounds.min.x, bounds.min.y, bounds.width(), bounds.height()).unwrap();
    if let Some(color) = background {
        write!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
            bounds.min.x,
            bounds.min.y,
            bounds.width(),
            bounds.height()
        )
        .unwrap();
        paint(&mut out, color, Stroke::NONE);
        out.push_str("/>");
    }
    let mut active_clip = None;
    for (i, item) in items.enumerate() {
        let clip = item.clip.intersect(bounds);
        if !clip.is_positive() {
            continue;
        }
        if active_clip != Some(clip) {
            if active_clip.is_some() {
                out.push_str("</g>");
            }
            write!(out, "<defs><clipPath id=\"c{i}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath></defs><g clip-path=\"url(#c{i})\">", clip.min.x, clip.min.y, clip.width(), clip.height()).unwrap();
            active_clip = Some(clip);
        }
        match item.content {
            Content::Geometry(fragment, transform) => {
                write_fragment(&mut out, fragment, transform)?;
            }
            Content::Text(text) => {
                if !text.visual_bounding_rect().is_finite() {
                    return Err(ExportError::InvalidGeometry);
                }
                text::paint(&mut out, text, &fonts)?;
            }
            Content::Unsupported => {
                return Err(ExportError::UnsupportedShape(
                    "egui geometry; use GeometryPainter",
                ));
            }
        }
    }
    if active_clip.is_some() {
        out.push_str("</g>");
    }
    out.push_str("</svg>");
    Ok(out)
}

fn write_fragment(
    out: &mut String,
    fragment: &Fragment,
    transform: TSTransform,
) -> Result<(), ExportError> {
    if !fragment.valid || !transform.is_valid() || !transform.translation.is_finite() {
        return Err(ExportError::InvalidGeometry);
    }
    if transform == TSTransform::IDENTITY {
        out.push_str(&fragment.content);
    } else {
        let translation = transform.translation;
        write!(
            out,
            "<g transform=\"translate({} {}) scale({})\">",
            translation.x, translation.y, transform.scaling,
        )
        .unwrap();
        out.push_str(&fragment.content);
        out.push_str("</g>");
    }
    Ok(())
}

fn color(out: &mut String, attribute: &str, color: Color32) {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    write!(
        out,
        " {attribute}=\"#{r:02x}{g:02x}{b:02x}\" {attribute}-opacity=\"{}\"",
        f32::from(a) / 255.0
    )
    .unwrap();
}

fn paint(out: &mut String, fill: Color32, stroke: Stroke) {
    color(out, "fill", fill);
    color(out, "stroke", stroke.color);
    write!(
        out,
        " stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        stroke.width.max(0.0)
    )
    .unwrap();
}

fn points(out: &mut String, points: &[Pos2], close: bool) {
    for (i, p) in points.iter().enumerate() {
        write!(out, "{}{} {} ", if i == 0 { 'M' } else { 'L' }, p.x, p.y).unwrap();
    }
    if close {
        out.push('Z');
    }
}

fn path(out: &mut String, data: impl FnOnce(&mut String), fill: Color32, stroke: Stroke) {
    out.push_str("<path d=\"");
    data(out);
    out.push('"');
    paint(out, fill, stroke);
    out.push_str("/>");
}

fn circle(out: &mut String, center: Pos2, radius: f32, fill: Color32, stroke: Stroke) {
    write!(
        out,
        "<circle cx=\"{}\" cy=\"{}\" r=\"{radius}\"",
        center.x, center.y
    )
    .unwrap();
    paint(out, fill, stroke);
    out.push_str("/>");
}

fn ellipse(out: &mut String, center: Pos2, radius: Vec2, fill: Color32, stroke: Stroke) {
    write!(
        out,
        "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"",
        center.x, center.y, radius.x, radius.y,
    )
    .unwrap();
    paint(out, fill, stroke);
    out.push_str("/>");
}

fn quadratic(out: &mut String, [a, b, c]: [Pos2; 3], stroke: Stroke) {
    path(
        out,
        |out| {
            write!(out, "M{} {} Q{} {} {} {}", a.x, a.y, b.x, b.y, c.x, c.y).unwrap();
        },
        Color32::TRANSPARENT,
        stroke,
    );
}

fn cubic(out: &mut String, [a, b, c, d]: [Pos2; 4], stroke: Stroke) {
    path(
        out,
        |out| {
            write!(
                out,
                "M{} {} C{} {} {} {} {} {}",
                a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y
            )
            .unwrap();
        },
        Color32::TRANSPARENT,
        stroke,
    );
}

fn rectangle(
    out: &mut String,
    rect: Rect,
    radius: u8,
    placement: StrokeKind,
    fill: Color32,
    stroke: Stroke,
) {
    let inset = match placement {
        StrokeKind::Inside => stroke.width * 0.5,
        StrokeKind::Middle => 0.0,
        StrokeKind::Outside => -stroke.width * 0.5,
    };
    let rect = rect.shrink(inset);
    if rect.is_positive() {
        let limit = rect.width().min(rect.height()) * 0.5;
        let radius = (f32::from(radius) - inset).clamp(0.0, limit);
        path(out, |out| rounded_rect(out, rect, radius), fill, stroke);
    }
}

pub(super) fn geometry(
    out: &mut String,
    command: Geometry<'_>,
    opacity: f32,
) -> Result<Rect, ExportError> {
    let tint = |color: Color32| {
        if color == Color32::PLACEHOLDER || opacity == 1.0 {
            color
        } else {
            color.gamma_multiply(opacity)
        }
    };
    let ink = |fill, stroke: Stroke| (tint(fill), Stroke::new(stroke.width, tint(stroke.color)));
    match command {
        Geometry::Line(positions, stroke) => {
            polygon(out, &positions, false, ink(Color32::TRANSPARENT, stroke))
        }
        Geometry::Polyline(positions, stroke) => {
            polygon(out, positions, false, ink(Color32::TRANSPARENT, stroke))
        }
        Geometry::ConvexPolygon {
            points: positions,
            fill,
            stroke,
        } => polygon(out, positions, true, ink(fill, stroke)),
        Geometry::Quadratic(positions, stroke) => {
            let (fill, stroke) = ink(Color32::TRANSPARENT, stroke);
            check_points(&positions)?;
            let bounds = checked_bounds(
                fill,
                stroke,
                bounds::bezier(positions).expand(stroke.width * 0.5),
            )?;
            quadratic(out, positions, stroke);
            Ok(bounds)
        }
        Geometry::Cubic(positions, stroke) => {
            let (fill, stroke) = ink(Color32::TRANSPARENT, stroke);
            check_points(&positions)?;
            let bounds = checked_bounds(
                fill,
                stroke,
                bounds::bezier(positions).expand(stroke.width * 0.5),
            )?;
            cubic(out, positions, stroke);
            Ok(bounds)
        }
        Geometry::Circle {
            center,
            radius,
            fill,
            stroke,
        } => {
            let (fill, stroke) = ink(fill, stroke);
            let bounds = checked_bounds(
                fill,
                stroke,
                Rect::from_center_size(center, Vec2::splat(radius * 2.0 + stroke.width)),
            )?;
            circle(out, center, radius, fill, stroke);
            Ok(bounds)
        }
        Geometry::Ellipse {
            center,
            radius,
            fill,
            stroke,
        } => {
            let (fill, stroke) = ink(fill, stroke);
            let bounds = checked_bounds(
                fill,
                stroke,
                Rect::from_center_size(center, radius * 2.0 + Vec2::splat(stroke.width)),
            )?;
            ellipse(out, center, radius, fill, stroke);
            Ok(bounds)
        }
        Geometry::Rectangle {
            rect,
            radius,
            placement,
            fill,
            stroke,
        } => {
            let (fill, stroke) = ink(fill, stroke);
            let expand = match placement {
                StrokeKind::Inside => 0.0,
                StrokeKind::Middle => stroke.width * 0.5,
                StrokeKind::Outside => stroke.width,
            };
            let bounds = checked_bounds(fill, stroke, rect.expand(expand))?;
            rectangle(out, rect, radius, placement, fill, stroke);
            Ok(bounds)
        }
    }
}

fn checked_bounds(fill: Color32, stroke: Stroke, bounds: Rect) -> Result<Rect, ExportError> {
    if (fill == Color32::TRANSPARENT && stroke.is_empty())
        || !stroke.width.is_finite()
        || !bounds.is_finite()
    {
        Err(ExportError::InvalidGeometry)
    } else {
        Ok(bounds)
    }
}

fn check_points(points: &[Pos2]) -> Result<(), ExportError> {
    if points.iter().all(|point| point.is_finite()) {
        Ok(())
    } else {
        Err(ExportError::InvalidGeometry)
    }
}

fn polygon(
    out: &mut String,
    positions: &[Pos2],
    closed: bool,
    (fill, stroke): (Color32, Stroke),
) -> Result<Rect, ExportError> {
    check_points(positions)?;
    let bounds = checked_bounds(
        fill,
        stroke,
        Rect::from_points(positions).expand(stroke.width * 0.5),
    )?;
    path(out, |out| points(out, positions, closed), fill, stroke);
    Ok(bounds)
}

fn rounded_rect(out: &mut String, rect: Rect, radius: f32) {
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    write!(out, "M{} {top} H{}", left + radius, right - radius).unwrap();
    write!(
        out,
        " A{radius} {radius} 0 0 1 {right} {} V{}",
        top + radius,
        bottom - radius
    )
    .unwrap();
    write!(
        out,
        " A{radius} {radius} 0 0 1 {} {bottom} H{}",
        right - radius,
        left + radius
    )
    .unwrap();
    write!(
        out,
        " A{radius} {radius} 0 0 1 {left} {} V{}",
        bottom - radius,
        top + radius
    )
    .unwrap();
    write!(out, " A{radius} {radius} 0 0 1 {} {top} Z", left + radius).unwrap();
}
