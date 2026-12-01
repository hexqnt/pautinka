use std::ops::Range;

use egui::{
    Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2,
    epaint::{CubicBezierShape, QuadraticBezierShape},
};

use crate::{
    CrossingOptions, Curve, Edge, EdgeAnimation, EdgeProgress, EdgeStyle, EdgeTrack,
    ParticleOptions, RenderContext, TravelDirection,
    crossings::{AnimationSection, EdgeSections},
    playback::PacketFrame,
};

use super::pattern::{Pattern, Run};

#[derive(Clone, Copy)]
pub(super) enum Mark {
    Line([Pos2; 2], Stroke),
    Circle {
        center: Pos2,
        radius: f32,
        color: Color32,
    },
}

impl Mark {
    pub(super) fn paint(self, painter: &Painter, halo: Option<Stroke>) {
        painter.add(self.shape(halo));
    }

    pub(super) fn shape(self, halo: Option<Stroke>) -> Shape {
        match self {
            Self::Line(points, stroke) => Shape::line_segment(points, halo.unwrap_or(stroke)),
            Self::Circle {
                center,
                radius,
                color,
            } => {
                let (radius, color) =
                    halo.map_or((radius, color), |stroke| (stroke.width * 0.5, stroke.color));
                Shape::circle_filled(center, radius, color)
            }
        }
    }
}

enum PeriodicInk {
    Conveyor {
        half_size: Vec2,
        stroke: Stroke,
    },
    DashShift {
        pattern: Pattern,
        stroke: Stroke,
    },
    Particles {
        radius: f32,
        color: Color32,
        extent: f64,
        step: f64,
    },
    Pulse {
        length: f64,
        stroke: Stroke,
    },
}

struct Cycle {
    ink: PeriodicInk,
    lane: f32,
    directions: &'static [bool],
    phase: f64,
    spacing: f64,
    fade: Option<Fade>,
}

struct Fade {
    range: Range<f64>,
    distance: f64,
}

impl Fade {
    fn opacity(&self, position: f64) -> f32 {
        if self.distance == 0.0 {
            return 1.0;
        }
        ((position - self.range.start).min(self.range.end - position) / self.distance)
            .clamp(0.0, 1.0) as f32
    }
}

enum Effect {
    Periodic(Cycle),
    Packet {
        head: f64,
        radius: f32,
        tail: f64,
        color: Color32,
        reverse: bool,
        drawn: bool,
    },
    Reveal {
        range: Range<f64>,
        pattern: Pattern,
        period: f64,
        phase: f64,
        stroke: Stroke,
    },
    Progress {
        range: Range<f64>,
        stroke: Stroke,
    },
}

pub(super) struct Flow {
    clip: Rect,
    effect: Effect,
    distance: f64,
    pub(super) visible: bool,
}

impl Flow {
    pub(super) fn periodic(
        context: &RenderContext<'_>,
        track: EdgeTrack,
        edge: Edge<'_>,
        style: EdgeStyle,
        time: f64,
        direction: Option<TravelDirection>,
        measured_length: impl FnOnce() -> f64,
    ) -> Option<Self> {
        let directions = match direction {
            Some(TravelDirection::Forward) => &[false][..],
            Some(TravelDirection::Reverse) => &[true][..],
            None => edge.direction.arrows(),
        };
        let clip = clipped_viewport(context);
        if directions.is_empty() || !clip.is_positive() || !time.is_finite() {
            return None;
        }
        let both = edge.direction == crate::Direction::Both;
        let color = style.stroke.color;
        let (effect, speed, spacing, lane, margin, min_length) = match track.animation {
            EdgeAnimation::Conveyor(options) => {
                let stroke = options.resolved_stroke(color);
                if stroke.is_empty() {
                    return None;
                }
                (
                    PeriodicInk::Conveyor {
                        half_size: options.marker_size() * 0.5,
                        stroke,
                    },
                    options.speed(),
                    f64::from(options.spacing()),
                    options.lane_offset(both),
                    options.margin(both),
                    options.marker_size().x,
                )
            }
            EdgeAnimation::DashShift(options) => {
                if both
                    || (style.stroke.is_empty() && style.halo.is_none_or(|halo| halo.is_empty()))
                {
                    return None;
                }
                let pattern = Pattern::new(style.pattern, style.stroke.width);
                let spacing = pattern.period();
                if spacing < 1.0 {
                    return None;
                }
                (
                    PeriodicInk::DashShift {
                        pattern,
                        stroke: style.stroke,
                    },
                    options.speed(),
                    spacing,
                    0.0,
                    style.outer_width() * 0.5,
                    0.0,
                )
            }
            EdgeAnimation::Particles(options) => {
                particle_cycle(options, 0.0, f64::from(options.spacing()), both, color)?
            }
            EdgeAnimation::Bursts(options) => {
                let particle = options.particle();
                let extent = f64::from(options.count().get() - 1) * f64::from(particle.spacing());
                particle_cycle(particle, extent, f64::from(options.gap()), both, color)?
            }
            EdgeAnimation::Pulse(options) => {
                let stroke = options.resolved_stroke(color);
                if stroke.is_empty() {
                    return None;
                }
                let radius = stroke.width * 0.5;
                let lane = lateral_offset(both, radius);
                (
                    PeriodicInk::Pulse {
                        length: f64::from(options.tail_length()),
                        stroke,
                    },
                    options.speed(),
                    f64::from(options.spacing()),
                    lane,
                    lane + radius,
                    0.0,
                )
            }
        };
        let path_length = f64::from(edge.path.length()) * f64::from(context.camera.zoom);
        if path_length == 0.0 || path_length < f64::from(min_length) || !margin.is_finite() {
            return None;
        }
        let speed = f64::from(speed);
        let mut phase = time.rem_euclid(spacing / speed) * speed;
        let offset = track.phase.resolve(edge.id);
        if offset != 0.0 {
            phase = (phase + offset * spacing).rem_euclid(spacing);
        }
        let fade = track.marker_fade().map(|fade| {
            let padding = f64::from(fade.padding());
            Fade {
                range: padding..(measured_length() - padding),
                distance: f64::from(fade.length()),
            }
        });
        Some(Self {
            clip: clip.expand(margin),
            effect: Effect::Periodic(Cycle {
                ink: effect,
                lane,
                directions,
                phase,
                spacing,
                fade,
            }),
            distance: 0.0,
            visible: false,
        })
    }

    pub(super) fn replaces_pattern(&self) -> bool {
        matches!(
            self.effect,
            Effect::Periodic(Cycle {
                ink: PeriodicInk::DashShift { .. },
                ..
            }) | Effect::Reveal { .. }
        )
    }

    pub(super) fn is_reveal(&self) -> bool {
        matches!(self.effect, Effect::Reveal { .. })
    }

    pub(super) fn reveal(
        context: &RenderContext<'_>,
        style: EdgeStyle,
        length: f64,
        direction: TravelDirection,
        progress: f64,
    ) -> Self {
        let pattern = Pattern::new(style.pattern, style.stroke.width);
        Self {
            clip: clipped_viewport(context).expand(style.outer_width() * 0.5),
            effect: Effect::Reveal {
                range: progress_range(length, direction, progress),
                period: pattern.period(),
                pattern,
                phase: 0.0,
                stroke: style.stroke,
            },
            distance: 0.0,
            visible: false,
        }
    }

    pub(super) fn progress(
        context: &RenderContext<'_>,
        length: f64,
        progress: EdgeProgress,
    ) -> Self {
        let stroke = progress.stroke();
        Self {
            clip: clipped_viewport(context).expand(stroke.width * 0.5),
            effect: Effect::Progress {
                range: progress_range(
                    length,
                    progress.direction,
                    f64::from(progress.fraction.get()),
                ),
                stroke,
            },
            distance: 0.0,
            visible: false,
        }
    }

    pub(super) fn packet(
        context: &RenderContext<'_>,
        length: f64,
        color: Color32,
        frame: PacketFrame,
    ) -> Option<Self> {
        let color = frame.options.color().unwrap_or(color);
        let clip = clipped_viewport(context);
        if color == Color32::TRANSPARENT || length <= 0.0 || !clip.is_positive() {
            return None;
        }
        let radius = frame.options.diameter() * 0.5;
        Some(Self {
            clip: clip.expand(radius),
            effect: Effect::Packet {
                head: frame.direction.path_fraction(frame.progress) * length,
                radius,
                tail: f64::from(frame.options.tail_length()),
                color,
                reverse: frame.direction == TravelDirection::Reverse,
                drawn: false,
            },
            distance: 0.0,
            visible: false,
        })
    }

    fn period(&self) -> Option<f64> {
        match &self.effect {
            Effect::Periodic(cycle) if cycle.fade.is_none() => Some(cycle.spacing),
            _ => None,
        }
    }

    pub(super) fn begin_section(&mut self) {
        // Прорисовка использует ту же начальную фазу участка, что и статический рисунок.
        if let Effect::Reveal { phase, period, .. } = &mut self.effect
            && *period >= 1.0
        {
            *phase = self.distance.rem_euclid(*period);
        }
    }

    pub(super) fn advance(&mut self, length: f64) {
        self.distance = advanced(self.distance, length, self.period());
    }

    pub(super) fn segment(&mut self, line: &ScreenSegment, mut emit: impl FnMut(Mark)) {
        let distance = self.distance;
        let period = self.period();
        self.distance = advanced(distance, line.length, period);
        let Some(segment) = line.visible(self.clip, distance, period) else {
            return;
        };
        match &mut self.effect {
            Effect::Periodic(cycle) => {
                if let Some(fade) = &cycle.fade {
                    if let Some(part) = segment.limit(&fade.range) {
                        self.visible = true;
                        cycle.paint(
                            &part,
                            line.tangent,
                            |offset| fade.opacity(part.distance + offset),
                            &mut emit,
                        );
                    }
                } else {
                    self.visible = true;
                    cycle.paint(&segment, line.tangent, |_| 1.0, &mut emit);
                }
            }
            Effect::Progress { range, stroke } => {
                if let Some(part) = segment.limit(range) {
                    part.line(0.0, part.span, Vec2::ZERO, *stroke, &mut emit);
                }
            }
            Effect::Reveal {
                range,
                pattern,
                period,
                phase,
                stroke,
            } => {
                if let Some(part) = segment.limit(range) {
                    if *period >= 1.0 {
                        part.pattern(*period, *phase, pattern.runs(), *stroke, &mut emit);
                    } else {
                        part.line(0.0, part.span, Vec2::ZERO, *stroke, &mut emit);
                    }
                }
            }
            Effect::Packet {
                head,
                radius,
                tail,
                color,
                reverse,
                drawn,
            } => {
                let offset = *head - segment.distance;
                if *tail > 0.0 {
                    let start = if *reverse { offset } else { offset - *tail };
                    if start < segment.span && start + *tail > 0.0 {
                        let stroke = Stroke::new(*radius * 1.35, *color);
                        segment.tail(start, *tail, Vec2::ZERO, *reverse, stroke, &mut emit);
                    }
                }
                if !*drawn && offset >= -1e-7 && offset <= segment.span + 1e-7 {
                    *drawn = true;
                    emit(Mark::Circle {
                        center: segment.point(offset.clamp(0.0, segment.span)),
                        radius: *radius,
                        color: *color,
                    });
                }
            }
        }
    }
}

fn advanced(distance: f64, length: f64, period: Option<f64>) -> f64 {
    period.map_or(distance + length, |spacing| {
        let next = distance + length.rem_euclid(spacing);
        if next >= spacing {
            next - spacing
        } else {
            next
        }
    })
}

fn progress_range(length: f64, direction: TravelDirection, progress: f64) -> Range<f64> {
    let reach = progress * length;
    match direction {
        TravelDirection::Forward => 0.0..reach,
        TravelDirection::Reverse => (length - reach)..length,
    }
}

impl Cycle {
    fn paint(
        &self,
        segment: &Segment,
        tangent: [f64; 2],
        opacity: impl Fn(f64) -> f32,
        emit: &mut impl FnMut(Mark),
    ) {
        let unit = Vec2::new(tangent[0] as f32, tangent[1] as f32);
        for &reverse in self.directions {
            let (phase, tangent) = if reverse {
                (-self.phase, -unit)
            } else {
                (self.phase, unit)
            };
            let normal = -tangent.rot90();
            let lateral = normal * self.lane;
            match &self.ink {
                PeriodicInk::Conveyor { half_size, stroke } => {
                    let depth = tangent * half_size.x;
                    let wing = normal * half_size.y;
                    segment.repeat(self.spacing, phase, 0.0, |offset| {
                        let alpha = opacity(offset);
                        if alpha == 0.0 {
                            return;
                        }
                        let stroke = if alpha == 1.0 {
                            *stroke
                        } else {
                            Stroke::new(stroke.width, stroke.color.gamma_multiply(alpha))
                        };
                        let center = segment.point(offset) + lateral;
                        let tip = center + depth;
                        let back = center - depth;
                        emit(Mark::Line([back + wing, tip], stroke));
                        emit(Mark::Line([back - wing, tip], stroke));
                    });
                }
                PeriodicInk::Particles {
                    radius,
                    color,
                    extent,
                    step,
                } => {
                    let phase = if reverse { phase - extent } else { phase };
                    segment.repeat(self.spacing, phase, *extent, |start| {
                        let end = (start + extent).min(segment.span);
                        let mut offset = start + (-start / step).ceil().max(0.0) * step;
                        while offset <= end && segment.includes(offset) {
                            let alpha = opacity(offset);
                            if alpha > 0.0 {
                                emit(Mark::Circle {
                                    center: segment.point(offset) + lateral,
                                    radius: *radius,
                                    color: if alpha == 1.0 {
                                        *color
                                    } else {
                                        color.gamma_multiply(alpha)
                                    },
                                });
                            }
                            let next = offset + step;
                            if next <= offset {
                                break;
                            }
                            offset = next;
                        }
                    });
                }
                PeriodicInk::DashShift { pattern, stroke } => {
                    segment.pattern(self.spacing, phase, pattern.runs(), *stroke, emit);
                }
                PeriodicInk::Pulse { length, stroke } => {
                    let start = if reverse { phase } else { phase - length };
                    segment.repeat(self.spacing, start, *length, |start| {
                        segment.tail(start, *length, lateral, reverse, *stroke, emit);
                    });
                }
            }
        }
    }
}

fn clipped_viewport(context: &RenderContext<'_>) -> Rect {
    context.viewport.intersect(context.painter.clip_rect())
}

fn particle_cycle(
    options: ParticleOptions,
    extent: f64,
    gap: f64,
    both: bool,
    base_color: Color32,
) -> Option<(PeriodicInk, f32, f64, f32, f32, f32)> {
    let color = options.color().unwrap_or(base_color);
    let radius = options.diameter() * 0.5;
    let lane = lateral_offset(both, radius);
    (color != Color32::TRANSPARENT).then_some((
        PeriodicInk::Particles {
            radius,
            color,
            extent,
            step: f64::from(options.spacing()),
        },
        options.speed(),
        extent + gap,
        lane,
        lane + radius,
        options.diameter(),
    ))
}

pub(super) fn measured_length(
    context: &RenderContext<'_>,
    sections: &EdgeSections<'_>,
    options: CrossingOptions,
) -> f64 {
    let zoom = context.camera.zoom;
    let mut length = 0.0;
    sections.animated(options, zoom, |section| {
        let curve = match section {
            AnimationSection::Body(curve) => curve,
            AnimationSection::Bridge { points, .. } => Curve::Polyline(points),
            AnimationSection::Gap(gap) => {
                length += f64::from(gap) * f64::from(zoom);
                return;
            }
        };
        curve_segments(context, curve, |line| length += line.length);
    });
    length
}

pub(super) fn curve_segments(
    context: &RenderContext<'_>,
    curve: Curve<'_>,
    mut emit: impl FnMut(ScreenSegment),
) {
    let mut segment = |from, to| {
        if let Some(line) = ScreenSegment::new(from, to) {
            emit(line);
        }
    };
    let camera = context.camera;
    let viewport = context.viewport;
    let screen = |point| camera.to_screen(point, viewport);
    match curve {
        Curve::Polyline(points) => {
            let mut points = points.iter().copied().map(screen);
            if let Some(mut from) = points.next() {
                for to in points {
                    segment(from, to);
                    from = to;
                }
            }
        }
        Curve::Quadratic(points) => {
            let points = points.map(screen);
            if let Some(tolerance) = flattening_tolerance(&points) {
                let shape = QuadraticBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    Stroke::NONE,
                );
                let mut from = points[0];
                shape.for_each_flattened_with_t(tolerance, &mut |to, _| {
                    segment(from, to);
                    from = to;
                });
            }
        }
        Curve::Cubic(points) => {
            let points = points.map(screen);
            if let Some(tolerance) = flattening_tolerance(&points) {
                let shape = CubicBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    Stroke::NONE,
                );
                let mut from = points[0];
                shape.for_each_flattened_with_t(tolerance, &mut |to, _| {
                    segment(from, to);
                    from = to;
                });
            }
        }
    }
}

fn lateral_offset(both: bool, radius: f32) -> f32 {
    if both { radius + 2.0 } else { 0.0 }
}

struct Segment {
    origin: [f64; 2],
    tangent: [f64; 2],
    span: f64,
    distance: f64,
    ends_at_vertex: bool,
}

impl Segment {
    fn point(&self, offset: f64) -> Pos2 {
        Pos2::new(
            (self.origin[0] + self.tangent[0] * offset) as f32,
            (self.origin[1] + self.tangent[1] * offset) as f32,
        )
    }

    fn repeat(&self, spacing: f64, phase: f64, extent: f64, mut emit: impl FnMut(f64)) {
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

    fn includes(&self, offset: f64) -> bool {
        offset < self.span || (offset == self.span && !self.ends_at_vertex)
    }

    fn limit(&self, range: &Range<f64>) -> Option<Self> {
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

    fn line(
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

    fn pattern(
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

    fn tail(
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

fn flattening_tolerance(points: &[Pos2]) -> Option<f32> {
    let bounds = Rect::from_points(points);
    let span = bounds.size().max_elem();
    // Ограничиваем число шагов на очень далёких контрольных точках.
    (span.is_finite() && points.iter().all(|point| point.is_finite()))
        .then(|| (span / 65_536.0).max(0.25))
}

pub(super) struct ScreenSegment {
    from: [f64; 2],
    to: [f64; 2],
    tangent: [f64; 2],
    length: f64,
}

impl ScreenSegment {
    fn new(from: Pos2, to: Pos2) -> Option<Self> {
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

    fn visible(&self, clip: Rect, distance: f64, period: Option<f64>) -> Option<Segment> {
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
    use egui::pos2;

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
