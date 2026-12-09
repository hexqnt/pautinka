use egui::{Pos2, Rect};

use crate::{EdgePath, PathSample, RevealOptions};

use super::{RevealEasing, Timing};

pub(crate) struct Morph {
    pub(super) index: usize,
    pub(super) timing: Timing,
    pub(super) swept_bounds: Rect,
    bounds: Rect,
    pairs: Box<[[Pos2; 2]]>,
    points: Box<[Pos2]>,
    arrows: [[PathSample; 2]; 2],
    midpoints: [Pos2; 2],
    easing: RevealEasing,
    progress: f32,
}

impl Morph {
    pub(super) fn new(
        index: usize,
        from: &EdgePath,
        to: &EdgePath,
        start: f64,
        options: RevealOptions,
    ) -> Self {
        let a = distances(from.points());
        let b = distances(to.points());
        let mut fractions = a
            .iter()
            .copied()
            .chain(b.iter().copied())
            .collect::<Vec<_>>();
        fractions.sort_unstable_by(f64::total_cmp);
        fractions.dedup();
        let pairs = fractions
            .into_iter()
            .map(|t| [point_at(from.points(), &a, t), point_at(to.points(), &b, t)])
            .collect::<Box<[_]>>();
        let points = pairs.iter().map(|pair| pair[0]).collect();
        Self {
            index,
            timing: Timing {
                start,
                duration: options.duration().as_secs_f64(),
            },
            swept_bounds: from.bounds().union(to.bounds()),
            bounds: from.bounds(),
            pairs,
            points,
            arrows: [false, true]
                .map(|reverse| [from.arrow_sample(reverse), to.arrow_sample(reverse)]),
            midpoints: [from.midpoint(), to.midpoint()],
            easing: options.easing(),
            progress: 0.0,
        }
    }

    pub(super) fn sample(&mut self, time: f64) {
        let progress = self.easing.apply(self.timing.progress(time)) as f32;
        if self.progress != progress {
            self.progress = progress;
            let mut bounds = Rect::NOTHING;
            for (point, &[from, to]) in self.points.iter_mut().zip(&self.pairs) {
                *point = from.lerp(to, progress);
                bounds.extend_with(*point);
            }
            self.bounds = bounds;
        }
    }

    pub(crate) fn points(&self) -> &[Pos2] {
        &self.points
    }

    pub(crate) fn bounds(&self) -> Rect {
        self.bounds
    }

    pub(crate) fn arrow(&self, reverse: bool) -> PathSample {
        let [a, b] = self.arrows[usize::from(reverse)];
        PathSample {
            position: a.position.lerp(b.position, self.progress),
            tangent: egui::lerp(a.tangent..=b.tangent, self.progress).normalized(),
        }
    }

    pub(crate) fn midpoint(&self) -> Pos2 {
        self.midpoints[0].lerp(self.midpoints[1], self.progress)
    }
}

fn distances(points: &[Pos2]) -> Vec<f64> {
    let mut positions = Vec::with_capacity(points.len());
    positions.push(0.0);
    let mut total = 0.0;
    for &[a, b] in points.array_windows() {
        total += (f64::from(b.x) - f64::from(a.x)).hypot(f64::from(b.y) - f64::from(a.y));
        positions.push(total);
    }
    if total > 0.0 {
        for distance in &mut positions {
            *distance /= total;
        }
    }
    positions
}

fn point_at(points: &[Pos2], distances: &[f64], fraction: f64) -> Pos2 {
    let end = distances.partition_point(|&distance| distance < fraction);
    if end == 0 {
        return points[0];
    }
    if end == distances.len() {
        return points[end - 1];
    }
    let start = end - 1;
    let t = (fraction - distances[start]) / (distances[end] - distances[start]);
    points[start].lerp(points[end], t as f32)
}
