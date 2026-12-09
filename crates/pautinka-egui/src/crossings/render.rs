use std::{
    cell::{Cell, OnceCell},
    collections::BTreeMap,
    ops::Range,
};

use egui::{Pos2, Vec2};

use crate::{Edge, EdgeId, EdgePath, Graph, geometry::Curve};

use super::{
    BridgeSide, Crossing, CrossingCache, CrossingMode, CrossingOptions, CrossingOrder,
    CrossingPoints, CrossingSize, EdgeCrossings,
};

pub(crate) enum AnimationSection<'a> {
    Body(Curve<'a>),
    Gap(f32),
    Bridge { start: f32, points: &'a [Pos2] },
}

#[derive(Clone, Copy)]
struct Decoration {
    from: f32,
    to: f32,
    bridge: bool,
}

#[derive(Default)]
pub(crate) struct BridgeScratch(Vec<Option<bool>>);

impl BridgeScratch {
    pub(crate) fn start(&mut self, cache: &CrossingCache, enabled: bool) -> &[Cell<Option<bool>>] {
        // Масштаб, порядок рёбер и ширины берутся из текущего прохода отрисовки.
        if enabled {
            self.0.clear();
            self.0.resize(cache.crossings.len(), None);
        } else {
            self.0 = Vec::new();
        }
        Cell::from_mut(self.0.as_mut_slice()).as_slice_of_cells()
    }
}

pub(crate) struct EdgeSections<'a> {
    path: &'a EdgePath,
    decorations: &'a [Decoration],
}

impl EdgeSections<'_> {
    /// Части исходного пути с сохранением контрольных точек кривых.
    pub(crate) fn curves(&self, mut emit: impl FnMut(Curve<'_>)) {
        curve_sections(self.path, self.decorations, |_, curve| emit(curve));
    }

    /// Участки в порядке движения от начала ребра, включая скрытый путь через разрывы.
    pub(crate) fn animated(
        &self,
        options: CrossingOptions,
        zoom: f32,
        mut emit: impl FnMut(AnimationSection<'_>),
    ) {
        let mut bridges = self
            .decorations
            .iter()
            .filter(|section| section.bridge)
            .peekable();
        let mut end = 0.0_f32;
        curve_sections(self.path, self.decorations, |range, curve| {
            while let Some(bridge) = bridges.next_if(|bridge| bridge.to <= range.start) {
                if bridge.from > end {
                    emit(AnimationSection::Gap(bridge.from - end));
                }
                let points = bridge_arc(self.path, bridge.from, bridge.to, options, zoom);
                emit(AnimationSection::Bridge {
                    start: bridge.from,
                    points: &points,
                });
                end = bridge.to;
            }
            if range.start > end {
                emit(AnimationSection::Gap(range.start - end));
            }
            emit(AnimationSection::Body(curve));
            end = range.end;
        });
    }
}

#[derive(Default)]
pub(crate) struct SectionScratch(smallvec::SmallVec<[Decoration; 8]>);

// Данные ребра и настройки общие для всех его пересечений, включая проверку тесных мостиков.
struct EdgeCrossingView<'a> {
    edge: Edge<'a>,
    options: CrossingOptions,
    priority: i32,
    minimum_sine: f32,
    padding: f32,
    auto_width: OnceCell<f32>,
}

impl EdgeCrossingView<'_> {
    fn interval<G: Graph + ?Sized>(
        &self,
        crossing: &Crossing,
        view: &CrossingView<'_, G>,
    ) -> Option<Decoration> {
        let options = self.options;
        if options.mode == CrossingMode::None || crossing.sine + f32::EPSILON < self.minimum_sine {
            return None;
        }
        let width = match options.size {
            CrossingSize::Fixed(size) => size.get(),
            CrossingSize::Auto { padding } => {
                let width = self
                    .auto_width
                    .get_or_init(|| (view.width)(crossing.edge as usize).max(0.0));
                (width + (view.width)(crossing.other as usize).max(0.0) + 2.0 * padding.get())
                    .min(CrossingPoints::MAX)
            }
        };
        if width <= 0.0 {
            return None;
        }
        let half = width * 0.5 / (view.zoom * crossing.sine);
        if half + self.padding >= crossing.clearance {
            return None;
        }
        let arrow_clearance = self
            .edge
            .direction
            .arrows()
            .iter()
            .map(|&reverse| (crossing.distance - self.edge.path.arrow_distance(reverse)).abs())
            .fold(f32::INFINITY, f32::min);
        if arrow_clearance <= half + self.padding + 8.0 / view.zoom {
            return None;
        }
        Some(Decoration {
            from: crossing.distance - half,
            to: crossing.distance + half,
            bridge: options.mode == CrossingMode::Bridge && options.bridge_height.get() > 0.0,
        })
    }

    fn applies<G: Graph + ?Sized>(&self, crossing: &Crossing, view: &CrossingView<'_, G>) -> bool {
        let other = view.graph.edge(crossing.other as usize);
        let other_settings = view.settings(other.id);
        let upper = self
            .priority
            .cmp(&other_settings.priority)
            .then_with(|| match view.defaults.order {
                CrossingOrder::StableId => std::cmp::Ordering::Equal,
                CrossingOrder::HorizontalFirst => {
                    crossing.horizontal.cmp(&crossing.other_horizontal)
                }
                CrossingOrder::VerticalFirst => crossing.other_horizontal.cmp(&crossing.horizontal),
            })
            .then_with(|| other.id.cmp(&self.edge.id))
            .is_gt();
        match self.options.mode {
            CrossingMode::None => false,
            CrossingMode::Gap => !upper,
            CrossingMode::Bridge => upper,
        }
    }

    fn decoration<G: Graph + ?Sized>(
        &self,
        crossing: &Crossing,
        view: &CrossingView<'_, G>,
    ) -> Option<Decoration> {
        self.interval(crossing, view)
            .filter(|_| self.applies(crossing, view))
    }
}

pub(crate) struct CrossingView<'a, G: ?Sized> {
    pub graph: &'a G,
    pub defaults: CrossingOptions,
    pub overrides: &'a BTreeMap<EdgeId, EdgeCrossings>,
    pub zoom: f32,
    pub width: &'a dyn Fn(usize) -> f32,
    pub bridge_crowds: &'a [Cell<Option<bool>>],
}

impl<G: Graph + ?Sized> CrossingView<'_, G> {
    fn settings(&self, id: EdgeId) -> EdgeCrossings {
        self.overrides.get(&id).copied().unwrap_or_default()
    }

    pub fn options(&self, index: usize) -> CrossingOptions {
        // Без переопределений ID не нужен; этот путь выполняется для каждого видимого ребра.
        let options = if self.overrides.is_empty() {
            self.defaults
        } else {
            self.settings(self.graph.edge(index).id)
                .options
                .unwrap_or(self.defaults)
        };
        CrossingOptions {
            mode: options.effective_mode(),
            ..options
        }
    }

    fn edge(&self, index: usize) -> EdgeCrossingView<'_> {
        self.edge_view(self.graph.edge(index))
    }

    fn edge_view<'a>(&self, edge: Edge<'a>) -> EdgeCrossingView<'a> {
        let settings = self.settings(edge.id);
        let options = settings.options.unwrap_or(self.defaults);
        let options = CrossingOptions {
            mode: options.effective_mode(),
            ..options
        };
        EdgeCrossingView {
            edge,
            options,
            priority: settings.priority,
            minimum_sine: options.min_angle.degrees().to_radians().sin(),
            padding: options.clearance.get() / self.zoom,
            auto_width: OnceCell::new(),
        }
    }
}

impl CrossingCache {
    fn crossings_for(&self, index: usize) -> &[Crossing] {
        self.offsets
            .get(index..)
            .and_then(|offsets| offsets.first_chunk::<2>())
            .map_or_default(|&[start, end]| &self.crossings[start..end])
    }

    fn crossings_on_segments(&self, index: usize, segments: std::ops::Range<usize>) -> &[Crossing] {
        let crossings = self.crossings_for(index);
        let start =
            crossings.partition_point(|crossing| (crossing.segment as usize) < segments.start);
        let end = crossings[start..]
            .partition_point(|crossing| (crossing.segment as usize) < segments.end);
        &crossings[start..start + end]
    }

    /// Дуги целого ребра либо одной части пространственного индекса выбора.
    pub fn bridges<G: Graph + ?Sized>(
        &self,
        index: usize,
        chunk: Option<usize>,
        view: &CrossingView<'_, G>,
        mut emit: impl FnMut(&[Pos2]),
    ) {
        self.bridge_sections(index, chunk, view, |_, points| emit(points));
    }

    pub fn bridge_sections<G: Graph + ?Sized>(
        &self,
        index: usize,
        chunk: Option<usize>,
        view: &CrossingView<'_, G>,
        mut emit: impl FnMut(f32, &[Pos2]),
    ) {
        if self.crossings_for(index).is_empty() {
            return;
        }
        let options = view.options(index);
        if options.mode != CrossingMode::Bridge || !self.ready(view.graph) {
            return;
        }
        let edge_view = view.edge(index);
        let path = edge_view.edge.path;
        let crossings = if let Some(chunk) = chunk {
            let Some(segments) = path.spatial_chunk_segments(chunk) else {
                return;
            };
            self.crossings_on_segments(index, segments)
        } else {
            self.crossings_for(index)
        };
        for crossing in crossings {
            let Some(Decoration {
                from,
                to,
                bridge: true,
            }) = edge_view
                .decoration(crossing, view)
                .filter(|&decoration| !self.crowded(crossing, decoration, view, &edge_view))
            else {
                continue;
            };
            emit(from, &bridge_arc(path, from, to, options, view.zoom));
        }
    }

    fn decorations<G: Graph + ?Sized>(
        &self,
        index: usize,
        edge: Edge<'_>,
        view: &CrossingView<'_, G>,
        decorations: &mut SectionScratch,
    ) {
        let decorations = &mut decorations.0;
        decorations.clear();
        let crossings = self.crossings_for(index);
        if crossings.is_empty() || !self.ready(view.graph) {
            return;
        }
        let edge_view = view.edge_view(edge);
        match edge_view.options.mode {
            CrossingMode::None => return,
            CrossingMode::Gap => decorations.extend(
                crossings
                    .iter()
                    .filter_map(|crossing| edge_view.decoration(crossing, view)),
            ),
            CrossingMode::Bridge => decorations.extend(
                crossings
                    .iter()
                    .filter_map(|crossing| self.decoration(crossing, view, &edge_view)),
            ),
        }
        // Поправка на угол может менять порядок начал относительно центров пересечений.
        decorations.sort_unstable_by(|a, b| a.from.total_cmp(&b.from));
    }

    /// Оформление пересечений общее для основного штриха, halo и анимации.
    pub(crate) fn sections<'a, G: Graph + ?Sized>(
        &self,
        index: usize,
        edge: Edge<'a>,
        view: &CrossingView<'_, G>,
        scratch: &'a mut SectionScratch,
    ) -> EdgeSections<'a> {
        self.decorations(index, edge, view, scratch);
        EdgeSections {
            path: edge.path,
            decorations: &scratch.0,
        }
    }

    fn crowded<G: Graph + ?Sized>(
        &self,
        crossing: &Crossing,
        target: Decoration,
        view: &CrossingView<'_, G>,
        edge_view: &EdgeCrossingView<'_>,
    ) -> bool {
        let crossings = self.crossings_for(crossing.edge as usize);
        if crossings.len() < 2 {
            return false;
        }
        let cached = if view.bridge_crowds.is_empty() {
            None
        } else {
            self.crossings
                .element_offset(crossing)
                .and_then(|index| view.bridge_crowds.get(index))
        };
        if let Some(crowded) = cached.and_then(Cell::get) {
            return crowded;
        }
        let width = match edge_view.options.size {
            CrossingSize::Fixed(width) => width.get(),
            CrossingSize::Auto { .. } => CrossingPoints::MAX,
        };
        // Нижняя граница синуса учитывает допуск и округление в interval.
        let minimum_sine = edge_view.minimum_sine - 2.0 * f32::EPSILON;
        let half = width * 0.5 / (view.zoom * minimum_sine);
        // Порядок сегментов и долей совпадает с порядком расстояний вдоль ребра.
        let middle = crossings.partition_point(|other| other.distance < crossing.distance);
        let (before, after) = crossings.split_at(middle);
        let overlaps = |other: &Crossing| {
            !std::ptr::eq(other, crossing)
                && edge_view.interval(other, view).is_some_and(|next| {
                    next.from <= target.to
                        && next.to >= target.from
                        && edge_view.applies(other, view)
                })
        };
        let crowded = before
            .iter()
            .rev()
            .take_while(|other| other.distance + half >= target.from)
            .any(overlaps)
            || after
                .iter()
                .take_while(|other| other.distance - half <= target.to)
                .any(overlaps);
        if let Some(cached) = cached {
            cached.set(Some(crowded));
        }
        crowded
    }

    fn decoration<G: Graph + ?Sized>(
        &self,
        crossing: &Crossing,
        view: &CrossingView<'_, G>,
        edge_view: &EdgeCrossingView<'_>,
    ) -> Option<Decoration> {
        let decoration = edge_view.interval(crossing, view)?;
        if edge_view.applies(crossing, view) {
            return (!decoration.bridge || !self.crowded(crossing, decoration, view, edge_view))
                .then_some(decoration);
        }
        if !decoration.bridge || view.options(crossing.other as usize).mode != CrossingMode::Bridge
        {
            return None;
        }
        let opposite = self.crossings_for(crossing.other as usize);
        let start = opposite.partition_point(|other| {
            other.segment < crossing.other_segment
                || (other.segment == crossing.other_segment
                    && other.fraction < crossing.other_fraction)
        });
        let upper = opposite[start..]
            .iter()
            .take_while(|other| {
                other.segment == crossing.other_segment && other.fraction == crossing.other_fraction
            })
            .find(|other| other.other == crossing.edge)?;
        let upper_view = view.edge(crossing.other as usize);
        let upper_decoration = upper_view.decoration(upper, view)?;
        (upper_decoration.bridge && self.crowded(upper, upper_decoration, view, &upper_view))
            .then_some(Decoration {
                bridge: false,
                ..decoration
            })
    }

    #[cfg(test)]
    pub fn pieces<G: Graph + ?Sized>(
        &self,
        index: usize,
        view: &CrossingView<'_, G>,
        mut emit: impl FnMut(&[Pos2]),
    ) {
        let edge = view.graph.edge(index);
        let mut scratch = SectionScratch::default();
        self.decorations(index, edge, view, &mut scratch);
        if scratch.0.is_empty() {
            emit(edge.path.points());
        } else {
            polyline_sections(edge.path.points(), &scratch.0, |_, points| emit(points));
        }
    }
}

fn curve_sections(
    path: &EdgePath,
    decorations: &[Decoration],
    mut emit: impl FnMut(Range<f32>, Curve<'_>),
) {
    if decorations.is_empty() {
        emit(0.0..path.length(), path.curve());
        return;
    }
    if let Curve::Polyline(points) = path.curve() {
        polyline_sections(points, decorations, |range, points| {
            emit(range, Curve::Polyline(points));
        });
        return;
    }
    let section = super::curves::section_sampler(path);
    let mut from = 0.0_f32;
    for decoration in decorations {
        if decoration.from > from {
            emit(from..decoration.from, section(from, decoration.from));
        }
        from = from.max(decoration.to);
    }
    if from < path.length() {
        emit(from..path.length(), section(from, path.length()));
    }
}

/// Рабочий буфер живёт только во время вызова `emit`.
fn polyline_sections(
    points: &[Pos2],
    decorations: &[Decoration],
    mut emit: impl FnMut(Range<f32>, &[Pos2]),
) {
    let mut decorations = decorations.iter().peekable();
    let mut piece = smallvec::SmallVec::<[Pos2; 8]>::new();
    piece.push(points[0]);
    let mut distance = 0.0;
    let mut gap_end = 0.0_f32;
    for &[a, b] in points.array_windows() {
        let length = a.distance(b);
        if length == 0.0 {
            continue;
        }
        let end = distance + length;
        while let Some(&Decoration { from, to, .. }) =
            decorations.next_if(|decoration| decoration.from <= end)
        {
            if from > gap_end {
                if piece.is_empty() {
                    piece.push(a.lerp(b, ((gap_end - distance) / length).max(0.0)));
                }
                piece.push(a.lerp(b, (from - distance) / length));
                emit(gap_end..from, &piece);
                piece.clear();
            }
            gap_end = gap_end.max(to);
        }
        if gap_end < end {
            if piece.is_empty() {
                piece.push(a.lerp(b, ((gap_end - distance) / length).max(0.0)));
            }
            piece.push(b);
        }
        distance = end;
    }
    if piece.len() >= 2 {
        emit(gap_end..distance, &piece);
    }
}

fn bridge_arc(
    path: &EdgePath,
    from: f32,
    to: f32,
    options: CrossingOptions,
    zoom: f32,
) -> [Pos2; 25] {
    let a = path.at_distance(from).expect("Crossing distance is finite");
    let b = path.at_distance(to).expect("Crossing distance is finite");
    let height = options.bridge_height.get() / zoom;
    if matches!(path.curve(), Curve::Polyline(_)) {
        bridge_points(a.position, b.position, height, options.bridge_side)
    } else {
        let handle = a.position.distance(b.position) * 0.25;
        bridge_with_handles(
            a.position,
            b.position,
            [a.tangent * handle, b.tangent * handle],
            height,
            options.bridge_side,
        )
    }
}

/// Две кубические кривые; дискретизация общая для рисования и выбора.
pub(super) fn bridge_points(a: Pos2, b: Pos2, height: f32, side: BridgeSide) -> [Pos2; 25] {
    bridge_with_handles(a, b, [(b - a) * 0.25; 2], height, side)
}

fn bridge_with_handles(
    a: Pos2,
    b: Pos2,
    handles: [Vec2; 2],
    height: f32,
    side: BridgeSide,
) -> [Pos2; 25] {
    // Локальная интерполяция позволяет векторизовать отсчёты, сохраняя порядок округлений egui::lerp.
    #[inline]
    fn lerp(a: Pos2, b: Pos2, t: f32) -> Pos2 {
        Pos2 {
            x: egui::lerp(a.x..=b.x, t),
            y: egui::lerp(a.y..=b.y, t),
        }
    }

    let delta = b - a;
    let mut normal = delta.normalized().rot90();
    match side {
        BridgeSide::Left => {}
        BridgeSide::Right => normal = -normal,
        BridgeSide::Auto => {
            if (delta.x.abs() >= delta.y.abs() && normal.y > 0.0)
                || (delta.x.abs() < delta.y.abs() && normal.x < 0.0)
            {
                normal = -normal;
            }
        }
    }
    let top = lerp(a, b, 0.5) + normal * height;
    let handle = delta * 0.25;
    let curves = [
        [a, a + handles[0], top - handle, top],
        [top, top + handle, b - handles[1], b],
    ];
    let mut points = [Pos2::ZERO; 25];
    let (first_half, second_half) = points.split_at_mut(13);
    // Вершина входит только в первую половину; внутри цикла кривая уже выбрана.
    for (half, curve, offset) in [(first_half, curves[0], 0), (second_half, curves[1], 1)] {
        for (index, point) in half.iter_mut().enumerate() {
            let t = (index + offset) as f32 / 12.0;
            let [a, b, c, d] = curve;
            let middle = lerp(b, c, t);
            let first = lerp(lerp(a, b, t), middle, t);
            let second = lerp(middle, lerp(c, d, t), t);
            *point = lerp(first, second, t);
        }
    }
    points
}
#[cfg(test)]
#[path = "tests/render.rs"]
mod tests;
