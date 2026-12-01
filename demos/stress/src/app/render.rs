use pautinka::egui::{
    DefaultRenderer, Edge, EdgeStyle, ElementState, GeometryPainter, LinePattern, Node, NodeVisual,
    RenderContext, Renderer, Style,
};

use crate::scenario::Pattern;

impl Renderer for Pattern {
    fn draw_node(
        &self,
        context: &RenderContext<'_>,
        draw: &mut GeometryPainter<'_>,
        node: Node<'_>,
        visual: &NodeVisual,
    ) {
        DefaultRenderer.draw_node(context, draw, node, visual);
    }

    fn draw_edge_overlay(
        &self,
        _: &RenderContext<'_>,
        _: &mut GeometryPainter<'_>,
        _: usize,
        _: Edge<'_>,
        _: ElementState,
    ) {
    }

    fn edge_style(
        &self,
        index: usize,
        edge: Edge<'_>,
        state: ElementState,
        style: &Style,
    ) -> EdgeStyle {
        EdgeStyle {
            pattern: match self {
                Self::Solid => LinePattern::Solid,
                Self::Dashed => LinePattern::Dashed {
                    dash: 8.0,
                    gap: 5.0,
                },
                Self::Dotted => LinePattern::Dotted { gap: 5.0 },
            },
            ..DefaultRenderer.edge_style(index, edge, state, style)
        }
    }
}
