use bytemuck::{Pod, Zeroable};
use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, emath::GuiRounding};
use smallvec::SmallVec;

use crate::{Geometry, render::bezier};

const ELLIPSE: u32 = 0;
const RECT: u32 = 1;
const TRIANGLE: u32 = 2;
const LINE: u32 = 3;
const POLYLINE: u32 = 4;
const CURVE: u32 = 8;
const MAX_SEGMENTS: u32 = 32;
const MAX_JOIN_SCALE: f32 = 4.0;

#[derive(Clone, Copy)]
enum Area {
    Ellipse,
    Rectangle { radius: u8, placement: StrokeKind },
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Instance {
    points: [[f32; 2]; 4],
    width: f32,
    kind: u32,
    color: [u8; 4],
    fill: [u8; 4],
}

impl Instance {
    pub(super) const STRIDE: u64 = size_of::<Self>() as u64;

    fn new(points: [[f32; 2]; 4], width: f32, kind: u32, color: Color32) -> Self {
        Self {
            points,
            width,
            kind,
            color: color.to_array(),
            fill: [0; 4],
        }
    }

    pub(super) const fn vertices(&self) -> u32 {
        match self.kind {
            ELLIPSE | RECT | TRIANGLE => 4,
            LINE..CURVE => 8,
            kind => 2 * (kind - CURVE + 3),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Encoder {
    pub(super) origin: Pos2,
    pub(super) clip: Rect,
    pub(super) pixels_per_point: f32,
    pub(super) round_rects: bool,
    pub(super) feather: f32,
    pub(super) opacity: f32,
}

impl Encoder {
    pub(super) fn encode(self, geometry: Geometry<'_>, mut emit: impl FnMut(Instance)) {
        let stroke_opacity = |stroke: Stroke| Stroke::new(stroke.width, self.color(stroke.color));
        match geometry {
            Geometry::Line([a, b], stroke) => {
                let stroke = stroke_opacity(stroke);
                if visible(stroke)
                    && a != b
                    && a.is_finite()
                    && b.is_finite()
                    && self.clip.intersects(
                        Rect::from_two_pos(a, b).expand(stroke.width * 0.5 + self.feather),
                    )
                {
                    emit(Instance::new(
                        [self.local(a), self.local(b), [0.0; 2], [0.0; 2]],
                        stroke.width,
                        LINE,
                        stroke.color,
                    ));
                }
            }
            Geometry::Polyline(points, stroke) => {
                self.stroke_path(points, stroke_opacity(stroke), &mut emit);
            }
            Geometry::Quadratic(points, stroke) => {
                self.curve(bezier::cubic(points), stroke_opacity(stroke), &mut emit);
            }
            Geometry::Cubic(points, stroke) => {
                self.curve(points, stroke_opacity(stroke), &mut emit);
            }
            Geometry::Circle {
                center,
                radius,
                fill,
                stroke,
            } => self.area(
                center,
                Vec2::splat(radius),
                Area::Ellipse,
                (fill, stroke),
                &mut emit,
            ),
            Geometry::Ellipse {
                center,
                radius,
                fill,
                stroke,
            } => self.area(center, radius, Area::Ellipse, (fill, stroke), &mut emit),
            Geometry::Rectangle {
                rect,
                radius,
                fill,
                stroke,
                placement,
            } => {
                let rect = if self.round_rects {
                    self.round_rect(rect)
                } else {
                    rect
                };
                self.area(
                    rect.center(),
                    rect.size() * 0.5,
                    Area::Rectangle { radius, placement },
                    (fill, stroke),
                    &mut emit,
                );
            }
            Geometry::ConvexPolygon {
                points,
                fill,
                stroke,
            } => self.polygon(points, self.color(fill), stroke_opacity(stroke), &mut emit),
        }
    }

    pub(super) fn round_rect(self, rect: Rect) -> Rect {
        let origin = self.origin.to_vec2();
        rect.translate(-origin)
            .round_to_pixels(self.pixels_per_point)
            .translate(origin)
    }

    fn local(self, point: Pos2) -> [f32; 2] {
        (point - self.origin).into()
    }

    fn color(self, color: Color32) -> Color32 {
        if self.opacity == 1.0 {
            color
        } else {
            color.gamma_multiply(self.opacity)
        }
    }

    fn stroke_margin(self, width: f32) -> f32 {
        (width + self.feather) * (0.5 * MAX_JOIN_SCALE) + 0.5 * self.feather
    }

    #[allow(clippy::cast_sign_loss)] // Число сегментов ограничено диапазоном 1..=MAX_SEGMENTS.
    fn curve(self, points: [Pos2; 4], stroke: Stroke, emit: &mut impl FnMut(Instance)) {
        if !visible(stroke)
            || !points.iter().all(|point| point.is_finite())
            || !self
                .clip
                .intersects(Rect::from_points(&points).expand(self.stroke_margin(stroke.width)))
        {
            return;
        }
        let [a, b, c, d] = points;
        let chord = d - a;
        let segments = (3.0 * bezier::curvature(points) * self.pixels_per_point)
            .sqrt()
            .ceil()
            .max(1.0);
        if segments <= MAX_SEGMENTS as f32
            && chord != Vec2::ZERO
            && [b - a, c - b, d - c]
                .into_iter()
                .all(|tangent| tangent.dot(chord) >= 0.0)
        {
            emit(Instance::new(
                points.map(|point| self.local(point)),
                stroke.width,
                CURVE + segments as u32,
                stroke.color,
            ));
        } else {
            // Сложные кривые используют тот же непрерывный штрих, что и ломаные.
            let mut path = SmallVec::<[Pos2; 32]>::from_slice(&[a]);
            bezier::flatten(points, 0.25 / self.pixels_per_point, |point| {
                path.push(point);
            });
            self.stroke_path(&path, stroke, emit);
        }
    }

    fn area(
        self,
        center: Pos2,
        half_size: Vec2,
        area: Area,
        (fill, stroke): (Color32, Stroke),
        emit: &mut impl FnMut(Instance),
    ) {
        let stroke = if visible(stroke) {
            stroke
        } else {
            Stroke::NONE
        };
        if !center.is_finite()
            || !half_size.is_finite()
            || half_size.min_elem() <= 0.0
            || (fill == Color32::TRANSPARENT && stroke.is_empty())
        {
            return;
        }
        let (kind, radius, placement) = match area {
            Area::Ellipse => (ELLIPSE, 0, StrokeKind::Middle),
            Area::Rectangle { radius, placement } => (RECT, radius, placement),
        };
        let outer = match placement {
            StrokeKind::Inside => 0.0,
            StrokeKind::Middle => stroke.width * 0.5,
            StrokeKind::Outside => stroke.width,
        };
        if !self
            .clip
            .expand2(half_size + Vec2::splat(outer + self.feather * 0.5))
            .contains(center)
        {
            return;
        }
        let corner = f32::from(radius).min(half_size.min_elem());
        let mut instance = Instance::new(
            [
                self.local(center),
                half_size.into(),
                [outer, corner],
                [0.0; 2],
            ],
            stroke.width,
            kind,
            self.color(stroke.color),
        );
        instance.fill = self.color(fill).to_array();
        emit(instance);
    }

    fn stroke_path(self, points: &[Pos2], stroke: Stroke, emit: &mut impl FnMut(Instance)) {
        if !visible(stroke) {
            return;
        }
        let mut points = points
            .iter()
            .copied()
            .filter(|point| point.is_finite())
            .scan(None, |last, point| {
                let distinct = *last != Some(point);
                *last = Some(point);
                Some(distinct.then_some(point))
            })
            .flatten();
        let Some(mut a) = points.next() else {
            return;
        };
        let Some(mut b) = points.next() else {
            return;
        };
        let mut normal = normal_of(a, b);
        let mut start_join = normal;
        let mut cap = true;
        for c in points {
            let next_normal = normal_of(b, c);
            let end_join = miter(normal, next_normal);
            self.segment([a, b], [start_join, end_join], [cap, false], stroke, emit);
            a = b;
            b = c;
            normal = next_normal;
            start_join = end_join;
            cap = false;
        }
        self.segment([a, b], [start_join, normal], [cap, true], stroke, emit);
    }

    fn segment(
        self,
        [a, b]: [Pos2; 2],
        [start, end]: [Vec2; 2],
        [cap_start, cap_end]: [bool; 2],
        stroke: Stroke,
        emit: &mut impl FnMut(Instance),
    ) {
        if !self
            .clip
            .intersects(Rect::from_two_pos(a, b).expand(self.stroke_margin(stroke.width)))
        {
            return;
        }
        let kind = POLYLINE + u32::from(cap_start) + 2 * u32::from(cap_end);
        emit(Instance::new(
            [self.local(a), self.local(b), start.into(), end.into()],
            stroke.width,
            kind,
            stroke.color,
        ));
    }

    fn polygon(
        self,
        points: &[Pos2],
        fill: Color32,
        stroke: Stroke,
        emit: &mut impl FnMut(Instance),
    ) {
        let Some((&first, rest)) = points.split_first() else {
            return;
        };
        if rest.len() < 2 || !points.iter().all(|point| point.is_finite()) {
            return;
        }
        let margin = self
            .stroke_margin(if visible(stroke) { stroke.width } else { 0.0 })
            .max(self.feather * MAX_JOIN_SCALE);
        if !self
            .clip
            .intersects(Rect::from_points(points).expand(margin))
        {
            return;
        }
        if fill != Color32::TRANSPARENT {
            let local = |point| self.local(point);
            for &[b, c] in rest.array_windows() {
                emit(Instance::new(
                    [local(first), local(b), local(c), [1.0, 1.0]],
                    1.0,
                    TRIANGLE,
                    fill,
                ));
            }
            self.fringe(points, fill, emit);
        }
        if visible(stroke) {
            self.stroke_closed(points, stroke, emit);
        }
    }

    fn stroke_closed(self, points: &[Pos2], stroke: Stroke, emit: &mut impl FnMut(Instance)) {
        for ([a, b], [inward_a, inward_b]) in boundary(points) {
            self.segment([a, b], [inward_a, inward_b], [false, false], stroke, emit);
        }
    }

    fn fringe(self, points: &[Pos2], color: Color32, emit: &mut impl FnMut(Instance)) {
        if self.feather == 0.0 {
            return;
        }
        let anchor = points[0];
        let clockwise = points[1..]
            .array_windows()
            .map(|&[a, b]| cross(a - anchor, b - anchor))
            .sum::<f32>()
            > 0.0;
        let outside = if clockwise {
            -self.feather
        } else {
            self.feather
        };
        for ([a, b], [normal_a, normal_b]) in boundary(points) {
            let a_outer = self.local(a + normal_a * outside);
            let b_outer = self.local(b + normal_b * outside);
            let a = self.local(a);
            let b = self.local(b);
            emit(Instance::new(
                [a, b, b_outer, [1.0, 0.0]],
                1.0,
                TRIANGLE,
                color,
            ));
            emit(Instance::new(
                [a, b_outer, a_outer, [0.0, 0.0]],
                1.0,
                TRIANGLE,
                color,
            ));
        }
    }
}

fn visible(stroke: Stroke) -> bool {
    !stroke.is_empty() && stroke.width.is_finite()
}

fn normal_of(a: Pos2, b: Pos2) -> Vec2 {
    -(b - a).normalized().rot90()
}

fn miter(a: Vec2, b: Vec2) -> Vec2 {
    let denominator = 1.0 + a.dot(b);
    if denominator <= 2.0 / (MAX_JOIN_SCALE * MAX_JOIN_SCALE) {
        b
    } else {
        (a + b) / denominator
    }
}

fn boundary(points: &[Pos2]) -> impl Iterator<Item = ([Pos2; 2], [Vec2; 2])> + '_ {
    let first = points[0];
    let last = points[points.len() - 1];
    let closing = normal_of(last, first);
    let initial = normal_of(first, points[1]);
    let mut normal = initial;
    let mut join = miter(closing, initial);
    let ends = points[1..].iter().copied().chain([first]);
    let next_normals = points[1..]
        .array_windows()
        .map(|&[a, b]| normal_of(a, b))
        .chain([closing, initial]);
    points
        .iter()
        .copied()
        .zip(ends)
        .zip(next_normals)
        .map(move |(edge, next)| {
            let end = miter(normal, next);
            normal = next;
            (edge.into(), [std::mem::replace(&mut join, end), end])
        })
}

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2};

    use super::*;

    #[test]
    fn clip_rejects_offscreen_instances_and_keeps_stroke_coverage() {
        let mut encoder = Encoder {
            origin: Pos2::ZERO,
            clip: Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0)),
            pixels_per_point: 1.0,
            round_rects: true,
            feather: 1.0,
            opacity: 1.0,
        };
        let white = Color32::WHITE;
        let stroke = Stroke::new(4.0, white);
        let outside = Geometry::Line([pos2(-10.0, 5.0), pos2(-10.0, 20.0)], stroke);
        let overlapping = Geometry::Line([pos2(-2.2, 5.0), pos2(-2.2, 20.0)], stroke);
        let circle = Geometry::circle(pos2(-11.0, 20.0), 5.0, white, stroke);
        let cubic = Geometry::Cubic(
            [
                pos2(-15.0, 5.0),
                pos2(-30.0, 5.0),
                pos2(-14.0, 30.0),
                pos2(-15.0, 60.0),
            ],
            stroke,
        );
        for geometry in [outside, circle, cubic] {
            encoder.encode(geometry, |_| {
                panic!("Offscreen geometry produced a GPU instance")
            });
        }
        let count = |encoder: Encoder, geometry| {
            let mut count = 0;
            encoder.encode(geometry, |_| count += 1);
            count
        };
        assert_eq!(count(encoder, overlapping), 1);
        encoder.clip = Rect::EVERYTHING;
        assert_eq!(count(encoder, outside), 1);
    }
}
