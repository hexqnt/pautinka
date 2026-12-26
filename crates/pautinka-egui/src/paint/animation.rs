use std::ops::Range;

use egui::{Color32, Pos2, Rect, Stroke, Vec2};

use crate::{
    CrossingOptions, Curve, Edge, EdgeAnimation, EdgeProgress, EdgeStyle, EdgeTrack, Geometry,
    ParticleOptions, RenderContext, TravelDirection,
    crossings::{AnimationSection, EdgeSections},
    playback::PacketFrame,
    render::bezier,
};

use super::pattern::Pattern;
pub(crate) use segment::ScreenSegment;
use segment::Segment;

mod segment;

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
    pub(super) fn geometry(self, halo: Option<Stroke>) -> Geometry<'static> {
        match self {
            Self::Line(points, stroke) => Geometry::Line(points, halo.unwrap_or(stroke)),
            Self::Circle {
                center,
                radius,
                color,
            } => {
                let (radius, color) =
                    halo.map_or((radius, color), |stroke| (stroke.width * 0.5, stroke.color));
                Geometry::circle(center, radius, color, Stroke::NONE)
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

struct Cycle {
    ink: PeriodicInk,
    lane: f32,
    directions: &'static [bool],
    phase: f64,
    spacing: f64,
    fade: Option<Fade>,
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
        Curve::Quadratic(points) => flatten_segments(bezier::cubic(points.map(screen)), segment),
        Curve::Cubic(points) => flatten_segments(points.map(screen), segment),
    }
}

fn flatten_segments(points: [Pos2; 4], mut segment: impl FnMut(Pos2, Pos2)) {
    let mut from = points[0];
    bezier::flatten(points, 0.25, |to| {
        segment(from, to);
        from = to;
    });
}

fn lateral_offset(both: bool, radius: f32) -> f32 {
    if both { radius + 2.0 } else { 0.0 }
}
