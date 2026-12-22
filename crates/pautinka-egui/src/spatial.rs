use egui::{Rect, Vec2};
use pautinka_core::{SpatialError, SpatialIndex};
use smallvec::SmallVec;

use crate::hit::NearestEdge;
use crate::{Canvas, Graph, GraphId, GraphRevision, Selection};

pub use prepared::PreparedGraph;

mod prepared;
mod synchronize;

#[derive(Clone, Copy)]
enum Indexed {
    Node(u32),
    Group(u32),
    Edge { edge: u32, chunk: u32 },
}

#[derive(Clone, Copy, PartialEq)]
struct VisibleKey {
    bounds: Rect,
    revision: GraphRevision,
    loops: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CanvasStats {
    pub snap_rebuilds: u64,
    pub spatial_entries: usize,
    pub spatial_bytes: usize,
    pub spatial_cache_bytes: usize,
    pub node_candidates: usize,
    pub group_candidates: usize,
    pub edge_candidates: usize,
    pub rebuilds: u64,
    pub updated_entries: u64,
    /// Число завершённых массовых обновлений с общим пересчётом границ BVH.
    pub spatial_refits: u64,
    pub crossing_rebuilds: u64,
    pub crossing_scanned_edges: u64,
    pub crossing_entries: usize,
    /// Ёмкость кэша пересечений и его рабочих буферов, без пространственного индекса.
    pub crossing_bytes: usize,
}

#[derive(Default)]
pub(super) struct Candidates {
    pub visible: Vec<usize>,
    dirty: Vec<usize>,
    stamps: Vec<u64>,
}

impl Candidates {
    fn storage_bytes(&self) -> usize {
        (self.visible.capacity() + self.dirty.capacity()) * size_of::<usize>()
            + self.stamps.capacity() * size_of::<u64>()
    }

    fn rebuild(&mut self, count: usize) {
        self.stamps.clear();
        self.stamps.resize(count, 0);
        self.visible.clear();
        self.visible.reserve(count);
        self.dirty.clear();
    }

    fn mark_dirty(&mut self, index: usize, stamp: u64) -> bool {
        let Some(mark) = self.stamps.get_mut(index) else {
            return false;
        };
        if *mark != stamp {
            *mark = stamp;
            self.dirty.push(index);
        }
        true
    }
}

#[derive(Default)]
pub(super) struct SpatialCache {
    key: Option<(GraphId, GraphRevision)>,
    index: SpatialIndex<Indexed>,
    edge_slots: Vec<SmallVec<[u32; 8]>>,
    pub nodes: Candidates,
    pub groups: Candidates,
    pub edges: Candidates,
    updated_from: Option<GraphRevision>,
    stamp: u64,
    max_screen_margin: f32,
    visible_key: Option<VisibleKey>,
    rebuilds: u64,
    updated_entries: u64,
    spatial_refits: u64,
    slot_heap_bytes: usize,
}

impl SpatialCache {
    pub fn is_visible_candidate(&self, selection: Selection) -> bool {
        let (candidates, index) = match selection {
            Selection::Node(index) => (&self.nodes.visible, index),
            Selection::Edge(index) => (&self.edges.visible, index),
            Selection::Group(index) => (&self.groups.visible, index),
        };
        candidates.binary_search(&index).is_ok()
    }

    pub fn bounds(&self) -> Rect {
        self.index.total_bounds().unwrap_or(Rect::NOTHING)
    }
    pub fn invalidate(&mut self) {
        self.key = None;
        self.updated_from = None;
        self.visible_key = None;
    }
    /// Локальное обновление уже собрало полный отсортированный набор; пропущенные версии требуют журнала.
    pub(super) fn changed_edges_since(
        &self,
        since: GraphRevision,
        graph: &(impl Graph + ?Sized),
    ) -> Option<&[usize]> {
        (self.ready(graph)
            && self
                .updated_from
                .is_some_and(|from| from.same_geometry(since)))
        .then_some(&self.edges.dirty)
    }
    pub(super) fn edge_segments(&self, bounds: Rect, mut visit: impl FnMut(usize, usize)) {
        self.index.query(bounds, |entry| {
            if let Indexed::Edge { edge, chunk } = entry {
                visit(edge as usize, chunk as usize);
            }
        });
    }

    pub(super) fn edge_segment_pairs(&self, mut visit: impl FnMut((usize, usize), (usize, usize))) {
        self.index.query_pairs(|first, second| {
            if let (
                Indexed::Edge { edge, chunk },
                Indexed::Edge {
                    edge: other,
                    chunk: other_chunk,
                },
            ) = (first, second)
            {
                visit(
                    (edge as usize, chunk as usize),
                    (other as usize, other_chunk as usize),
                );
            }
        });
    }

    pub(super) fn bridge_candidates(
        &self,
        point: crate::HitPoint,
        zoom: f32,
        height: f32,
        visit: impl FnMut(usize, usize),
    ) {
        let radius = (self.max_screen_margin + height) / zoom + point.rounding_error();
        self.edge_segments(
            Rect::from_center_size(point.rounded(), Vec2::splat(radius * 2.0)),
            visit,
        );
    }

    pub fn stats(&self) -> CanvasStats {
        CanvasStats {
            spatial_entries: self.index.len(),
            spatial_bytes: self.index.storage_bytes(),
            spatial_cache_bytes: self.index.storage_bytes()
                + self.edge_slots.capacity() * size_of::<SmallVec<[u32; 8]>>()
                + self.slot_heap_bytes
                + self.nodes.storage_bytes()
                + self.groups.storage_bytes()
                + self.edges.storage_bytes(),
            node_candidates: self.nodes.visible.len(),
            group_candidates: self.groups.visible.len(),
            edge_candidates: self.edges.visible.len(),
            rebuilds: self.rebuilds,
            updated_entries: self.updated_entries,
            spatial_refits: self.spatial_refits,
            crossing_rebuilds: 0,
            crossing_scanned_edges: 0,
            crossing_entries: 0,
            crossing_bytes: 0,
            snap_rebuilds: 0,
        }
    }

    pub fn ready(&self, graph: &(impl Graph + ?Sized)) -> bool {
        self.key == Some((graph.id(), graph.revision()))
            && self.groups.stamps.len() == graph.group_count()
            && self.nodes.stamps.len() == graph.node_count()
            && self.edge_slots.len() == graph.edge_count()
    }

    pub fn visible(&mut self, graph: &(impl Graph + ?Sized), bounds: Rect, zoom: f32, loops: bool) {
        let bounds = bounds.expand(self.max_screen_margin / zoom);
        let all = self
            .index
            .total_bounds()
            .filter(|&scene| bounds.is_finite() && bounds.contains_rect(scene));
        let key = VisibleKey {
            bounds: all.unwrap_or(bounds),
            revision: graph.revision(),
            loops,
        };
        if self.visible_key.is_some_and(|previous| {
            previous.bounds == key.bounds
                && previous.loops == key.loops
                && previous.revision.same_geometry(key.revision)
        }) {
            self.visible_key = Some(key);
            return;
        }
        self.groups.visible.clear();
        self.nodes.visible.clear();
        self.edges.visible.clear();
        if all.is_some() {
            // Если виден весь граф, индексы уже упорядочены и не требуют обхода BVH.
            self.groups.visible.extend(0..graph.group_count());
            self.nodes.visible.extend(0..graph.node_count());
            self.edges.visible.extend(
                (0..graph.edge_count()).filter(|&index| loops || !graph.edge(index).is_loop),
            );
            self.visible_key = Some(key);
            return;
        }
        self.advance_stamp();
        self.index.query(bounds, |entry| match entry {
            Indexed::Group(index) => self.groups.visible.push(index as usize),
            Indexed::Node(index) => self.nodes.visible.push(index as usize),
            Indexed::Edge { edge, .. } => {
                let index = edge as usize;
                if self.edges.stamps[index] != self.stamp {
                    self.edges.stamps[index] = self.stamp;
                    if loops || !graph.edge(index).is_loop {
                        self.edges.visible.push(index);
                    }
                }
            }
        });
        self.groups.visible.sort_unstable();
        self.nodes.visible.sort_unstable();
        self.edges.visible.sort_unstable();
        self.visible_key = Some(key);
    }

    fn advance_stamp(&mut self) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.edges.stamps.fill(0);
            self.nodes.stamps.fill(0);
            self.groups.stamps.fill(0);
            self.stamp = 1;
        }
    }

    pub fn pick(
        &self,
        point: crate::HitPoint,
        zoom: f32,
        loops: bool,
        graph: &(impl Graph + ?Sized),
    ) -> Option<Selection> {
        let mut node_hit = None;
        let mut group_hit = None;
        let mut edge_hit = NearestEdge::default();
        self.index.query(
            Rect::from_center_size(
                point.rounded(),
                Vec2::splat(2.0 * (self.max_screen_margin / zoom + point.rounding_error())),
            ),
            |entry| match entry {
                Indexed::Group(index) => {
                    let index = index as usize;
                    if graph.group(index).hit_test(point, zoom) {
                        group_hit =
                            Some(group_hit.map_or(index, |previous: usize| previous.max(index)));
                    }
                }
                Indexed::Node(index) => {
                    let index = index as usize;
                    if graph.node_hit_test(index, point, zoom) {
                        node_hit =
                            Some(node_hit.map_or(index, |previous: usize| previous.max(index)));
                    }
                }
                Indexed::Edge { edge, chunk } if node_hit.is_none() => {
                    let index = edge as usize;
                    let radius = graph.edge_pick_radius(index) / zoom;
                    let edge = graph.edge(index);
                    if !loops && edge.is_loop {
                        return;
                    }
                    let Some(distance) =
                        edge.path
                            .chunk_hit_distance_sq_precise(chunk as usize, point, radius)
                    else {
                        return;
                    };
                    edge_hit.consider(index, edge.id, distance);
                }
                Indexed::Edge { .. } => {}
            },
        );
        node_hit
            .map(Selection::Node)
            .or_else(|| edge_hit.selection())
            .or_else(|| group_hit.map(Selection::Group))
    }
}

impl Canvas {
    pub fn stats(&self) -> CanvasStats {
        CanvasStats {
            snap_rebuilds: self.snapping.rebuilds,
            crossing_rebuilds: self.crossings.full_rebuilds,
            crossing_scanned_edges: self.crossings.scanned_edges,
            crossing_entries: self.crossings.len(),
            crossing_bytes: self.crossings.storage_bytes(),
            ..self.spatial.stats()
        }
    }
}
fn slot_heap_bytes(slots: &SmallVec<[u32; 8]>) -> usize {
    if slots.spilled() {
        slots.capacity() * size_of::<u32>()
    } else {
        0
    }
}

fn edge_margin(graph: &(impl Graph + ?Sized), index: usize) -> Result<f32, SpatialError> {
    let radius = graph.edge_pick_radius(index);
    if !radius.is_finite() || radius < 0.0 {
        return Err(SpatialError::InvalidBounds);
    }
    let margin = graph.edge_screen_margin(index);
    if !margin.is_finite() || margin < 0.0 {
        return Err(SpatialError::InvalidBounds);
    }
    Ok(margin.max(radius))
}

fn group_margin(graph: &(impl Graph + ?Sized), index: usize) -> Result<f32, SpatialError> {
    let margin = graph.group_screen_margin(index);
    if !margin.is_finite() || margin < 0.0 {
        return Err(SpatialError::InvalidBounds);
    }
    Ok(margin.max(crate::groups::PICK_MARGIN))
}

fn node_bounds(graph: &(impl Graph + ?Sized), index: usize) -> Result<(Rect, f32), SpatialError> {
    let node = graph.node(index);
    let geometry = graph.node_geometry(index);
    let margin = graph
        .node_screen_margin(index)
        .max(geometry.screen_margin() + 32.0);
    if !margin.is_finite() || margin < 0.0 {
        return Err(SpatialError::InvalidBounds);
    }
    Ok((geometry.world_bounds(node.position), margin))
}

#[cfg(test)]
mod tests;
