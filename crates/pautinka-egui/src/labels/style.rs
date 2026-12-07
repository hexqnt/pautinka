use std::sync::Arc;

use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::{Geometry, GeometryPainter};

/// Ореол из восьми смещённых копий текста; для тонкой обводки достаточно 1–2 экранных точек.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelHalo {
    width: f32,
    pub color: Color32,
}

impl LabelHalo {
    /// Ширина должна быть конечной и неотрицательной.
    pub fn new(width: f32, color: Color32) -> Option<Self> {
        (width.is_finite() && width >= 0.0).then_some(Self { width, color })
    }

    pub const fn width(self) -> f32 {
        self.width
    }
}

/// Подложка вокруг границ текста; отступ задан в экранных точках.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelBackground {
    padding: f32,
    pub color: Color32,
    pub corner_radius: u8,
}

impl LabelBackground {
    /// Отступ должен быть конечным и неотрицательным.
    pub fn new(padding: f32, color: Color32) -> Option<Self> {
        (padding.is_finite() && padding >= 0.0).then_some(Self {
            padding,
            color,
            corner_radius: 2,
        })
    }

    pub const fn padding(self) -> f32 {
        self.padding
    }
}

/// Общее оформление подписей вершин и рёбер; размеры не зависят от масштаба камеры.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelStyle {
    pub font: FontId,
    pub color: Color32,
    pub halo: Option<LabelHalo>,
    pub background: Option<LabelBackground>,
}

impl Default for LabelStyle {
    fn default() -> Self {
        Self {
            font: FontId::proportional(11.0),
            color: Color32::from_rgb(218, 227, 237),
            halo: None,
            background: None,
        }
    }
}

impl LabelStyle {
    // egui принимает String; все проходы используют одинаковый ключ кеша измеренного текста.
    pub(crate) fn layout(&self, painter: &Painter, text: &str) -> Arc<Galley> {
        painter.layout_no_wrap(text.into(), self.font.clone(), self.color)
    }

    /// Дополнительный вылет оформления за границы текста.
    pub fn padding(&self) -> f32 {
        self.halo
            .map_or(0.0, LabelHalo::width)
            .max(self.background.map_or(0.0, LabelBackground::padding))
    }

    /// Границы относительно начала galley, включая оформление и видимые части глифов.
    pub fn bounds(&self, galley: &Galley) -> Rect {
        galley.rect.union(galley.mesh_bounds).expand(self.padding())
    }

    /// Измеряет текст один раз и рисует его тем же способом, что автоматическая раскладка и экспорт.
    pub fn draw(
        &self,
        draw: &mut GeometryPainter<'_>,
        position: Pos2,
        anchor: Align2,
        text: &str,
    ) -> Rect {
        if text.is_empty() {
            return Rect::NOTHING;
        }
        let galley = self.layout(draw.painter(), text);
        let position = anchor.anchor_size(position, galley.size()).min;
        self.draw_galley(draw, position, &galley)
    }

    /// Переиспользует измеренный текст; `position` задаёт начало galley, а не внешних границ оформления.
    pub fn draw_galley(
        &self,
        draw: &mut GeometryPainter<'_>,
        position: Pos2,
        galley: &Arc<Galley>,
    ) -> Rect {
        let text_bounds = galley.rect.union(galley.mesh_bounds);
        let bounds = text_bounds
            .expand(self.padding())
            .translate(position.to_vec2());
        if !galley.mesh_bounds.is_finite()
            || !bounds.is_finite()
            || !bounds.size().is_finite()
            || !bounds.is_positive()
        {
            return Rect::NOTHING;
        }
        if let Some(background) = self.background {
            draw.draw(Geometry::Rectangle {
                rect: text_bounds
                    .expand(background.padding)
                    .translate(position.to_vec2()),
                radius: background.corner_radius,
                fill: background.color,
                stroke: Stroke::NONE,
                placement: egui::StrokeKind::Inside,
            });
        }
        draw.egui(|painter| {
            if let Some(halo) = self.halo.filter(|halo| halo.width > 0.0) {
                let diagonal = std::f32::consts::FRAC_1_SQRT_2;
                for direction in [
                    Vec2::new(-1.0, 0.0),
                    Vec2::new(1.0, 0.0),
                    Vec2::new(0.0, -1.0),
                    Vec2::new(0.0, 1.0),
                    Vec2::new(-diagonal, -diagonal),
                    Vec2::new(diagonal, -diagonal),
                    Vec2::new(-diagonal, diagonal),
                    Vec2::new(diagonal, diagonal),
                ] {
                    painter.galley_with_override_text_color(
                        position + direction * halo.width,
                        Arc::clone(galley),
                        halo.color,
                    );
                }
            }
            painter.galley_with_override_text_color(position, Arc::clone(galley), self.color);
        });
        bounds
    }
}
