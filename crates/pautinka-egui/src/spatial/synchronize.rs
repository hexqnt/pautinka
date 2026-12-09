use pautinka_core::{SpatialError, SpatialUpdateMode};
use smallvec::SmallVec;

use crate::{ChangeCoverage, Graph, Selection};

use super::{Indexed, SpatialCache, edge_margin, group_margin, node_bounds, slot_heap_bytes};

impl SpatialCache {
    pub fn synchronize(&mut self, graph: &(impl Graph + ?Sized)) -> Result<(), SpatialError> {
        if self.ready(graph) {
            return Ok(());
        }
        let result = self.update(graph);
        if result.is_err() {
            self.invalidate();
        }
        result
    }

    fn update(&mut self, graph: &(impl Graph + ?Sized)) -> Result<(), SpatialError> {
        let current = graph.revision();
        let Some((id, previous)) = self.key else {
            return self.rebuild(graph);
        };
        if id != graph.id()
            || previous.topology() != current.topology()
            || self.groups.stamps.len() != graph.group_count()
            || self.nodes.stamps.len() != graph.node_count()
            || self.edge_slots.len() != graph.edge_count()
        {
            return self.rebuild(graph);
        }
        if previous.same_geometry(current) {
            self.key = Some((id, current));
            return Ok(());
        }
        self.groups.dirty.clear();
        self.nodes.dirty.clear();
        self.edges.dirty.clear();
        self.advance_stamp();
        let mut invalid = false;
        let coverage = graph.geometry_changes(previous, &mut |element| {
            let (candidates, index) = match element {
                Selection::Group(index) => (&mut self.groups, index),
                Selection::Node(index) => (&mut self.nodes, index),
                Selection::Edge(index) => (&mut self.edges, index),
            };
            invalid |= !candidates.mark_dirty(index, self.stamp);
        });
        if coverage == ChangeCoverage::Unavailable || invalid {
            return self.rebuild(graph);
        }
        for candidates in [&mut self.nodes, &mut self.groups, &mut self.edges] {
            candidates.dirty.sort_unstable();
        }
        let dirty_entries = self.nodes.dirty.len()
            + self.groups.dirty.len()
            + self
                .edges
                .dirty
                .iter()
                .map(|&edge| self.edge_slots[edge].len())
                .sum::<usize>();
        // От четверти записей линейный обход дешевле повторного подъёма по общим предкам.
        let mode = if dirty_entries > 0 && dirty_entries >= self.index.len().div_ceil(4) {
            SpatialUpdateMode::Refit
        } else {
            SpatialUpdateMode::Incremental
        };
        let mut updates = self.index.updates(mode);
        for &index in &self.groups.dirty {
            self.max_screen_margin = self.max_screen_margin.max(group_margin(graph, index)?);
            updates.update(
                updates
                    .handle(graph.node_count() + index)
                    .expect("Indexed group exists"),
                graph.group(index).frame.bounds(),
            )?;
            self.updated_entries += 1;
        }
        for &index in &self.nodes.dirty {
            let (bounds, margin) = node_bounds(graph, index)?;
            self.max_screen_margin = self.max_screen_margin.max(margin);
            updates.update(updates.handle(index).expect("Indexed node exists"), bounds)?;
            self.updated_entries += 1;
        }
        for &edge in &self.edges.dirty {
            self.max_screen_margin = self.max_screen_margin.max(edge_margin(graph, edge)?);
            let path = graph.edge(edge).path;
            let slots = &mut self.edge_slots[edge];
            let previous_heap = slot_heap_bytes(slots);
            let count = path.spatial_chunks().len();
            for &slot in slots.get(count..).unwrap_or_default() {
                updates.remove(
                    updates
                        .handle(slot as usize)
                        .expect("Indexed route part exists"),
                )?;
                self.updated_entries += 1;
            }
            slots.truncate(count);
            for (chunk, bounds) in path.spatial_chunks().enumerate() {
                if let Some(&slot) = slots.get(chunk) {
                    updates.update(
                        updates
                            .handle(slot as usize)
                            .expect("Indexed route part exists"),
                        bounds,
                    )?;
                } else {
                    slots.push(
                        updates
                            .insert(
                                Indexed::Edge {
                                    edge: edge as u32,
                                    chunk: chunk as u32,
                                },
                                bounds,
                            )?
                            .slot(),
                    );
                }
                self.updated_entries += 1;
            }
            self.slot_heap_bytes = self.slot_heap_bytes - previous_heap + slot_heap_bytes(slots);
        }
        drop(updates);
        if mode == SpatialUpdateMode::Refit {
            self.spatial_refits += 1;
        }
        self.key = Some((id, current));
        self.updated_from = Some(previous);
        self.visible_key = None;
        Ok(())
    }

    fn rebuild(&mut self, graph: &(impl Graph + ?Sized)) -> Result<(), SpatialError> {
        let mut count = graph
            .node_count()
            .checked_add(graph.group_count())
            .ok_or(SpatialError::TooManyEntries)?;
        for index in 0..graph.edge_count() {
            count = count
                .checked_add(graph.edge(index).path.spatial_chunks().len())
                .ok_or(SpatialError::TooManyEntries)?;
        }
        if count > u32::MAX as usize / 2 {
            return Err(SpatialError::TooManyEntries);
        }
        if count < self.index.len() / 4 {
            // После сильного уменьшения графа прежние ёмкости больше не оправданы; счётчики сохраняются.
            *self = Self {
                rebuilds: self.rebuilds,
                updated_entries: self.updated_entries,
                spatial_refits: self.spatial_refits,
                ..Self::default()
            };
        }
        let mut entries = Vec::with_capacity(count);
        self.max_screen_margin = 32.0;
        for index in 0..graph.node_count() {
            let (bounds, margin) = node_bounds(graph, index)?;
            self.max_screen_margin = self.max_screen_margin.max(margin);
            entries.push((Indexed::Node(index as u32), bounds));
        }
        for index in 0..graph.group_count() {
            self.max_screen_margin = self.max_screen_margin.max(group_margin(graph, index)?);
            entries.push((
                Indexed::Group(index as u32),
                graph.group(index).frame.bounds(),
            ));
        }
        self.edge_slots
            .resize_with(graph.edge_count(), SmallVec::new);
        for (index, slots) in self.edge_slots.iter_mut().enumerate() {
            // Длинные маршруты переиспользуют heap-буферы и при полной перестройке.
            slots.clear();
            self.max_screen_margin = self.max_screen_margin.max(edge_margin(graph, index)?);
            for (chunk, bounds) in graph.edge(index).path.spatial_chunks().enumerate() {
                slots.push(entries.len() as u32);
                entries.push((
                    Indexed::Edge {
                        edge: index as u32,
                        chunk: chunk as u32,
                    },
                    bounds,
                ));
            }
        }
        self.index.rebuild(entries)?;
        self.slot_heap_bytes = self.edge_slots.iter().map(slot_heap_bytes).sum();
        self.nodes.rebuild(graph.node_count());
        self.groups.rebuild(graph.group_count());
        self.edges.rebuild(graph.edge_count());
        self.stamp = 0;
        self.updated_from = None;
        self.key = Some((graph.id(), graph.revision()));
        self.visible_key = None;
        self.rebuilds += 1;
        Ok(())
    }
}
