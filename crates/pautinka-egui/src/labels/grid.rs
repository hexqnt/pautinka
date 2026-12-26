use egui::{Rect, Vec2};

const NONE: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct EdgeObstacle {
    pub line: crate::paint::ScreenSegment,
    pub width: f32,
}

impl EdgeObstacle {
    fn bounds(&self) -> Rect {
        let [a, b] = self.line.endpoints();
        Rect::from_two_pos(a, b).expand(self.width * 0.5)
    }

    fn overlap(&self, rect: Rect) -> f64 {
        self.line.length_in(rect.expand(self.width * 0.5)) * f64::from(self.width)
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Rect(Rect),
    Edge(usize),
}

struct Obstacle {
    shape: Shape,
    weight: f64,
    seen: u64,
}

struct Link {
    obstacle: usize,
    next: usize,
}

/// Плоские буферы переиспользуются; длинные подписи не требуют отдельных Vec для каждой ячейки.
pub(super) struct Grid {
    viewport: Rect,
    columns: usize,
    rows: usize,
    cell: Vec2,
    heads: Vec<usize>,
    links: Vec<Link>,
    obstacles: Vec<Obstacle>,
    pub edges: Vec<EdgeObstacle>,
    query: u64,
}

impl Grid {
    #[expect(
        clippy::cast_sign_loss,
        reason = "Число ячеек ограничено диапазоном 1..=256"
    )]
    pub fn clear(&mut self, viewport: Rect) {
        self.viewport = viewport;
        self.columns = ((viewport.width() / 64.0).ceil() as usize).clamp(1, 256);
        self.rows = ((viewport.height() / 64.0).ceil() as usize).clamp(1, 256);
        self.cell = viewport.size().max(Vec2::splat(1.0))
            / Vec2::new(self.columns as f32, self.rows as f32);
        self.heads.resize(self.columns * self.rows, NONE);
        self.heads.fill(NONE);
        self.links.clear();
        self.obstacles.clear();
        self.query = 0;
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "Отсечение по viewport даёт неотрицательные координаты ячеек"
    )]
    fn cells(&self, rect: Rect) -> Option<([usize; 2], [usize; 2])> {
        let clipped = rect.intersect(self.viewport);
        if !clipped.is_positive() {
            return None;
        }
        let min = (clipped.min - self.viewport.min) / self.cell;
        let max = (clipped.max - self.viewport.min) / self.cell;
        Some((
            [
                (min.x as usize).min(self.columns - 1),
                (max.x as usize).min(self.columns - 1),
            ],
            [
                (min.y as usize).min(self.rows - 1),
                (max.y as usize).min(self.rows - 1),
            ],
        ))
    }

    pub fn insert(&mut self, rect: Rect, weight: f32) {
        self.add(rect, weight, Shape::Rect(rect));
    }

    pub fn insert_edges(&mut self, weight: f32) {
        for index in 0..self.edges.len() {
            self.add(self.edges[index].bounds(), weight, Shape::Edge(index));
        }
    }

    // Для диагонали ограничиваем диапазон столбцов отдельно в каждой строке.
    fn edge_columns(&self, edge: &EdgeObstacle, row: usize) -> Option<[usize; 2]> {
        let radius = edge.width * 0.5;
        let mut strip = self.viewport;
        strip.min.y += row as f32 * self.cell.y;
        strip.max.y = strip.min.y + self.cell.y;
        let bounds = edge.line.clipped_bounds(strip.expand(radius))?;
        let (columns, _) = self.cells(bounds.expand(radius))?;
        Some(columns)
    }

    fn add(&mut self, rect: Rect, weight: f32, shape: Shape) {
        let Some(([left, right], [top, bottom])) = self.cells(rect) else {
            return;
        };
        let obstacle = self.obstacles.len();
        self.obstacles.push(Obstacle {
            shape,
            weight: f64::from(weight),
            seen: 0,
        });
        for row in top..=bottom {
            let start = row * self.columns;
            let [first, last] = match shape {
                Shape::Edge(index) if right > left && bottom > top => {
                    let Some(columns) = self.edge_columns(&self.edges[index], row) else {
                        continue;
                    };
                    columns
                }
                _ => [left, right],
            };
            for head in &mut self.heads[start + first..=start + last] {
                self.links.push(Link {
                    obstacle,
                    next: *head,
                });
                *head = self.links.len() - 1;
            }
        }
    }

    pub fn overlap(&mut self, rect: Rect) -> f64 {
        let Some(([left, right], [top, bottom])) = self.cells(rect) else {
            return 0.0;
        };
        self.query = self.query.wrapping_add(1);
        if self.query == 0 {
            for obstacle in &mut self.obstacles {
                obstacle.seen = 0;
            }
            self.query = 1;
        }
        let mut cost = 0.0;
        let candidate_area = area(rect).max(f64::MIN_POSITIVE);
        for row in top..=bottom {
            let start = row * self.columns;
            for &head in &self.heads[start + left..=start + right] {
                let mut link = head;
                while link != NONE {
                    let entry = &self.links[link];
                    let obstacle = &mut self.obstacles[entry.obstacle];
                    if obstacle.seen != self.query {
                        obstacle.seen = self.query;
                        let overlap = match obstacle.shape {
                            Shape::Rect(bounds) => area(rect.intersect(bounds)),
                            Shape::Edge(index) => self.edges[index].overlap(rect),
                        };
                        cost += overlap / candidate_area * obstacle.weight;
                    }
                    link = entry.next;
                }
            }
        }
        cost
    }
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            viewport: Rect::ZERO,
            columns: 0,
            rows: 0,
            cell: Vec2::ZERO,
            heads: Vec::new(),
            links: Vec::new(),
            obstacles: Vec::new(),
            edges: Vec::new(),
            query: 0,
        }
    }
}

pub(super) fn area(rect: Rect) -> f64 {
    let width = (f64::from(rect.max.x) - f64::from(rect.min.x)).max(0.0);
    let height = (f64::from(rect.max.y) - f64::from(rect.min.y)).max(0.0);
    width * height
}
