mod canvas;
mod curves;
mod geometry;
mod options;
mod render;

use std::cmp::Ordering;

use egui::Rect;

use crate::{Graph, GraphId, GraphRevision, geometry::EdgePath, spatial::SpatialCache};

#[cfg(test)]
use render::bridge_points;

use geometry::section_clearance;
#[cfg(test)]
use geometry::{Intersection, intersection};

pub use options::*;
pub(crate) use render::{
    AnimationSection, BridgeScratch, CrossingView, EdgeSections, SectionScratch,
};

#[derive(Clone, Copy, Debug)]
struct Crossing {
    // SpatialCache ограничивает плотные индексы рёбер и сегментов диапазоном u32.
    edge: u32,
    other: u32,
    segment: u32,
    fraction: f32,
    sine: f32,
    horizontal: bool,
    other_horizontal: bool,
    other_segment: u32,
    other_fraction: f32,
    clearance: f32,
    distance: f32,
}

impl Crossing {
    fn compare(&self, other: &Self) -> Ordering {
        (self.edge, self.segment)
            .cmp(&(other.edge, other.segment))
            .then_with(|| self.fraction.total_cmp(&other.fraction))
            .then_with(|| self.other.cmp(&other.other))
    }
}

#[derive(Default)]
pub(super) struct CrossingCache {
    key: Option<(GraphId, GraphRevision)>,
    crossings: Vec<Crossing>,
    // Диапазоны по плотному индексу ребра: usize × (N + 1); ёмкость переиспользуется при перестройке.
    offsets: Vec<usize>,
    dirty: Vec<usize>,
    merge_scratch: Vec<Crossing>,
    pub full_rebuilds: u64,
    pub scanned_edges: u64,
}

impl CrossingCache {
    pub fn len(&self) -> usize {
        self.crossings.len()
    }

    pub fn storage_bytes(&self) -> usize {
        (self.crossings.capacity() + self.merge_scratch.capacity()) * size_of::<Crossing>()
            + (self.offsets.capacity() + self.dirty.capacity()) * size_of::<usize>()
    }

    pub fn prepare(&mut self, graph: &(impl Graph + ?Sized), spatial: &SpatialCache) {
        if self.ready(graph) {
            return;
        }
        self.dirty.clear();
        let local = self.key.is_some_and(|(id, previous)| {
            if id != graph.id() || previous.topology() != graph.revision().topology() {
                return false;
            }
            if let Some(edges) = spatial.changed_edges_since(previous, graph) {
                self.dirty.extend_from_slice(edges);
                return true;
            }
            let mut valid = true;
            let coverage = graph.geometry_changes(previous, &mut |element| {
                if let crate::Selection::Edge(index) = element {
                    if index < graph.edge_count() {
                        self.dirty.push(index);
                    } else {
                        valid = false;
                    }
                }
            });
            self.dirty.sort_unstable();
            self.dirty.dedup();
            valid && coverage == crate::ChangeCoverage::Complete
        });
        if local && self.dirty.is_empty() {
            self.key = Some((graph.id(), graph.revision()));
            return;
        }
        // При движении всего графа нечего сохранять; полный проход также исключает поиск в dirty для каждой пары.
        if local && self.dirty.len() < graph.edge_count() {
            self.crossings.retain(|crossing| {
                self.dirty.binary_search(&(crossing.edge as usize)).is_err()
                    && self
                        .dirty
                        .binary_search(&(crossing.other as usize))
                        .is_err()
            });
            let unchanged = self.crossings.len();
            for position in 0..self.dirty.len() {
                self.scan(graph, spatial, self.dirty[position], true);
            }
            self.merge_updated(unchanged);
        } else {
            if !local {
                self.full_rebuilds += 1;
            }
            self.crossings.clear();
            self.merge_scratch = Vec::new();
            let eligible = (0..graph.edge_count())
                .filter(|&index| !graph.edge(index).is_loop)
                .count();
            // В разреженном графе общий BVH содержит слишком много посторонних пар узлов и групп.
            let unrelated =
                graph.node_count() + graph.group_count() + graph.edge_count() - eligible;
            if eligible < 2 {
                self.scanned_edges += eligible as u64;
            } else if eligible < unrelated {
                for index in 0..graph.edge_count() {
                    self.scan(graph, spatial, index, false);
                }
            } else {
                self.scanned_edges += eligible as u64;
                spatial.edge_segment_pairs(|first, second| self.scan_pair(graph, first, second));
            }
            self.crossings.sort_unstable_by(Crossing::compare);
        }
        self.crossings.dedup_by(|a, b| {
            a.edge == b.edge
                && a.other == b.other
                && a.segment == b.segment
                && a.fraction == b.fraction
        });
        if !local && self.crossings.len() < self.crossings.capacity() / 4 {
            self.crossings.shrink_to_fit();
        }
        self.offsets.clear();
        if !self.crossings.is_empty() {
            self.offsets.resize(graph.edge_count() + 1, 0);
            for crossing in &self.crossings {
                self.offsets[crossing.edge as usize + 1] += 1;
            }
            let mut total = 0;
            for offset in &mut self.offsets {
                total += *offset;
                *offset = total;
            }
        }
        if !local {
            if self.offsets.len() < self.offsets.capacity() / 4 {
                self.offsets.shrink_to_fit();
            }
            self.dirty = Vec::new();
        }
        self.key = Some((graph.id(), graph.revision()));
    }

    fn merge_updated(&mut self, mut unchanged: usize) {
        let updated = &mut self.crossings[unchanged..];
        updated.sort_unstable_by(Crossing::compare);
        self.merge_scratch.clear();
        if unchanged == 0 || updated.is_empty() {
            return;
        }
        self.merge_scratch.extend_from_slice(updated);
        let mut pending = self.merge_scratch.len();
        // Сохранённая часть уже отсортирована. Слияние с конца не затирает ещё не прочитанные записи; буфер нужен только изменённым пересечениям.
        while unchanged > 0 && pending > 0 {
            let next = if self.crossings[unchanged - 1]
                .compare(&self.merge_scratch[pending - 1])
                .is_gt()
            {
                unchanged -= 1;
                self.crossings[unchanged]
            } else {
                pending -= 1;
                self.merge_scratch[pending]
            };
            self.crossings[unchanged + pending] = next;
        }
        self.crossings[..pending].copy_from_slice(&self.merge_scratch[..pending]);
        self.merge_scratch.clear();
    }

    fn scan(
        &mut self,
        graph: &(impl Graph + ?Sized),
        spatial: &SpatialCache,
        index: usize,
        local: bool,
    ) {
        let edge = graph.edge(index);
        if edge.is_loop {
            return;
        }
        self.scanned_edges += 1;
        for (chunk, bounds) in edge.path.spatial_chunks().enumerate() {
            spatial.edge_segments(bounds, |other, other_chunk| {
                if index > other && (!local || self.dirty.binary_search(&other).is_ok()) {
                    return;
                }
                self.scan_pair(graph, (index, chunk), (other, other_chunk));
            });
        }
    }

    fn scan_pair(
        &mut self,
        graph: &(impl Graph + ?Sized),
        (index, chunk): (usize, usize),
        (other, other_chunk): (usize, usize),
    ) {
        if index == other {
            return;
        }
        let edge = graph.edge(index);
        let other_edge = graph.edge(other);
        if edge.is_loop || other_edge.is_loop {
            return;
        }
        let (Some(segments), Some(other_segments)) = (
            edge.path.spatial_chunk_segments(chunk),
            other_edge.path.spatial_chunk_segments(other_chunk),
        ) else {
            return;
        };
        if segments.len() == 1 && other_segments.len() == 1 {
            self.scan_segments(
                (index, segments.start),
                edge.path,
                (other, other_segments.start),
                other_edge.path,
            );
            return;
        }
        let points = &edge.path.points()[segments.start..=segments.end];
        let other_points = &other_edge.path.points()[other_segments.start..=other_segments.end];
        let other_bounds: smallvec::SmallVec<[_; 24]> = other_points
            .array_windows()
            .map(|&[a, b]| Rect::from_two_pos(a, b))
            .collect();
        // Границы хорд отсекают лишние пары внутри перекрывающихся блоков.
        for (segment, &[a, b]) in segments.zip(points.array_windows()) {
            let bounds = Rect::from_two_pos(a, b);
            for (other_segment, &other_bounds) in other_segments.clone().zip(&other_bounds) {
                if !bounds.intersects(other_bounds) {
                    continue;
                }
                self.scan_segments(
                    (index, segment),
                    edge.path,
                    (other, other_segment),
                    other_edge.path,
                );
            }
        }
    }

    fn scan_segments(
        &mut self,
        (index, segment): (usize, usize),
        path: &EdgePath,
        (other_index, other_segment): (usize, usize),
        other_path: &EdgePath,
    ) {
        let Some(curves::PathIntersection {
            first,
            second,
            sine,
        }) = curves::refined_intersection(path, segment, other_path, other_segment)
        else {
            return;
        };
        let clearance = section_clearance(path, first.segment, first.fraction).min(
            section_clearance(other_path, second.segment, second.fraction),
        );
        let horizontal = curves::horizontal(path, first);
        let other_horizontal = curves::horizontal(other_path, second);
        self.crossings.extend([
            Crossing {
                edge: index as u32,
                other: other_index as u32,
                other_segment: second.segment as u32,
                other_fraction: second.fraction,
                segment: first.segment as u32,
                fraction: first.fraction,
                sine,
                clearance,
                horizontal,
                other_horizontal,
                distance: first.distance(path),
            },
            Crossing {
                edge: other_index as u32,
                other: index as u32,
                other_segment: first.segment as u32,
                other_fraction: first.fraction,
                segment: second.segment as u32,
                fraction: second.fraction,
                sine,
                clearance,
                horizontal: other_horizontal,
                other_horizontal: horizontal,
                distance: second.distance(other_path),
            },
        ]);
    }

    pub(super) fn ready(&self, graph: &(impl Graph + ?Sized)) -> bool {
        self.key.is_some_and(|(id, revision)| {
            id == graph.id() && revision.same_geometry(graph.revision())
        })
    }
}

#[cfg(test)]
mod tests;
