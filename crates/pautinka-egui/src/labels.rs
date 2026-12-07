//! Настраиваемая раскладка подписей узлов в экранных координатах; включается через `CanvasOptions::labels`.

use std::sync::Arc;

use egui::{Galley, Painter, Pos2, Rect};

use crate::{Canvas, Graph, GraphId, Node, NodeId, NodeVisual, RenderContext, Renderer};

use layout::{Layout, Request};

pub use options::{
    LabelEmphasis, LabelLayoutOptions, LabelPlacement, LabelPosition, LabelPositions,
    LabelVisibility, LabelWeights, NodeLabelOptions,
};
pub use style::{LabelBackground, LabelHalo, LabelStyle};

mod grid;
mod layout;
mod options;
mod style;

/// Результат последнего показа холста; прямоугольник включает глифы, ореол и подложку.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedNodeLabel {
    pub id: NodeId,
    pub index: usize,
    pub rect: Rect,
    pub position: LabelPosition,
    pub forced: bool,
    pub conflicted: bool,
    pub(super) source: usize,
}

/// Измеренный текст используется и для раскладки, и для рисования без повторного измерения.
pub struct NodeLabelVisual<'a> {
    pub placement: &'a PlacedNodeLabel,
    pub galley: &'a Arc<Galley>,
    /// Границы относительно начала galley, включая оформление и резерв конфликтной подложки.
    pub text_bounds: Rect,
    pub style: &'a LabelStyle,
}

/// Подпись ребра после измерения; положение и размеры заданы в экранных точках.
pub struct EdgeLabelVisual<'a> {
    pub index: usize,
    pub state: crate::ElementState,
    /// Начало galley в текущем положении пути.
    pub position: Pos2,
    pub galley: &'a Arc<Galley>,
    pub rect: Rect,
    pub style: &'a LabelStyle,
}

struct LabelPaint {
    galley: Arc<Galley>,
    bounds: Rect,
    style: LabelStyle,
}

pub(crate) struct LabelCache {
    graph: GraphId,
    layout: Layout,
    paints: Vec<LabelPaint>,
}

/// Сбор использует уже вычисленные геометрию, состояние и стиль текущего прохода рисования.
pub(super) struct LabelFrame {
    cache: Box<LabelCache>,
    options: LabelLayoutOptions,
}

impl LabelFrame {
    pub fn push(
        &mut self,
        renderer: &(impl Renderer + ?Sized),
        painter: &Painter,
        node: Node<'_>,
        visual: &NodeVisual,
        ordinary_labels: bool,
    ) {
        let options = self.options;
        // Узлы без подписи также остаются препятствиями.
        if options.weights.nodes > 0.0 {
            self.cache.layout.nodes.push(visual.rect);
        }
        if node.label.is_empty() {
            return;
        }
        let label = renderer.node_label_options(visual.index, node);
        if label.visibility == LabelVisibility::Hidden {
            return;
        }
        let importance = options.emphasis.importance(visual.state);
        let forced = label.visibility == LabelVisibility::Always || importance > 0;
        if !forced && (!ordinary_labels || options.max_labels == 0) {
            return;
        }
        let style = &visual.style.label;
        let galley = style.layout(painter, node.label);
        // Резервируем конфликтную подложку до раскладки, чтобы её появление не меняло геометрию.
        let padding =
            if forced && style.background.is_none() && options.conflict_background.is_some() {
                style.padding().max(options.background_padding)
            } else {
                style.padding()
            };
        let bounds = galley.rect.union(galley.mesh_bounds).expand(padding);
        if !galley.mesh_bounds.is_finite()
            || !bounds.is_finite()
            || !bounds.size().is_finite()
            || !bounds.is_positive()
        {
            return;
        }
        self.cache.layout.requests.push(Request {
            id: node.id,
            index: visual.index,
            node: visual.rect,
            size: bounds.size(),
            options: label,
            forced,
            importance,
        });
        self.cache.paints.push(LabelPaint {
            galley,
            bounds,
            style: style.clone(),
        });
    }

    pub fn finish(mut self, viewport: Rect) -> Box<LabelCache> {
        self.cache.layout.solve(viewport, self.options);
        self.cache
    }
}
impl Canvas {
    /// Показанные умные подписи последнего кадра; пусто при выключенной автоматике.
    pub fn node_labels(&self) -> &[PlacedNodeLabel] {
        if self.options.labels.is_none() {
            return &[];
        }
        self.label_cache
            .as_ref()
            .map_or_default(|cache| cache.layout.placed.as_slice())
    }

    /// Число пересчётов размещения; неподвижные кадры используют прежнее решение.
    pub fn label_layout_solves(&self) -> u64 {
        self.label_cache
            .as_ref()
            .map_or_default(|cache| cache.layout.solves)
    }

    pub(super) fn begin_labels(&mut self, graph: GraphId) -> Option<LabelFrame> {
        let Some(options) = self.options.labels else {
            self.label_cache = None;
            return None;
        };
        let mut cache = match self.label_cache.take() {
            Some(cache) if cache.graph == graph => cache,
            _ => Box::new(LabelCache {
                graph,
                layout: Layout::default(),
                paints: Vec::new(),
            }),
        };
        cache.layout.requests.clear();
        cache.layout.nodes.clear();
        cache.paints.clear();
        Some(LabelFrame { cache, options })
    }

    pub(super) fn paint_labels(
        &self,
        graph: &(impl Graph + ?Sized),
        renderer: &(impl Renderer + ?Sized),
        draw: &mut crate::GeometryPainter<'_>,
        viewport: Rect,
    ) {
        let Some(options) = self.options.labels else {
            return;
        };
        let Some(cache) = &self.label_cache else {
            return;
        };
        let context = RenderContext {
            painter: draw.painter(),
            camera: self.camera,
            viewport,
            style: &self.style,
            detail: self.detail,
        };
        // Обязательные подписи размещаются первыми, но рисуются последними поверх обычных.
        for placement in cache.layout.placed.iter().rev() {
            let paint = &cache.paints[placement.source];
            let conflict_style =
                if placement.forced && placement.conflicted && paint.style.background.is_none() {
                    options
                        .conflict_background
                        .and_then(|color| LabelBackground::new(options.background_padding, color))
                        .map(|background| LabelStyle {
                            background: Some(background),
                            ..paint.style.clone()
                        })
                } else {
                    None
                };
            renderer.draw_node_label(
                &context,
                draw,
                graph.node(placement.index),
                &NodeLabelVisual {
                    placement,
                    galley: &paint.galley,
                    text_bounds: paint.bounds,
                    style: conflict_style.as_ref().unwrap_or(&paint.style),
                },
            );
        }
    }
}

pub fn draw_node_label(draw: &mut crate::GeometryPainter<'_>, visual: &NodeLabelVisual<'_>) {
    visual.style.draw_galley(
        draw,
        visual.placement.rect.min - visual.text_bounds.min.to_vec2(),
        visual.galley,
    );
}

#[cfg(test)]
mod tests;
