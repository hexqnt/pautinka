//! Ускорение отрисовки холста в приложениях с бэкендом `egui_wgpu`.

mod instance;
mod pipeline;

use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};

use egui::{
    Context, Id, Painter, Shape,
    emath::{GuiRounding, TSTransform},
    layers::ShapeIdx,
};
use egui_wgpu::{
    Callback, RenderState, RendererOptions,
    wgpu::{Device, TextureFormat},
};

use crate::Geometry;

use self::{
    instance::{Encoder, Instance},
    pipeline::{Batch, Frame},
};

static CONFIG_ID: LazyLock<Id> = LazyLock::new(|| Id::unique("pautinka::wgpu"));

#[derive(Clone, Copy)]
struct Config {
    format: TextureFormat,
    samples: u32,
    depth: Option<TextureFormat>,
    max_instances: usize,
}

/// Включает пакетную GPU-отрисовку холстов в этом контексте. Передавайте формат цели и параметры
/// того же `egui_wgpu::Renderer`, который выводит UI. SVG и PNG используют исходные примитивы.
pub fn install(ctx: &Context, device: &Device, format: TextureFormat, options: &RendererOptions) {
    let max_instances =
        (device.limits().max_buffer_size / Instance::STRIDE).min(u64::from(u32::MAX));
    ctx.data_mut(|data| {
        data.insert_temp(
            *CONFIG_ID,
            Config {
                format,
                samples: options.msaa_samples.max(1),
                depth: options.depth_stencil_format,
                max_instances: max_instances as usize,
            },
        );
    });
}

/// Подключает ускорение к состоянию рендерера с параметрами по умолчанию. При `None` контекст сохраняет текущую конфигурацию.
pub fn install_default(ctx: &Context, state: Option<&RenderState>) {
    if let Some(state) = state {
        install(
            ctx,
            &state.device,
            state.target_format,
            &RendererOptions::default(),
        );
    }
}

pub(crate) struct GeometryBatch<'a> {
    painter: &'a Painter,
    config: Config,
    encoder: Encoder,
    clip: egui::Rect,
    size: egui::Vec2,
    instances: Vec<Instance>,
    runs: Vec<Run>,
    open: Option<OpenRun>,
}

impl<'a> GeometryBatch<'a> {
    pub(crate) fn new(painter: &'a Painter) -> Option<Self> {
        let ctx = painter.ctx();
        let config = ctx.data(|data| data.get_temp::<Config>(*CONFIG_ID))?;
        let clip = painter.clip_rect();
        if config.max_instances == 0
            || !painter.is_visible()
            || painter.opacity() == 0.0
            || !clip.is_positive()
            || !ctx.viewport_rect().contains_rect(clip)
            || ctx
                .layer_transform_to_global(painter.layer_id())
                .is_some_and(|transform| transform != TSTransform::IDENTITY)
        {
            return None;
        }
        let pixels_per_point = ctx.pixels_per_point();
        let raster = clip.round_to_pixels(pixels_per_point);
        if !raster.is_positive() {
            return None;
        }
        let (feather, round_rects) = ctx.tessellation_options(|options| {
            (
                if options.feathering {
                    (options.feathering_size_in_pixels / pixels_per_point).max(0.0)
                } else {
                    0.0
                },
                options.round_rects_to_pixels,
            )
        });
        Some(Self {
            painter,
            config,
            encoder: Encoder {
                origin: raster.min,
                pixels_per_point,
                round_rects,
                opacity: painter.opacity(),
                feather,
            },
            clip,
            size: raster.size(),
            instances: Vec::new(),
            runs: Vec::new(),
            open: None,
        })
    }

    pub(crate) fn draw(&mut self, geometry: Geometry<'_>) {
        self.draw_to(self.clip, geometry);
    }

    pub(crate) fn draw_clipped(&mut self, clip: egui::Rect, geometry: Geometry<'_>) {
        if clip.is_positive() {
            self.draw_to(clip, geometry);
        }
    }

    fn draw_to(&mut self, clip: egui::Rect, geometry: Geometry<'_>) {
        if self.open.as_ref().is_some_and(|run| run.clip != clip) {
            self.flush();
        }
        self.encoder
            .encode(geometry, |instance| self.push(clip, instance));
    }

    fn push(&mut self, clip: egui::Rect, instance: Instance) {
        if self.instances.len() == self.config.max_instances {
            self.commit();
        }
        let run = self.open.get_or_insert_with(|| OpenRun {
            index: self.painter.add(Shape::Noop),
            clip,
            start: self.instances.len(),
            vertices: 0,
        });
        run.vertices = run.vertices.max(instance.vertices());
        self.instances.push(instance);
    }

    pub(crate) fn flush_if_interleaved(&mut self) {
        if let Some(run) = &self.open
            && self.painter.ctx().graphics(|layers| {
                layers
                    .get(self.painter.layer_id())
                    .is_some_and(|list| list.next_idx().0 > run.index.0 + 1)
            })
        {
            self.flush();
        }
    }

    pub(crate) fn flush(&mut self) {
        if let Some(run) = self.open.take() {
            self.runs.push(Run {
                index: run.index,
                clip: run.clip,
                instances: run.start..self.instances.len(),
                vertices: run.vertices,
            });
        }
    }

    pub(crate) fn finish(mut self) {
        self.commit();
    }

    fn commit(&mut self) {
        self.flush();
        if self.runs.is_empty() {
            return;
        }
        let frame = Arc::new(Frame::new(
            self.config,
            std::mem::take(&mut self.instances),
            self.size,
            self.encoder.feather,
        ));
        // Маркеры занимают места пакетов среди текста и произвольных операций egui.
        self.painter.ctx().graphics_mut(|layers| {
            let list = layers.entry(self.painter.layer_id());
            for run in self.runs.drain(..) {
                let batch = Batch {
                    frame: Arc::clone(&frame),
                    range: run.instances,
                    vertices: run.vertices,
                };
                list.set(
                    run.index,
                    run.clip,
                    Shape::Callback(Callback::new_paint_callback(self.clip, batch)),
                );
            }
        });
    }
}

struct OpenRun {
    index: ShapeIdx,
    clip: egui::Rect,
    start: usize,
    vertices: u32,
}

struct Run {
    index: ShapeIdx,
    clip: egui::Rect,
    instances: Range<usize>,
    vertices: u32,
}

#[cfg(test)]
mod tests {
    use egui::{Color32, Stroke, pos2};

    use crate::{Geometry, GeometryPainter};

    use super::*;

    #[test]
    fn native_commands_and_legacy_shapes_keep_order_and_clip() {
        let ctx = Context::default();
        ctx.data_mut(|data| {
            data.insert_temp(
                *CONFIG_ID,
                Config {
                    format: TextureFormat::Rgba8Unorm,
                    samples: 1,
                    depth: None,
                    max_instances: 32,
                },
            );
        });
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            let mut draw = GeometryPainter::new(painter);
            let line = [pos2(20.0, 20.0), pos2(100.0, 40.0)];
            let stroke = Stroke::new(1.0, Color32::WHITE);
            let geometry = Geometry::Line(line, stroke);
            draw.draw(geometry);
            draw.legacy(|| {});
            draw.draw(geometry);
            draw.legacy(|| {
                painter.line_segment(line, stroke);
            });
            draw.draw_clipped(painter.clip_rect().shrink(1.0), geometry);
            draw.draw(geometry);
            draw.finish();
        });
        output.textures_delta.clear();
        let [first, legacy, clipped, last] = output.shapes.as_slice() else {
            panic!("Expected two draw batches after the legacy line");
        };
        assert!(matches!(first.shape, Shape::Callback(_)));
        assert!(matches!(legacy.shape, Shape::LineSegment { .. }));
        assert!(matches!(clipped.shape, Shape::Callback(_)));
        assert!(matches!(last.shape, Shape::Callback(_)));
        assert_eq!(clipped.clip_rect, first.clip_rect.shrink(1.0));
        assert_eq!(last.clip_rect, first.clip_rect);
    }
}
