use egui::{Pos2, Rect};

pub(crate) fn cubic([a, b, c]: [Pos2; 3]) -> [Pos2; 4] {
    [a, a.lerp(b, 2.0 / 3.0), c.lerp(b, 2.0 / 3.0), c]
}

pub(crate) fn curvature([a, b, c, d]: [Pos2; 4]) -> f32 {
    ((c - b) - (b - a))
        .length()
        .max(((d - c) - (c - b)).length())
}

/// Обходит концы отрезков после разбиения de Casteljau. Первая точка принадлежит вызывающему.
pub(crate) fn flatten(points: [Pos2; 4], tolerance: f32, mut emit: impl FnMut(Pos2)) {
    fn visit(points: [Pos2; 4], tolerance: f32, depth: u8, emit: &mut impl FnMut(Pos2)) {
        let [a, b, c, d] = points;
        if depth == 0 || curvature(points) <= tolerance {
            emit(d);
            return;
        }
        let ab = a.lerp(b, 0.5);
        let bc = b.lerp(c, 0.5);
        let cd = c.lerp(d, 0.5);
        let left = ab.lerp(bc, 0.5);
        let right = bc.lerp(cd, 0.5);
        let mid = left.lerp(right, 0.5);
        visit([a, ab, left, mid], tolerance, depth - 1, emit);
        visit([mid, right, cd, d], tolerance, depth - 1, emit);
    }

    let span = Rect::from_points(&points).size().max_elem();
    if span.is_finite() && points.iter().all(|point| point.is_finite()) {
        // Ошибка хорды не превышает 3/4 от максимума конечных разностей второго порядка.
        visit(
            points,
            tolerance.max(span / 65_536.0) * (4.0 / 3.0),
            12,
            &mut emit,
        );
    }
}
