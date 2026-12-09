use egui::{Pos2, Rect};

pub(super) fn bezier<const N: usize>(points: [Pos2; N]) -> Rect {
    let [x, y] = [0, 1].map(|axis| extrema(points.map(|point| f64::from(point[axis]))));
    Rect::from_min_max(Pos2::new(x[0], y[0]), Pos2::new(x[1], y[1]))
}

fn extrema<const N: usize>(points: [f64; N]) -> [f32; 2] {
    let (a, b, c) = match points.as_slice() {
        [a, b, c] => (0.0, (c - b) - (b - a), b - a),
        [a, b, c, d] => {
            let [first, middle, last] = [b - a, c - b, d - c];
            (first - 2.0 * middle + last, 2.0 * (middle - first), first)
        }
        _ => unreachable!("Expected quadratic or cubic control points"),
    };
    let roots = if a == 0.0 {
        [-c / b, f64::NAN]
    } else {
        let q = -0.5 * (b + (b * b - 4.0 * a * c).sqrt().copysign(b));
        [q / a, c / q]
    };
    let first = points[0];
    let last = points[N - 1];
    let mut min = first.min(last);
    let mut max = first.max(last);
    for t in roots {
        if 0.0 < t && t < 1.0 {
            let mut work = points;
            for count in (1..N).rev() {
                for i in 0..count {
                    work[i] += (work[i + 1] - work[i]) * t;
                }
            }
            min = min.min(work[0]);
            max = max.max(work[0]);
        }
    }
    [min as f32, max as f32]
}
