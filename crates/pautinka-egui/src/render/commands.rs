use egui::{
    Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
    epaint::{CircleShape, CubicBezierShape, EllipseShape, QuadraticBezierShape, RectShape},
};

/// Геометрия холста в экранных точках. Один и тот же набор команд используется в окне и при экспорте.
#[derive(Clone, Copy, Debug)]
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

    pub(crate) fn egui_shape(self) -> Shape {
        match self {
            Self::Line(points, stroke) => Shape::line_segment(points, stroke),
            Self::Polyline(points, stroke) => Shape::line(points.to_vec(), stroke),
            Self::Quadratic(points, stroke) => {
                Shape::QuadraticBezier(QuadraticBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ))
            }
            Self::Cubic(points, stroke) => Shape::CubicBezier(
                CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke),
            ),
            Self::Circle {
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
            Self::Ellipse {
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
            Self::Rectangle {
                rect,
                radius,
                fill,
                stroke,
                placement,
            } => Shape::Rect(RectShape::new(rect, radius, fill, stroke, placement)),
            Self::ConvexPolygon {
                points,
                fill,
                stroke,
            } => Shape::convex_polygon(points.to_vec(), fill, stroke),
        }
    }
}

#[cfg(any(feature = "wgpu", feature = "svg"))]
enum Target<'a> {
    Egui,
    #[cfg(feature = "wgpu")]
    Wgpu(crate::wgpu::GeometryBatch<'a>),
    #[cfg(feature = "svg")]
    Svg(crate::export::SvgPainter<'a>),
}

/// Сохраняет порядок между командами графа, текстом и пользовательскими операциями egui.
pub struct GeometryPainter<'a> {
    painter: &'a Painter,
    #[cfg(any(feature = "wgpu", feature = "svg"))]
    target: Target<'a>,
}

impl<'a> GeometryPainter<'a> {
    pub(crate) fn new(painter: &'a Painter) -> Self {
        #[cfg(feature = "wgpu")]
        if let Some(gpu) = crate::wgpu::GeometryBatch::new(painter) {
            return Self {
                painter,
                target: Target::Wgpu(gpu),
            };
        }
        Self::from_egui(painter)
    }

    #[cfg(feature = "svg")]
    pub(crate) fn svg(painter: &'a Painter) -> Self {
        Self {
            painter,
            target: Target::Svg(crate::export::SvgPainter::new(painter)),
        }
    }

    /// Адаптер для рендереров, которые рисуют непосредственно в egui.
    pub const fn from_egui(painter: &'a Painter) -> Self {
        Self {
            painter,
            #[cfg(any(feature = "wgpu", feature = "svg"))]
            target: Target::Egui,
        }
    }

    pub(crate) const fn painter(&self) -> &'a Painter {
        self.painter
    }

    pub fn draw(&mut self, geometry: Geometry<'_>) {
        #[cfg(any(feature = "wgpu", feature = "svg"))]
        match &mut self.target {
            #[cfg(feature = "wgpu")]
            Target::Wgpu(gpu) => return gpu.draw(geometry),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => return svg.draw(self.painter.clip_rect(), geometry),
            Target::Egui => {}
        }
        self.painter.add(geometry.egui_shape());
    }

    /// Рисует геометрию внутри пересечения указанной области с областью холста.
    pub fn draw_clipped(&mut self, clip: Rect, geometry: Geometry<'_>) {
        let clip = self.painter.clip_rect().intersect(clip);
        #[cfg(any(feature = "wgpu", feature = "svg"))]
        match &mut self.target {
            #[cfg(feature = "wgpu")]
            Target::Wgpu(gpu) => return gpu.draw_clipped(clip, geometry),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => return svg.draw(clip, geometry),
            Target::Egui => {}
        }
        self.painter.with_clip_rect(clip).add(geometry.egui_shape());
    }

    pub(crate) fn extend<'b>(&mut self, geometries: impl IntoIterator<Item = Geometry<'b>>) {
        let geometries = geometries.into_iter();
        #[cfg(any(feature = "wgpu", feature = "svg"))]
        match &mut self.target {
            #[cfg(feature = "wgpu")]
            Target::Wgpu(gpu) => return geometries.for_each(|geometry| gpu.draw(geometry)),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => {
                let clip = self.painter.clip_rect();
                return geometries.for_each(|geometry| svg.draw(clip, geometry));
            }
            Target::Egui => {}
        }

        // Источник может обращаться к Context, поэтому читаем команды до блокировки Painter.
        let mut geometries = geometries.map(Geometry::egui_shape);
        let mut batch = smallvec::SmallVec::<[Shape; 64]>::new();
        loop {
            batch.extend(geometries.by_ref().take(64));
            if batch.is_empty() {
                break;
            }
            self.painter.extend(batch.drain(..));
        }
    }

    /// Выполняет операции egui на текущем слое, например размещает подпись после геометрии.
    pub fn egui<R>(&mut self, paint: impl FnOnce(&Painter) -> R) -> R {
        self.flush();
        paint(self.painter)
    }

    pub(crate) fn legacy(&mut self, paint: impl FnOnce()) {
        paint();
        #[cfg(any(feature = "wgpu", feature = "svg"))]
        match &mut self.target {
            #[cfg(feature = "wgpu")]
            Target::Wgpu(gpu) => gpu.flush_if_interleaved(),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => svg.flush_if_interleaved(),
            Target::Egui => {}
        }
    }

    pub(crate) fn flush(&mut self) {
        #[cfg(any(feature = "wgpu", feature = "svg"))]
        match &mut self.target {
            #[cfg(feature = "wgpu")]
            Target::Wgpu(gpu) => gpu.flush(),
            #[cfg(feature = "svg")]
            Target::Svg(svg) => svg.flush(),
            Target::Egui => {}
        }
    }

    pub(crate) fn finish(self) {
        #[cfg(any(feature = "wgpu", feature = "svg"))]
        match self.target {
            #[cfg(feature = "wgpu")]
            Target::Wgpu(gpu) => gpu.finish(),
            #[cfg(feature = "svg")]
            Target::Svg(mut svg) => svg.flush(),
            Target::Egui => {}
        }
    }
}
