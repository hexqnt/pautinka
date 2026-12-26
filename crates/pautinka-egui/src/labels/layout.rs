use std::cmp::Reverse;

use egui::{Rect, Vec2};
use rustc_hash::FxHashMap;

use crate::NodeId;

use super::{
    LabelGap, LabelLayoutOptions, LabelPlacement, LabelPosition, NodeLabelOptions, PlacedNodeLabel,
    grid::{EdgeObstacle, Grid, area},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Request {
    pub id: NodeId,
    pub index: usize,
    pub node: Rect,
    pub size: TextSize,
    pub options: NodeLabelOptions,
    pub forced: bool,
    pub importance: u8,
}

impl Request {
    fn rect(&self, position: LabelPosition, size: Vec2, options: &LabelLayoutOptions) -> Rect {
        let gap = self.options.gap.map_or(options.gap, LabelGap::points);
        position.rect(self.node, size, gap)
    }
}

#[derive(Clone, Copy)]
struct Previous {
    position: LabelPosition,
    epoch: u64,
}

#[derive(Clone, Copy)]
struct Candidate {
    position: LabelPosition,
    rect: Rect,
    collision: f64,
    cost: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TextSize {
    Pending,
    Invalid,
    Measured(Vec2),
}

#[derive(Default)]
pub(super) struct Layout {
    pub requests: Vec<Request>,
    pub nodes: Vec<Rect>,
    pub edges: Vec<EdgeObstacle>,
    pub edge_labels: Vec<Rect>,
    pub placed: Vec<PlacedNodeLabel>,
    previous_requests: Vec<Request>,
    previous_nodes: Vec<Rect>,
    previous_edge_labels: Vec<Rect>,
    previous_options: Option<LabelLayoutOptions>,
    viewport: Option<Rect>,
    order: Vec<usize>,
    history: FxHashMap<NodeId, Previous>,
    grid: Grid,
    epoch: u64,
    pub solves: u64,
}

impl Layout {
    pub fn begin_frame(&mut self) {
        self.requests.clear();
        self.nodes.clear();
        self.edges.clear();
        self.edge_labels.clear();
    }

    #[cfg(test)]
    pub fn solve(&mut self, viewport: Rect, options: LabelLayoutOptions) {
        self.solve_with(viewport, options, |_, _| unreachable!());
    }

    pub fn solve_with(
        &mut self,
        viewport: Rect,
        options: LabelLayoutOptions,
        mut measure: impl FnMut(usize, &Request) -> TextSize,
    ) {
        let same_view = self.previous_options == Some(options) && self.viewport == Some(viewport);
        if same_view
            && self.previous_requests == self.requests
            && self.previous_nodes == self.nodes
            && self.grid.edges == self.edges
            && self.previous_edge_labels == self.edge_labels
        {
            return;
        }
        let translated = same_view && self.reuse_pan(viewport, &options);
        // Сетка хранит сегменты последнего решения. После обмена старый буфер используется для сбора следующего кадра.
        std::mem::swap(&mut self.grid.edges, &mut self.edges);
        if translated {
            self.remember_inputs(viewport, options);
            return;
        }
        self.solves += 1;
        self.epoch = self.epoch.wrapping_add(1);
        self.placed.clear();
        if self.requests.is_empty() {
            self.history.clear();
            self.remember_inputs(viewport, options);
            return;
        }
        self.prepare(viewport, &options);
        for &source in &self.order {
            let request = &mut self.requests[source];
            // Обязательные подписи отсортированы первыми; дальше бюджет уже не может освободиться.
            if !request.forced && self.placed.len() >= options.max_labels {
                break;
            }
            if request.size == TextSize::Pending {
                request.size = measure(source, request);
            }
            let previous = self
                .history
                .get(&request.id)
                .map(|previous| previous.position);
            let threshold = f64::from(if previous.is_some() {
                options.hide_above
            } else {
                options.reveal_below
            });
            let Some(candidate) = Self::choose(
                &mut self.grid,
                request,
                previous,
                &options,
                viewport,
                threshold,
            ) else {
                continue;
            };
            if !request.forced && candidate.collision > threshold {
                continue;
            }
            self.history.insert(
                request.id,
                Previous {
                    position: candidate.position,
                    epoch: self.epoch,
                },
            );
            if options.weights.labels > 0.0 {
                self.grid.insert(
                    candidate.rect.expand(options.label_padding * 0.5),
                    options.weights.labels,
                );
            }
            self.placed.push(PlacedNodeLabel {
                id: request.id,
                index: request.index,
                rect: candidate.rect,
                position: candidate.position,
                forced: request.forced,
                conflicted: candidate.collision > f64::from(options.hide_above),
                source,
            });
        }
        self.history
            .retain(|_, previous| previous.epoch == self.epoch);
        self.remember_inputs(viewport, options);
    }

    fn prepare(&mut self, viewport: Rect, options: &LabelLayoutOptions) {
        if options.weights.has_obstacles() {
            self.grid
                .clear(viewport.expand(options.label_padding * 0.5));
        }
        if options.weights.nodes > 0.0 {
            for &node in &self.nodes {
                self.grid
                    .insert(node.expand(options.node_padding), options.weights.nodes);
            }
        }
        self.grid.insert_edges(options.weights.edges);
        for &rect in &self.edge_labels {
            self.grid.insert(rect, options.weights.edge_labels);
        }
        self.order.clear();
        self.order.extend(0..self.requests.len());
        self.order.sort_unstable_by_key(|&source| {
            let request = &self.requests[source];
            (
                Reverse(request.forced),
                Reverse(request.importance),
                Reverse(request.options.priority),
                request.id,
            )
        });
    }

    fn remember_inputs(&mut self, viewport: Rect, options: LabelLayoutOptions) {
        self.previous_requests.clone_from(&self.requests);
        self.previous_nodes.clone_from(&self.nodes);
        self.previous_edge_labels.clone_from(&self.edge_labels);
        self.previous_options = Some(options);
        self.viewport = Some(viewport);
    }

    fn choose(
        grid: &mut Grid,
        request: &Request,
        previous: Option<LabelPosition>,
        options: &LabelLayoutOptions,
        viewport: Rect,
        threshold: f64,
    ) -> Option<Candidate> {
        let TextSize::Measured(size) = request.size else {
            return None;
        };
        let mut best: Option<Candidate> = None;
        let mut retained: Option<Candidate> = None;
        let rank = |candidate: Candidate| {
            (
                !request.forced && candidate.collision > threshold,
                candidate.cost,
            )
        };
        let placement = request.options.placement;
        let ordered = matches!(placement, LabelPlacement::Ordered(_));
        for (position, penalty) in placement.candidates(options.weights.preference) {
            let rect = request.rect(position, size, options);
            if !rect.is_finite() || !rect.is_positive() {
                continue;
            }
            let padded = rect.expand(options.label_padding * 0.5);
            if !padded.is_finite() {
                continue;
            }
            let outside = if options.weights.viewport > 0.0 {
                (1.0 - area(rect.intersect(viewport)) / area(rect)).clamp(0.0, 1.0)
                    * f64::from(options.weights.viewport)
            } else {
                0.0
            };
            let collision = outside
                + if options.weights.has_obstacles() {
                    grid.overlap(padded)
                } else {
                    0.0
                };
            let candidate = Candidate {
                position,
                rect,
                collision,
                cost: collision + penalty,
            };
            if ordered && collision <= threshold {
                return Some(candidate);
            }
            if best.is_none_or(|best| rank(candidate) < rank(best)) {
                best = Some(candidate);
            }
            if !ordered && previous == Some(position) {
                retained = Some(candidate);
            }
            if best.is_some_and(|b| b.cost == 0.0)
                && (ordered || previous.is_none() || retained.is_some())
            {
                break;
            }
        }
        let best = best?;
        // Плохая старая позиция не должна скрывать подпись, когда существует допустимая новая.
        Some(
            retained
                .filter(|old| {
                    old.collision <= f64::from(options.hide_above)
                        && old.cost <= best.cost + f64::from(options.switch_margin)
                })
                .unwrap_or(best),
        )
    }

    /// Чистый перенос сохраняет взаимные пересечения. У границ экрана решение пересчитывается.
    fn reuse_pan(&mut self, viewport: Rect, options: &LabelLayoutOptions) -> bool {
        if self.requests.len() != self.previous_requests.len()
            || self.nodes.len() != self.previous_nodes.len()
            || self.edges.len() != self.grid.edges.len()
            || self.edge_labels.len() != self.previous_edge_labels.len()
        {
            return false;
        }
        let Some((first, old_first)) = self.requests.first().zip(self.previous_requests.first())
        else {
            return false;
        };
        let delta = first.node.min - old_first.node.min;
        if !self
            .nodes
            .iter()
            .zip(&self.previous_nodes)
            .chain(self.edge_labels.iter().zip(&self.previous_edge_labels))
            .all(|(&node, old)| node == old.translate(delta))
        {
            return false;
        }
        if !self.edges.iter().zip(&self.grid.edges).all(|(edge, old)| {
            edge.width == old.width
                && edge.line.endpoints() == old.line.endpoints().map(|p| p + delta)
        }) {
            return false;
        }
        for (&request, old) in self.requests.iter().zip(&self.previous_requests) {
            if request
                != (Request {
                    node: old.node.translate(delta),
                    ..*old
                })
            {
                return false;
            }
            let TextSize::Measured(size) = request.size else {
                continue;
            };
            for (position, _) in request.options.placement.candidates(0.0) {
                if !viewport.contains_rect(old.rect(position, size, options))
                    || !viewport.contains_rect(request.rect(position, size, options))
                {
                    return false;
                }
            }
        }
        for placed in &mut self.placed {
            placed.rect = placed.rect.translate(delta);
        }
        true
    }
}
