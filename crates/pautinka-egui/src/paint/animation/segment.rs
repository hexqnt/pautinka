use std::ops::Range;

use egui::{Pos2, Rect, Stroke, Vec2};

use super::{super::pattern::Run, Mark};

pub(super) struct Segment {
    origin: [f64; 2],
    tangent: [f64; 2],
    pub(super) span: f64,
    pub(super) distance: f64,
    ends_at_vertex: bool,
}

impl Segment {
    pub(super) fn point(&self, offset: f64) -> Pos2 {
        Pos2::new(
            (self.origin[0] + self.tangent[0] * offset) as f32,
            (self.origin[1] + self.tangent[1] * offset) as f32,
        )
    }

    pub(super) fn repeat(&self, spacing: f64, phase: f64, extent: f64, mut emit: impl FnMut(f64)) {
        let mut offset = (phase - self.distance).rem_euclid(spacing);
        if offset - spacing + extent >= 0.0 {
            offset -= spacing;
        }
        while self.includes(offset) {
            emit(offset);
            let next = offset + spacing;
            if next <= offset {
                break;
            }
            offset = next;
        }
    }

    pub(super) fn includes(&self, offset: f64) -> bool {
        offset < self.span || (offset == self.span && !self.ends_at_vertex)
    }

    pub(super) fn limit(&self, range: &Range<f64>) -> Option<Self> {
        let start = (range.start - self.distance).max(0.0);
        let end = (range.end - self.distance).min(self.span);
        (end > start).then(|| Self {
            origin: std::array::from_fn(|axis| self.origin[axis] + self.tangent[axis] * start),
            tangent: self.tangent,
            span: end - start,
            distance: self.distance + start,
            ends_at_vertex: self.ends_at_vertex && end == self.span,
        })
    }

    pub(super) fn line(
        &self,
        start: f64,
        length: f64,
        lateral: Vec2,
        stroke: Stroke,
        emit: &mut impl FnMut(Mark),
    ) {
        let end = (start + length).min(self.span);
        let start = start.max(0.0);
        if end > start {
            emit(Mark::Line(
                [self.point(start) + lateral, self.point(end) + lateral],
                stroke,
            ));
        }
    }

    pub(super) fn pattern(
        &self,
        spacing: f64,
        phase: f64,
        runs: &[Run],
        stroke: Stroke,
        emit: &mut impl FnMut(Mark),
    ) {
        let mut offset = phase;
        for &run in runs {
            match run {
                Run::Dash(length) => {
                    let length = f64::from(length);
                    self.repeat(spacing, offset, length, |start| {
                        self.line(start, length, Vec2::ZERO, stroke, emit);
                    });
                }
                Run::Dot(length) => {
                    self.repeat(spacing, offset + f64::from(length) * 0.5, 0.0, |offset| {
                        emit(Mark::Circle {
                            center: self.point(offset),
                            radius: stroke.width * 0.5,
                            color: stroke.color,
                        });
                    });
                }
                Run::Gap(_) => {}
            }
            offset += run.length();
        }
    }

    pub(super) fn tail(
        &self,
        start: f64,
        length: f64,
        lateral: Vec2,
        reverse: bool,
        stroke: Stroke,
        emit: &mut impl FnMut(Mark),
    ) {
        const STEPS: u8 = 8;
        let step = length / f64::from(STEPS);
        for index in 0..STEPS {
            let level = if reverse { STEPS - index } else { index + 1 };
            let opacity = f32::from(level) / f32::from(STEPS);
            let stroke = Stroke::new(stroke.width, stroke.color.gamma_multiply(opacity));
            self.line(start + f64::from(index) * step, step, lateral, stroke, emit);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ScreenSegment {
    from: [f64; 2],
    to: [f64; 2],
    pub(super) tangent: [f64; 2],
    pub(super) length: f64,
}

impl ScreenSegment {
    pub(crate) fn endpoints(&self) -> [Pos2; 2] {
        [self.from, self.to].map(|[x, y]| Pos2::new(x as f32, y as f32))
    }

    pub(crate) fn clipped_bounds(&self, rect: Rect) -> Option<Rect> {
        let part = self.visible(rect, 0.0, None)?;
        Some(Rect::from_two_pos(part.point(0.0), part.point(part.span)))
    }

    pub(crate) fn length_in(&self, rect: Rect) -> f64 {
        self.visible(rect, 0.0, None).map_or(0.0, |part| part.span)
    }

    pub(crate) fn new(from: Pos2, to: Pos2) -> Option<Self> {
        let from = [f64::from(from.x), f64::from(from.y)];
        let to = [f64::from(to.x), f64::from(to.y)];
        let delta = [to[0] - from[0], to[1] - from[1]];
        let length = delta[0].hypot(delta[1]);
        (length > 0.0 && length.is_finite()).then(|| Self {
            from,
            to,
            tangent: delta.map(|component| component / length),
            length,
        })
    }

    pub(super) fn visible(
        &self,
        clip: Rect,
        distance: f64,
        period: Option<f64>,
    ) -> Option<Segment> {
        let screen = |[x, y]: [f64; 2]| Pos2::new(x as f32, y as f32);
        if clip.contains(screen(self.from)) && clip.contains(screen(self.to)) {
            return Some(Segment {
                origin: self.from,
                tangent: self.tangent,
                span: self.length,
                distance,
                ends_at_vertex: true,
            });
        }
        let axis = usize::from(self.tangent[0].abs() < self.tangent[1].abs());
        let other = 1 - axis;
        let direction = self.tangent[axis];
        let delta = self.to[axis] - self.from[axis];
        let slope = self.tangent[other] / direction;
        let intercept =
            (self.from[other] * self.to[axis] - self.to[other] * self.from[axis]) / delta;
        let min = [f64::from(clip.min.x), f64::from(clip.min.y)];
        let max = [f64::from(clip.max.x), f64::from(clip.max.y)];
        // Обрезка по экранной оси сохраняет видимый диапазон, даже когда его концы дают одинаковый t.
        let mut low = self.from[axis].min(self.to[axis]).max(min[axis]);
        let mut high = self.from[axis].max(self.to[axis]).min(max[axis]);
        if slope == 0.0 {
            if intercept < min[other] || intercept > max[other] {
                return None;
            }
        } else {
            let a = (min[other] - intercept) / slope;
            let b = (max[other] - intercept) / slope;
            low = low.max(a.min(b));
            high = high.min(a.max(b));
        }
        if low > high {
            return None;
        }
        let (start, end) = if direction > 0.0 {
            (low, high)
        } else {
            (high, low)
        };
        let mut origin = [0.0; 2];
        origin[axis] = start;
        origin[other] = intercept + slope * start;
        // Берём остатки отдельно, чтобы дальняя начальная точка не поглотила экранное смещение.
        let distance = period.map_or_else(
            || distance + (start - self.from[axis]) / direction,
            |spacing| {
                let axis_period = spacing * direction.abs();
                let advance = (start.rem_euclid(axis_period)
                    - self.from[axis].rem_euclid(axis_period))
                    / direction;
                (distance + advance).rem_euclid(spacing)
            },
        );
        Some(Segment {
            origin,
            tangent: self.tangent,
            span: (end - start) / direction,
            distance,
            ends_at_vertex: end == self.to[axis],
        })
    }
}

#[cfg(test)]
mod tests {
    use egui::{Color32, pos2};

    use super::*;

    #[test]
    fn clip_limits_work_to_the_visible_part_of_a_long_segment() {
        let clip = Rect::from_min_max(pos2(-320.0, -240.0), pos2(320.0, 240.0));
        let far = 1.0e20_f32;
        for (start, end, left) in [(-far, far, -320.0), (far, -far, 320.0)] {
            let line = ScreenSegment::new(pos2(start, 0.0), pos2(end, 0.0)).unwrap();
            let segment = line.visible(clip, 0.0, Some(24.0)).unwrap();
            assert_eq!(segment.point(0.0), pos2(left, 0.0));
            assert_eq!(segment.point(segment.span), pos2(-left, 0.0));
            let mut marks = Vec::new();
            segment.repeat(24.0, 0.0, 0.0, |offset| marks.push(segment.point(offset).x));
            assert!(marks.len() >= 26 && marks.len() <= 27);
            assert!(marks.array_windows().all(|[a, b]| (a - b).abs() == 24.0));
            assert!(marks.iter().all(|&x| {
                (f64::from(x) - f64::from(start).rem_euclid(24.0)).rem_euclid(24.0) == 0.0
            }));
        }
        let outside = ScreenSegment::new(pos2(-600.0, 230.0), pos2(300.0, 730.0)).unwrap();
        assert!(outside.visible(clip, 0.0, Some(24.0)).is_none());
    }

    #[test]
    fn pulse_head_is_brighter_in_the_direction_of_movement() {
        let segment = Segment {
            origin: [0.0, 0.0],
            tangent: [1.0, 0.0],
            span: 40.0,
            distance: 0.0,
            ends_at_vertex: true,
        };
        let stroke = Stroke::new(2.0, Color32::WHITE);
        for reverse in [false, true] {
            let mut pieces = Vec::new();
            segment.tail(
                if reverse { 16.0 } else { 0.0 },
                16.0,
                Vec2::ZERO,
                reverse,
                stroke,
                &mut |mark| {
                    let Mark::Line([from, to], stroke) = mark else {
                        panic!("Expected a line segment");
                    };
                    pieces.push((from.x, to.x, stroke.color.a()));
                },
            );
            let first = pieces.first().unwrap();
            let last = pieces.last().unwrap();
            if reverse {
                assert_eq!((first.0, last.1), (16.0, 32.0));
                assert_eq!(first.2, 255);
                assert!(pieces.array_windows().all(|[a, b]| a.2 > b.2));
            } else {
                assert_eq!((first.0, last.1), (0.0, 16.0));
                assert_eq!(last.2, 255);
                assert!(pieces.array_windows().all(|[a, b]| a.2 < b.2));
            }
        }
    }
}
