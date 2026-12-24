use std::sync::Arc;

use egui::{Color32, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::{LabelStyle, labels::LabelBuffer};

/// Геометрия холста в экранных точках. Один и тот же набор команд используется в окне и при экспорте.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Geometry<'a> {
    Line([Pos2; 2], Stroke),
    Polyline(&'a [Pos2], Stroke),
    Quadratic([Pos2; 3], Stroke),
    Cubic([Pos2; 4], Stroke),
    Circle {
        center: Pos2,
        radius: f32,
        fill: Color32,
        stroke: Stroke,
    },
    Ellipse {
        center: Pos2,
        radius: Vec2,
        fill: Color32,
        stroke: Stroke,
    },
    Rectangle {
        rect: Rect,
        radius: u8,
        fill: Color32,
        stroke: Stroke,
        placement: StrokeKind,
    },
    ConvexPolygon {
        points: &'a [Pos2],
        fill: Color32,
        stroke: Stroke,
    },
}

impl Geometry<'_> {
    pub fn circle(center: Pos2, radius: f32, fill: Color32, stroke: Stroke) -> Self {
        Self::Circle {
            center,
            radius,
            fill,
            stroke,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum CanvasBackend {
    Wgpu(crate::wgpu::Config),
    #[cfg(feature = "geometry-probe")]
    Probe(crate::geometry_probe::Probe),
}

impl CanvasBackend {
    pub(crate) fn installed(ctx: &egui::Context) -> Option<Self> {
        #[cfg(feature = "geometry-probe")]
        if let Some(probe) = crate::geometry_probe::get(ctx) {
            return Some(Self::Probe(probe));
        }
        crate::wgpu::configuration(ctx).map(Self::Wgpu)
    }
}

enum Target<'a> {
    Hidden,
    Wgpu(crate::wgpu::GeometryBatch<'a>),
    #[cfg(feature = "svg")]
    Svg(crate::export::SvgPainter<'a>),
    #[cfg(feature = "geometry-probe")]
    Probe(crate::geometry_probe::Probe),
}

/// Геометрия выводится в порядке команд; подписи [`LabelStyle`] откладываются до отдельного прохода. Прямые вставки через [`Self::egui`] сохраняют немедленный порядок.
pub struct GeometryPainter<'a> {
    painter: &'a Painter,
    target: Target<'a>,
    labels: LabelBuffer,
}

impl<'a> GeometryPainter<'a> {
    pub(crate) fn new(painter: &'a Painter, backend: CanvasBackend) -> Self {
        let target = match backend {
            CanvasBackend::Wgpu(config) => crate::wgpu::GeometryBatch::new(painter, config)
                .map_or(Target::Hidden, Target::Wgpu),
            #[cfg(feature = "geometry-probe")]
            CanvasBackend::Probe(probe) => Target::Probe(probe),
        };
        Self {
            painter,
            target,
            labels: LabelBuffer::default(),
        }
    }

    pub(crate) fn reuse_labels(&mut self, labels: &mut LabelBuffer) {
        std::mem::swap(&mut self.labels, labels);
    }

    pub(crate) fn queue_label(
        &mut self,
        clip: Rect,
        position: Pos2,
        galley: &Arc<Galley>,
        style: &LabelStyle,
    ) -> Rect {
        self.labels.push(
            self.painter.clip_rect().intersect(clip),
            position,
            galley,
            style,
        )
    }

    /// Выводит все накопленные подложки, затем весь текст. Последующие команды рисуются поверх подписей.
    pub fn flush_labels(&mut self) {
        let mut labels = std::mem::take(&mut self.labels);
        labels.paint(self);
        self.labels = labels;
    }

    pub(crate) fn reuse_instances(&mut self, pool: &mut crate::wgpu::InstancePool) {
        if let Target::Wgpu(gpu) = &mut self.target {
            gpu.reuse_instances(pool);
        }
    }

    #[cfg(feature = "svg")]
    pub(crate) fn svg(painter: &'a Painter) -> Self {
        Self {
            painter,
            target: Target::Svg(crate::export::SvgPainter::new(painter)),
            labels: LabelBuffer::default(),
        }
    }

    pub(crate) const fn painter(&self) -> &'a Painter {
        self.painter
    }

    pub fn draw(&mut self, geometry: Geometry<'_>) {
        self.extend(std::iter::once(geometry));
    }

    /// Рисует геометрию внутри пересечения указанной области с областью холста.
    pub fn draw_clipped(&mut self, clip: Rect, geometry: Geometry<'_>) {
        let clip = self.painter.clip_rect().intersect(clip);
        if !clip.is_positive() {
            return;
        }
        match &mut self.target {
            Target::Hidden => {}
            Target::Wgpu(gpu) => gpu.draw_clipped(clip, geometry),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => svg.draw(clip, geometry),
            #[cfg(feature = "geometry-probe")]
            Target::Probe(probe) => probe(self.painter, clip, geometry),
        }
    }

    pub(crate) fn extend<'b>(&mut self, geometries: impl IntoIterator<Item = Geometry<'b>>) {
        match &mut self.target {
            Target::Hidden => {}
            Target::Wgpu(gpu) => geometries
                .into_iter()
                .for_each(|geometry| gpu.draw(geometry)),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => {
                let clip = self.painter.clip_rect();
                geometries
                    .into_iter()
                    .for_each(|geometry| svg.draw(clip, geometry));
            }
            #[cfg(feature = "geometry-probe")]
            Target::Probe(probe) => {
                let clip = self.painter.clip_rect();
                geometries
                    .into_iter()
                    .for_each(|geometry| probe(self.painter, clip, geometry));
            }
        }
    }

    /// Немедленная вставка egui после текущей геометрии. Для текста в общем проходе используйте [`LabelStyle`]; для вставки поверх накопленных подписей сначала вызовите [`Self::flush_labels`].
    pub fn egui<R>(&mut self, paint: impl FnOnce(&Painter) -> R) -> R {
        self.flush();
        paint(self.painter)
    }

    pub(crate) fn flush(&mut self) {
        match &mut self.target {
            Target::Wgpu(gpu) => gpu.flush(),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => svg.flush(),
            _ => {}
        }
    }

    pub(crate) fn finish(mut self) -> LabelBuffer {
        self.flush_labels();
        match self.target {
            Target::Wgpu(gpu) => gpu.finish(),
            #[cfg(feature = "svg")]
            Target::Svg(mut svg) => svg.flush(),
            _ => {}
        }
        self.labels
    }
}
