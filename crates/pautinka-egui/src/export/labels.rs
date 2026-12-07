use egui::Painter;

use crate::{ElementState, Graph, Renderer, Style};

use super::{ExportError, ExportOptions};

// Поля renderer могут не учитывать крупный шрифт и оформление; измеряем их перед полным экспортом.
pub(super) fn margin(
    painter: &Painter,
    graph: &(impl Graph + ?Sized),
    renderer: &(impl Renderer + ?Sized),
    style: &Style,
    options: &ExportOptions,
) -> Result<f32, ExportError> {
    let measure = |text: &str, label: &crate::LabelStyle| {
        let galley = label.layout(painter, text);
        let bounds = label.bounds(&galley);
        if !bounds.is_finite() || !bounds.size().is_finite() {
            return Err(ExportError::InvalidGeometry);
        }
        Ok(bounds.size().max_elem())
    };
    let mut margin = 0.0_f32;
    for index in 0..graph.node_count() {
        let node = graph.node(index);
        if node.label.is_empty() {
            continue;
        }
        let node_style = renderer.node_style(index, node, ElementState::default(), style);
        let extra = options.label_layout.map_or_else(
            || node_style.label_offset.abs().max_elem(),
            |layout| {
                layout.gap + layout.background_padding + graph.node_geometry(index).screen_margin()
            },
        );
        margin = margin.max(measure(node.label, &node_style.label)? + extra);
    }
    for index in 0..graph.edge_count() {
        if let Some(label) = renderer.edge_label(index).filter(|label| !label.is_empty()) {
            let label_style =
                renderer.edge_label_style(index, graph.edge(index), ElementState::default(), style);
            margin = margin.max(measure(label, &label_style)?);
        }
    }
    Ok(margin)
}
