//! Настраиваемая раскладка подписей узлов в экранных координатах; включается через `CanvasOptions::labels`.

use std::sync::Arc;

use egui::{Galley, Painter, Pos2, Rect};

use crate::{Canvas, Graph, GraphId, Node, NodeId, NodeVisual, Renderer};

use grid::EdgeObstacle;
use layout::{Layout, Request, TextSize};

pub use options::{
    LabelEmphasis, LabelGap, LabelLayoutOptions, LabelOrder, LabelPlacement, LabelPosition,
    LabelPositions, LabelVisibility, LabelWeights, NodeLabelOptions,
};
pub(crate) use paint::LabelBuffer;
pub use style::{LabelBackground, LabelHalo, LabelStyle};

mod grid;
mod layout;
mod options;
mod paint;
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
    galley: Option<Arc<Galley>>,
    bounds: Rect,
    style: LabelStyle,
}

pub(crate) struct LabelCache {
    graph: GraphId,
    layout: Layout,
    paints: Vec<LabelPaint>,
    atlas_probe: Arc<Galley>,
}

/// Сбор использует уже вычисленные геометрию, состояние и стиль текущего прохода рисования.
pub(super) struct LabelFrame {
    cache: Box<LabelCache>,
    options: LabelLayoutOptions,
}

impl LabelFrame {
    pub fn edge_lines(
        &mut self,
        width: f32,
    ) -> Option<impl FnMut(crate::paint::ScreenSegment) + '_> {
        if self.options.weights.edges == 0.0 || !width.is_finite() || width <= 0.0 {
            return None;
        }
        let edges = &mut self.cache.layout.edges;
        Some(move |line| edges.push(EdgeObstacle { line, width }))
    }

    pub fn edge_label(&mut self, rect: Rect) {
        if self.options.weights.edge_labels > 0.0 {
            self.cache.layout.edge_labels.push(rect);
        }
    }

    pub fn push(
        &mut self,
        renderer: &(impl Renderer + ?Sized),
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
        let source = self.cache.layout.requests.len();
        let paints = &mut self.cache.paints;
        let size = if source == paints.len() {
            paints.push(LabelPaint {
                galley: None,
                bounds: Rect::NOTHING,
                style: style.clone(),
            });
            TextSize::Pending
        } else {
            paints[source].update(node.label, style, forced, &options)
        };
        self.cache.layout.requests.push(Request {
            id: node.id,
            index: visual.index,
            node: visual.rect,
            size,
            options: label,
            forced,
            importance,
        });
    }

    pub fn finish<'a>(
        mut self,
        viewport: Rect,
        painter: &Painter,
        mut text: impl FnMut(usize) -> &'a str,
    ) -> Box<LabelCache> {
        let options = self.options;
        let paints = &mut self.cache.paints;
        paints.truncate(self.cache.layout.requests.len());
        self.cache
            .layout
            .solve_with(viewport, options, |source, request| {
                let paint = &mut paints[source];
                paint.galley = Some(paint.style.layout(painter, text(request.index)));
                paint.measure(request.forced, &options)
            });
        self.cache
    }
}

impl LabelPaint {
    fn update(
        &mut self,
        text: &str,
        style: &LabelStyle,
        forced: bool,
        options: &LabelLayoutOptions,
    ) -> TextSize {
        if self.style.font != style.font || self.galley.as_ref().is_some_and(|g| g.text() != text) {
            self.galley = None;
        }
        self.style.clone_from(style);
        self.measure(forced, options)
    }

    fn measure(&mut self, forced: bool, options: &LabelLayoutOptions) -> TextSize {
        let Some(galley) = &self.galley else {
            return TextSize::Pending;
        };
        let style = &self.style;
        // Резервируем конфликтную подложку до раскладки, чтобы её появление не меняло геометрию.
        let padding =
            if forced && style.background.is_none() && options.conflict_background.is_some() {
                style.padding().max(options.background_padding)
            } else {
                style.padding()
            };
        self.bounds = galley.rect.union(galley.mesh_bounds).expand(padding);
        if galley.mesh_bounds.is_finite()
            && self.bounds.is_finite()
            && self.bounds.size().is_finite()
            && self.bounds.is_positive()
        {
            TextSize::Measured(self.bounds.size())
        } else {
            TextSize::Invalid
        }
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

    pub(super) fn begin_labels(&mut self, graph: GraphId, painter: &Painter) -> Option<LabelFrame> {
        let Some(options) = self.options.labels else {
            self.label_cache = None;
            return None;
        };
        // egui 0.38 очищает кеш galley при замене атласа. Пустое задание без выделения строк также учитывает pixels_per_point и viewport.
        let probe = painter.layout_job(egui::text::LayoutJob::default());
        let mut cache = match self.label_cache.take() {
            Some(mut cache) if cache.graph == graph => {
                if !Arc::ptr_eq(&cache.atlas_probe, &probe) {
                    cache.paints.clear();
                    cache.atlas_probe = probe;
                }
                cache
            }
            _ => Box::new(LabelCache {
                graph,
                layout: Layout::default(),
                paints: Vec::new(),
                atlas_probe: probe,
            }),
        };
        cache.layout.begin_frame();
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
        let context = self.render_context(draw.painter(), viewport);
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
                    galley: paint
                        .galley
                        .as_ref()
                        .expect("Placed labels have measured text"),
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
