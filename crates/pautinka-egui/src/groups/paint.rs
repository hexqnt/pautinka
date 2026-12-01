use egui::{Align2, Color32, Stroke, StrokeKind, Vec2};

use crate::{Geometry, GeometryPainter, Group, GroupState, GroupVisual, RenderContext};

/// Штатная рамка с заголовком; дополнительные символы можно дорисовать в собственном renderer.
pub fn paint_default_group(context: &RenderContext<'_>, group: Group<'_>, visual: &GroupVisual) {
    draw_default_group(
        &mut GeometryPainter::from_egui(context.painter),
        group,
        visual,
    );
}

/// Штатная рамка и заголовок через команды холста.
pub fn draw_default_group(draw: &mut GeometryPainter<'_>, group: Group<'_>, visual: &GroupVisual) {
    let style = &visual.style;
    if let Some(halo) = style.halo {
        draw.draw(Geometry::Rectangle {
            rect: visual.rect.expand(3.0),
            radius: 5,
            fill: Color32::TRANSPARENT,
            stroke: halo,
            placement: StrokeKind::Outside,
        });
    }
    draw.draw(Geometry::Rectangle {
        rect: visual.rect,
        radius: 5,
        fill: style.fill,
        stroke: style.stroke,
        placement: StrokeKind::Inside,
    });
    draw.draw_clipped(
        visual.header_rect,
        Geometry::Rectangle {
            rect: visual.header_rect,
            radius: 0,
            fill: style.header_fill,
            stroke: Stroke::NONE,
            placement: StrokeKind::Inside,
        },
    );
    let mut label_rect = visual.header_rect.shrink2(Vec2::new(6.0, 0.0));
    if let Some(toggle) = visual.toggle_rect {
        let center = toggle.center();
        let radius = toggle.size().min_elem().min(12.0) * 0.3;
        let [start, tip, end] = if group.state == Some(GroupState::Collapsed) {
            [
                center + Vec2::new(-radius * 0.5, -radius),
                center + Vec2::new(radius, 0.0),
                center + Vec2::new(-radius * 0.5, radius),
            ]
        } else {
            [
                center + Vec2::new(-radius, -radius * 0.5),
                center + Vec2::new(0.0, radius),
                center + Vec2::new(radius, -radius * 0.5),
            ]
        };
        let stroke = Stroke::new(1.5, style.label_color);
        draw.draw_clipped(visual.header_rect, Geometry::Line([start, tip], stroke));
        draw.draw_clipped(visual.header_rect, Geometry::Line([tip, end], stroke));
        label_rect.min.x = toggle.max.x + 4.0;
    }
    if label_rect.is_positive() {
        draw.egui(|painter| {
            painter
                .with_clip_rect(label_rect.intersect(visual.header_rect))
                .text(
                    label_rect.left_center(),
                    Align2::LEFT_CENTER,
                    group.label,
                    style.label_font.clone(),
                    style.label_color,
                );
        });
    }
}
