//! Пакетная отрисовка холста через `egui_wgpu`.

use std::{
    ops::Range,
    sync::{Arc, LazyLock, Mutex, Weak},
};

use egui::{
    Context, Id, Painter, Rect, Shape,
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

#[cfg(feature = "geometry-probe")]
pub(crate) use pipeline::storage;

mod instance;
mod pipeline;

static CONFIG_ID: LazyLock<Id> = LazyLock::new(|| Id::unique("pautinka::wgpu"));

type SpareInstances = Mutex<Vec<Instance>>;

#[derive(Default)]
pub(crate) struct InstancePool(Option<Arc<SpareInstances>>);

#[derive(Clone, Copy)]
pub(crate) struct Config {
    format: TextureFormat,
    samples: u32,
    depth: Option<TextureFormat>,
    max_instances: usize,
}

struct RasterViewport {
    viewport: Rect,
    raster: Rect,
    pixels_per_point: f32,
}

impl RasterViewport {
    fn new(clip: Rect, screen: Rect, screen_scale: f32, transform: TSTransform) -> Option<Self> {
        let pixels_per_point = screen_scale * transform.scaling;
        if !transform.translation.is_finite()
            || !pixels_per_point.is_finite()
            || pixels_per_point <= 0.0
        {
            return None;
        }
        let global_viewport = (transform * clip).intersect(screen);
        let global_raster = global_viewport.round_to_pixels(screen_scale);
        if !global_raster.is_positive() {
            return None;
        }
        let inverse = transform.inverse();
        let viewport = inverse * global_viewport;
        let raster = inverse * global_raster;
        (viewport.is_finite() && raster.is_positive() && raster.size().is_finite()).then_some(
            Self {
                viewport,
                raster,
                pixels_per_point,
            },
        )
    }
}

pub(crate) struct GeometryBatch<'a> {
    painter: &'a Painter,
    config: Config,
    encoder: Encoder,
    viewport: Rect,
    size: egui::Vec2,
    instances: Vec<Instance>,
    spare: Weak<SpareInstances>,
    runs: Vec<Run>,
    open: Option<OpenRun>,
}

impl<'a> GeometryBatch<'a> {
    pub(crate) fn new(painter: &'a Painter, config: Config) -> Option<Self> {
        if config.max_instances == 0 || !painter.is_visible() || painter.opacity() == 0.0 {
            return None;
        }
        let ctx = painter.ctx();
        let transform = ctx
            .layer_transform_to_global(painter.layer_id())
            .unwrap_or(TSTransform::IDENTITY);
        let RasterViewport {
            viewport,
            raster,
            pixels_per_point,
        } = RasterViewport::new(
            painter.clip_rect(),
            ctx.viewport_rect(),
            ctx.pixels_per_point(),
            transform,
        )?;
        let (feather, round_rects, cull) = ctx.tessellation_options(|options| {
            (
                if options.feathering {
                    (options.feathering_size_in_pixels / pixels_per_point).max(0.0)
                } else {
                    0.0
                },
                options.round_rects_to_pixels,
                options.coarse_tessellation_culling,
            )
        });
        Some(Self {
            painter,
            config,
            encoder: Encoder {
                origin: raster.min,
                clip: if cull { raster } else { Rect::EVERYTHING },
                pixels_per_point,
                round_rects,
                opacity: painter.opacity(),
                feather,
            },
            viewport,
            size: raster.size(),
            instances: Vec::new(),
            spare: Weak::new(),
            runs: Vec::new(),
            open: None,
        })
    }

    pub(crate) fn reuse_instances(&mut self, pool: &mut InstancePool) {
        let spare = pool.0.get_or_insert_with(Arc::default);
        if let Ok(mut instances) = spare.lock() {
            self.instances = std::mem::take(&mut *instances);
        }
        self.spare = Arc::downgrade(spare);
    }

    pub(crate) fn draw(&mut self, geometry: Geometry<'_>) {
        self.draw_to(self.painter.clip_rect(), self.encoder, geometry);
    }

    pub(crate) fn draw_clipped(&mut self, clip: Rect, geometry: Geometry<'_>) {
        let mut encoder = self.encoder;
        if clip != self.painter.clip_rect() && encoder.clip != Rect::EVERYTHING {
            encoder.clip = encoder.clip.intersect(encoder.round_rect(clip));
        }
        self.draw_to(clip, encoder, geometry);
    }

    fn draw_to(&mut self, clip: Rect, encoder: Encoder, geometry: Geometry<'_>) {
        if self.open.as_ref().is_some_and(|run| run.clip != clip) {
            self.flush();
        }
        encoder.encode(geometry, |instance| self.push(clip, instance));
    }

    fn push(&mut self, clip: Rect, instance: Instance) {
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
            self.spare.clone(),
        ));
        // Маркеры занимают места пакетов среди подписей egui.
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
                    Shape::Callback(Callback::new_paint_callback(self.viewport, batch)),
                );
            }
        });
    }
}

struct OpenRun {
    index: ShapeIdx,
    clip: Rect,
    start: usize,
    vertices: u32,
}

struct Run {
    index: ShapeIdx,
    clip: Rect,
    instances: Range<usize>,
    vertices: u32,
}

/// Настраивает GPU-отрисовку холстов в этом контексте. Передавайте формат цели и параметры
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

/// Подключает рендерер холста с параметрами egui по умолчанию.
pub fn install_default(ctx: &Context, state: &RenderState) {
    install(
        ctx,
        &state.device,
        state.target_format,
        &RendererOptions::default(),
    );
}

pub(crate) fn configuration(ctx: &Context) -> Option<Config> {
    ctx.data(|data| data.get_temp(*CONFIG_ID))
}

#[cfg(any(test, feature = "geometry-probe"))]
pub(crate) fn install_for_cpu_profiling(ctx: &Context) {
    ctx.data_mut(|data| {
        data.insert_temp(
            *CONFIG_ID,
            Config {
                format: TextureFormat::Rgba8Unorm,
                samples: 1,
                depth: None,
                max_instances: u32::MAX as usize,
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use egui::{Align2, Color32, FontId, RawInput, Stroke, pos2, vec2};

    use crate::{Geometry, GeometryPainter, render::CanvasBackend};

    use super::*;

    #[test]
    fn instances_are_recycled_after_the_last_callback_and_released_after_zooming_in() {
        let ctx = Context::default();
        install_for_cpu_profiling(&ctx);
        let mut pool = InstancePool::default();
        let frame = |pool: &mut InstancePool, count| {
            ctx.run_ui(RawInput::default(), |ui| {
                let painter = ui.painter();
                let mut draw =
                    GeometryPainter::new(painter, CanvasBackend::installed(&ctx).unwrap());
                draw.reuse_instances(pool);
                for _ in 0..count {
                    draw.draw(Geometry::Line(
                        [pos2(20.0, 20.0), pos2(100.0, 40.0)],
                        Stroke::new(1.0, Color32::WHITE),
                    ));
                }
                draw.finish();
            })
        };
        let mut output = frame(&mut pool, 64);
        output.textures_delta.clear();
        let callback = output.shapes[0].clone();
        drop(output);

        let spare = pool.0.as_ref().unwrap();
        assert_eq!(spare.lock().unwrap().capacity(), 0);
        drop(callback);
        assert!(spare.lock().unwrap().capacity() >= 64);

        let mut output = frame(&mut pool, 1);
        output.textures_delta.clear();
        drop(output);
        assert_eq!(pool.0.unwrap().lock().unwrap().capacity(), 0);
    }

    #[test]
    fn native_commands_and_text_keep_order_and_clip() {
        let ctx = Context::default();
        install_for_cpu_profiling(&ctx);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            let painter = ui.painter();
            let mut draw = GeometryPainter::new(painter, CanvasBackend::installed(&ctx).unwrap());
            let line = [pos2(20.0, 20.0), pos2(100.0, 40.0)];
            let stroke = Stroke::new(1.0, Color32::WHITE);
            let geometry = Geometry::Line(line, stroke);
            draw.draw(geometry);
            draw.draw(geometry);
            draw.egui(|painter| {
                painter.text(
                    line[0],
                    Align2::LEFT_TOP,
                    "label",
                    FontId::default(),
                    Color32::WHITE,
                );
            });
            draw.draw_clipped(painter.clip_rect().shrink(1.0), geometry);
            draw.draw(geometry);
            draw.finish();
        });
        output.textures_delta.clear();
        let [first, label, clipped, last] = output.shapes.as_slice() else {
            panic!("Expected two draw batches after the label");
        };
        assert!(matches!(first.shape, Shape::Callback(_)));
        assert!(matches!(label.shape, Shape::Text(_)));
        assert!(matches!(clipped.shape, Shape::Callback(_)));
        assert!(matches!(last.shape, Shape::Callback(_)));
        assert_eq!(clipped.clip_rect, first.clip_rect.shrink(1.0));
        assert_eq!(last.clip_rect, first.clip_rect);
    }

    #[test]
    fn labels_share_geometry_batches_and_leave_overlays_above_text() {
        let ctx = Context::default();
        install_for_cpu_profiling(&ctx);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            let painter = ui.painter();
            let mut draw = GeometryPainter::new(painter, CanvasBackend::installed(&ctx).unwrap());
            let style = crate::LabelStyle {
                background: crate::LabelBackground::new(2.0, Color32::BLACK),
                ..crate::Style::default().label
            };
            for x in [20.0, 80.0] {
                draw.draw(Geometry::circle(
                    pos2(x, 20.0),
                    3.0,
                    Color32::WHITE,
                    Stroke::NONE,
                ));
                style.draw(&mut draw, pos2(x, 30.0), Align2::LEFT_TOP, "label");
            }
            draw.flush_labels();
            draw.draw(Geometry::circle(
                pos2(40.0, 20.0),
                5.0,
                Color32::GREEN,
                Stroke::NONE,
            ));
            draw.finish();
        });
        output.textures_delta.clear();
        let [geometry, first, second, overlay] = output.shapes.as_slice() else {
            panic!("Expected one geometry batch, two labels and an overlay batch");
        };
        assert!(matches!(geometry.shape, Shape::Callback(_)));
        assert!(matches!(first.shape, Shape::Text(_)));
        assert!(matches!(second.shape, Shape::Text(_)));
        assert!(matches!(overlay.shape, Shape::Callback(_)));
    }

    #[test]
    fn transformed_canvas_uses_wgpu_with_a_viewport_clipped_to_the_screen() {
        let ctx = Context::default();
        install_for_cpu_profiling(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 150.0));
        let transform = TSTransform::new(vec2(-20.0, 10.0), 2.0);
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..RawInput::default()
            },
            |ui| {
                let painter = ui.painter_at(screen);
                ctx.set_transform_layer(painter.layer_id(), transform);
                let mut draw =
                    GeometryPainter::new(&painter, CanvasBackend::installed(&ctx).unwrap());
                draw.draw(Geometry::Line(
                    [pos2(10.0, 20.0), pos2(100.0, 40.0)],
                    Stroke::new(1.0, Color32::WHITE),
                ));
                draw.finish();
            },
        );
        output.textures_delta.clear();
        let [shape] = output.shapes.as_slice() else {
            panic!("Expected one draw batch");
        };
        let Shape::Callback(callback) = &shape.shape else {
            panic!("Expected a wgpu draw batch");
        };
        assert!(callback.callback.is::<Callback>());
        assert_eq!(callback.rect, (transform * screen).intersect(screen));
    }

    #[test]
    fn non_finite_layer_translation_is_rejected_before_projection() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 150.0));
        for offset in [f32::NAN, f32::INFINITY] {
            let transform = TSTransform::from_translation(vec2(0.0, offset));
            assert!(RasterViewport::new(rect, rect, 1.0, transform).is_none());
        }
    }
}
