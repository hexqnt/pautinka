use std::sync::Arc;

use egui::{Color32, Galley, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::{Geometry, GeometryPainter};

use super::{LabelBackground, LabelHalo, LabelStyle};

const MIN_RETAINED_LABELS: usize = 64;

/// Измеренные подписи с оформлением на момент добавления; шрифт уже учтён в galley.
#[derive(Default)]
pub(crate) struct LabelBuffer {
    commands: Vec<LabelCommand>,
}

impl LabelBuffer {
    pub fn push(
        &mut self,
        clip: Rect,
        position: Pos2,
        galley: &Arc<Galley>,
        style: &LabelStyle,
    ) -> Rect {
        let text_bounds = galley.rect.union(galley.mesh_bounds);
        let bounds = text_bounds
            .expand(style.padding())
            .translate(position.to_vec2());
        if !galley.mesh_bounds.is_finite()
            || !bounds.is_finite()
            || !bounds.size().is_finite()
            || !bounds.is_positive()
        {
            return Rect::NOTHING;
        }
        // Запас в один физический пиксель учитывает округление текста и сглаживание у края.
        if clip.is_positive() && clip.intersects(bounds.expand(1.0 / galley.pixels_per_point)) {
            self.commands.push(LabelCommand {
                clip,
                position,
                text_bounds,
                galley: Arc::clone(galley),
                color: style.color,
                halo: style.halo,
                background: style.background,
            });
        }
        bounds
    }

    pub fn paint(&mut self, draw: &mut GeometryPainter<'_>) {
        if self.commands.is_empty() {
            return;
        }
        // После уменьшения видимой части графа не удерживаем заведомо избыточный буфер.
        let count = self.commands.len();
        if self.commands.capacity() > count.saturating_mul(4).max(MIN_RETAINED_LABELS) {
            self.commands.shrink_to(count.max(MIN_RETAINED_LABELS));
        }
        for label in &self.commands {
            label.paint_background(draw);
        }
        draw.flush();
        for label in &self.commands {
            label.paint_text(&draw.painter().with_clip_rect(label.clip));
        }
        self.commands.clear();
    }
}

struct LabelCommand {
    clip: Rect,
    position: Pos2,
    text_bounds: Rect,
    galley: Arc<Galley>,
    color: Color32,
    halo: Option<LabelHalo>,
    background: Option<LabelBackground>,
}

impl LabelCommand {
    fn paint_background(&self, draw: &mut GeometryPainter<'_>) {
        if let Some(background) = self.background {
            draw.draw_clipped(
                self.clip,
                Geometry::Rectangle {
                    rect: self
                        .text_bounds
                        .expand(background.padding())
                        .translate(self.position.to_vec2()),
                    radius: background.corner_radius,
                    fill: background.color,
                    stroke: Stroke::NONE,
                    placement: egui::StrokeKind::Inside,
                },
            );
        }
    }

    fn paint_text(&self, painter: &Painter) {
        let foreground = Shape::galley_with_override_text_color(
            self.position,
            Arc::clone(&self.galley),
            self.color,
        );
        if let Some(halo) = self.halo.filter(|halo| halo.width() > 0.0) {
            let diagonal = std::f32::consts::FRAC_1_SQRT_2;
            let shapes = [
                Vec2::new(-1.0, 0.0),
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, -1.0),
                Vec2::new(0.0, 1.0),
                Vec2::new(-diagonal, -diagonal),
                Vec2::new(diagonal, -diagonal),
                Vec2::new(-diagonal, diagonal),
                Vec2::new(diagonal, diagonal),
            ]
            .into_iter()
            .map(|direction| {
                Shape::galley_with_override_text_color(
                    self.position + direction * halo.width(),
                    Arc::clone(&self.galley),
                    halo.color,
                )
            });
            painter.extend(shapes.chain(std::iter::once(foreground)));
        } else {
            painter.add(foreground);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::CanvasBackend;

    #[test]
    fn clipped_labels_keep_their_clip_and_skip_invisible_commands() {
        let ctx = egui::Context::default();
        crate::wgpu::install_for_cpu_profiling(&ctx);
        let clip = Rect::from_min_max(egui::pos2(10.0, 10.0), egui::pos2(100.0, 80.0));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut draw =
                GeometryPainter::new(ui.painter(), CanvasBackend::installed(&ctx).unwrap());
            let style = LabelStyle {
                background: LabelBackground::new(2.0, Color32::BLACK),
                ..LabelStyle::default()
            };
            let galley = style.layout(ui.painter(), "label");
            let position = egui::pos2(20.0, 20.0);
            let bounds = draw.queue_label(clip, position, &galley, &style);
            assert!(bounds.is_positive());
            assert_eq!(
                draw.queue_label(Rect::NOTHING, position, &galley, &style),
                bounds
            );
            draw.queue_label(clip, egui::pos2(200.0, 200.0), &galley, &style);
            assert_eq!(
                draw.queue_label(clip, egui::pos2(f32::NAN, 20.0), &galley, &style),
                Rect::NOTHING
            );
            draw.finish();
        });
        output.textures_delta.clear();
        let [background, text] = output.shapes.as_slice() else {
            panic!("Expected one background batch and one visible label");
        };
        assert!(matches!(background.shape, Shape::Callback(_)));
        assert!(matches!(text.shape, Shape::Text(_)));
        assert_eq!(background.clip_rect, clip);
        assert_eq!(text.clip_rect, clip);
    }

    #[test]
    fn label_storage_survives_explicit_flush_and_finish_and_is_reused() {
        let ctx = egui::Context::default();
        crate::wgpu::install_for_cpu_profiling(&ctx);
        let mut storage = LabelBuffer::default();
        let mut previous = None;
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let mut draw =
                    GeometryPainter::new(ui.painter(), CanvasBackend::installed(&ctx).unwrap());
                draw.reuse_labels(&mut storage);
                let style = LabelStyle::default();
                for _ in 0..128 {
                    style.draw(
                        &mut draw,
                        egui::pos2(20.0, 20.0),
                        egui::Align2::LEFT_TOP,
                        "label",
                    );
                }
                draw.flush_labels();
                storage = draw.finish();
                assert!(storage.commands.is_empty());
                assert!(storage.commands.capacity() >= 128);
                let allocation = storage.commands.as_ptr();
                if let Some(previous) = previous {
                    assert_eq!(allocation, previous);
                }
                previous = Some(allocation);
            });
            output.textures_delta.clear();
        }
    }
}
