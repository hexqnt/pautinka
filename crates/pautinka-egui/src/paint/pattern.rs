use egui::{Pos2, Stroke};
use smallvec::{SmallVec, smallvec};

use crate::{Geometry, GeometryPainter, LinePattern};

#[derive(Clone, Copy)]
pub(super) enum Run {
    Dash(f32),
    Dot(f32),
    Gap(f32),
}

impl Run {
    pub(super) fn length(self) -> f64 {
        match self {
            Self::Dash(length) | Self::Dot(length) | Self::Gap(length) => f64::from(length),
        }
    }
}

/// Проверенный рисунок; размеры точек берутся из основного штриха один раз, до рисования halo.
pub(super) struct Pattern(SmallVec<[Run; 6]>);

impl Pattern {
    pub(super) fn new(pattern: LinePattern, width: f32) -> Self {
        let positive = |value: f32| value.is_finite() && value > 0.0;
        let dot = Run::Dot(width);
        Self(match pattern {
            LinePattern::Dashed { dash, gap } if positive(dash) && positive(gap) => {
                smallvec![Run::Dash(dash), Run::Gap(gap)]
            }
            LinePattern::Dotted { gap } if positive(gap) && positive(width) => {
                smallvec![dot, Run::Gap(gap)]
            }
            LinePattern::DashDot { dash, gap } | LinePattern::DashDotDot { dash, gap }
                if positive(dash) && positive(gap) && positive(width) =>
            {
                let dash = Run::Dash(dash);
                let gap = Run::Gap(gap);
                if matches!(pattern, LinePattern::DashDotDot { .. }) {
                    smallvec![dash, gap, dot, gap, dot, gap]
                } else {
                    smallvec![dash, gap, dot, gap]
                }
            }
            _ => SmallVec::new(),
        })
    }

    pub(super) fn is_solid(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn runs(&self) -> &[Run] {
        &self.0
    }

    pub(super) fn period(&self) -> f64 {
        self.runs().iter().map(|run| run.length()).sum()
    }

    pub(super) fn paint(&self, draw: &mut GeometryPainter<'_>, points: &[Pos2], stroke: Stroke) {
        if self.is_solid() {
            draw.draw(match points {
                &[a, b] => Geometry::Line([a, b], stroke),
                points => Geometry::Polyline(points, stroke),
            });
        } else {
            paint_marks(points, self.runs(), stroke, |geometry| draw.draw(geometry));
        }
    }
}

fn paint_marks(
    points: &[Pos2],
    runs: &[Run],
    stroke: Stroke,
    mut emit: impl FnMut(Geometry<'static>),
) {
    let mut segments = points.array_windows().filter_map(|&[a, b]| {
        let delta = b - a;
        let length = f64::from(delta.x).hypot(f64::from(delta.y));
        (length > 0.0 && length.is_finite()).then_some((a, delta, length))
    });
    let Some(mut segment) = segments.next() else {
        return;
    };
    let mut offset = 0.0;
    // Один элемент рисунка может пересекать несколько сегментов, не сбрасывая фазу на вершинах.
    for &run in runs.iter().cycle() {
        let mut remaining = run.length();
        loop {
            let (a, delta, length) = segment;
            let point = |distance: f64| a + delta * (distance / length) as f32;
            let step = remaining.min(length - offset);
            if step > 0.0 && offset + step == offset {
                return;
            }
            match run {
                Run::Dash(_) => emit(Geometry::Line(
                    [point(offset), point(offset + step)],
                    stroke,
                )),
                Run::Dot(diameter) => {
                    let half = f64::from(diameter) * 0.5;
                    if remaining > half && remaining - step <= half {
                        emit(Geometry::circle(
                            point(offset + remaining - half),
                            stroke.width * 0.5,
                            stroke.color,
                            Stroke::NONE,
                        ));
                    }
                }
                Run::Gap(_) => {}
            }
            offset += step;
            remaining -= step;
            if offset >= length {
                let Some(next) = segments.next() else {
                    return;
                };
                segment = next;
                offset = 0.0;
            }
            if remaining == 0.0 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
