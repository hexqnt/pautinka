//! Экспорт схем без окна и GPU. SVG сохраняет подписи контурами, PNG растеризует тот же SVG через resvg.

use egui::{Context, FontDefinitions, Pos2, RawInput, Rect, Vec2};

use crate::{
    Canvas, GeometryPainter, Graph, InteractionOptions, Renderer, Style, geometry::valid_rect,
    paint::PaintPass, render::RenderedGraph,
};

use options::Background;

pub use error::ExportError;
pub use options::ExportOptions;
pub(crate) use record::SvgPainter;

mod error;
mod labels;
mod options;
#[cfg(feature = "png")]
mod png;
mod record;
mod svg;

/// Переиспользуемый контекст экспорта со своими шрифтами; состояние интерактивного холста не меняется.
///
/// Пользовательские рендереры передают векторные примитивы через `GeometryPainter`. Подписи из egui записываются контурами глифов.
pub struct Exporter {
    context: Context,
    fonts: FontDefinitions,
}

impl Exporter {
    /// Передайте те же определения шрифтов, что установлены в приложении, для согласованного оформления.
    pub fn new(fonts: FontDefinitions) -> Result<Self, ExportError> {
        if fonts.font_data.is_empty()
            || fonts
                .font_data
                .values()
                .any(|data| ttf_parser::Face::parse(data.bytes(), data.index).is_err())
            || fonts.families.values().any(|names| {
                names.is_empty() || names.iter().any(|name| !fonts.font_data.contains_key(name))
            })
            || !fonts.families.contains_key(&egui::FontFamily::Proportional)
        {
            return Err(ExportError::InvalidFonts);
        }
        let context = Context::default();
        context.set_fonts(fonts.clone());
        Ok(Self { context, fonts })
    }

    /// Возвращает самостоятельный SVG с векторными подписями, без ссылок на внешние файлы и шрифты.
    /// Автоматические границы включают нарисованные подписи и символы в пределах объявленных renderer полей.
    pub fn svg(
        &self,
        graph: &(impl Graph + ?Sized),
        renderer: &(impl Renderer + ?Sized),
        style: &Style,
        options: &ExportOptions,
    ) -> Result<String, ExportError> {
        let background = match options.background {
            Background::Style => Some(style.background),
            Background::Transparent => None,
            Background::Color(color) => Some(color),
        };
        let graph = RenderedGraph { graph, renderer };
        let graph_bounds = graph.bounds();
        if !valid_rect(graph_bounds) {
            return Err(ExportError::InvalidGeometry);
        }
        let mut canvas = Canvas {
            style: style.clone(),
            edge_animations_enabled: false,
            ..Canvas::default()
        };
        canvas.options.interaction = InteractionOptions::disabled();
        canvas.options.lod.enabled = false;
        canvas.style.label_min_zoom = 0.0;
        canvas.labels = options.labels;
        canvas.options.labels = options.labels.then_some(options.label_layout).flatten();
        canvas.show_loops = options.loops;
        if let Some(background) = background {
            canvas.style.background = background;
        }
        canvas.spatial.synchronize(&graph)?;
        let bounds = options
            .region
            .unwrap_or_else(|| graph_bounds.union(canvas.spatial.bounds()));
        let mut margin = 1.0_f32;
        if options.region.is_none() {
            for i in 0..graph.node_count() {
                margin = margin.max(graph.node_screen_margin(i));
            }
            for i in 0..graph.edge_count() {
                margin = margin.max(graph.edge_screen_margin(i));
            }
            for i in 0..graph.group_count() {
                margin = margin.max(graph.group_screen_margin(i));
            }
            if options.labels {
                margin = margin.max(self.label_margin(&graph, renderer, &canvas.style, options)?);
            }
            margin += options.padding + canvas.crossing_margin();
        }
        let size = bounds.size() * options.scale + Vec2::splat(margin * 2.0);
        if !size.is_finite() || size.min_elem() <= 0.0 {
            return Err(ExportError::InvalidGeometry);
        }
        let viewport = Rect::from_min_size(Pos2::ZERO, size);
        canvas.camera = crate::Camera {
            center: bounds.min + bounds.size() * 0.5,
            zoom: options.scale,
            fit: false,
        };
        if !canvas.camera.center.is_finite()
            || !canvas.camera.to_screen(bounds.min, viewport).is_finite()
            || !canvas.camera.to_screen(bounds.max, viewport).is_finite()
        {
            return Err(ExportError::InvalidGeometry);
        }
        canvas.spatial.groups.visible.extend(0..graph.group_count());
        canvas.spatial.nodes.visible.extend(0..graph.node_count());
        canvas
            .spatial
            .edges
            .visible
            .extend((0..graph.edge_count()).filter(|&i| options.loops || !graph.edge(i).is_loop));
        if canvas.crossings_enabled() {
            canvas.crossings.prepare(&graph, &canvas.spatial);
        }
        let mut output = self.context.run_ui(
            RawInput {
                screen_rect: Some(viewport),
                ..RawInput::default()
            },
            |ui| {
                if graph.node_count() != 0 || graph.edge_count() != 0 || graph.group_count() != 0 {
                    let painter = ui.painter_at(viewport);
                    canvas.paint(
                        ui,
                        &graph,
                        renderer,
                        PaintPass {
                            viewport,
                            pointer_blocked: true,
                            playback: None,
                            draw: GeometryPainter::svg(&painter),
                        },
                    );
                }
            },
        );
        let shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
        let items = record::items(&shapes);
        let view_box = if options.region.is_some() {
            Rect::from_center_size(viewport.center(), bounds.size() * options.scale)
        } else {
            let painted = items.clone().fold(Rect::NOTHING, |bounds, item| {
                bounds.union(item.visible_bounds())
            });
            if painted.is_finite() {
                painted.expand(options.padding)
            } else {
                viewport
            }
        };
        if !valid_rect(view_box) || view_box.size().min_elem() <= 0.0 {
            return Err(ExportError::InvalidGeometry);
        }
        svg::document(items, view_box, background, &self.fonts)
    }

    // Предварительное измерение нужно только для полного экспорта: поля renderer могут не учитывать крупный шрифт и оформление.
    fn label_margin(
        &self,
        graph: &(impl Graph + ?Sized),
        renderer: &(impl Renderer + ?Sized),
        style: &Style,
        options: &ExportOptions,
    ) -> Result<f32, ExportError> {
        let mut result = Ok(0.0_f32);
        let output = self.context.run_ui(RawInput::default(), |ui| {
            result = labels::margin(ui.painter(), graph, renderer, style, options);
        });
        output.drop_without_applying_deltas();
        result
    }

    /// PNG имеет `ceil(размер SVG × pixels_per_point)` пикселей по каждой оси.
    /// Ограничение в 64 миллиона пикселей проверяется до выделения RGBA-буфера.
    #[cfg(feature = "png")]
    pub fn png(
        &self,
        graph: &(impl Graph + ?Sized),
        renderer: &(impl Renderer + ?Sized),
        style: &Style,
        options: &ExportOptions,
        pixels_per_point: f32,
    ) -> Result<Vec<u8>, ExportError> {
        let scale = png::RasterScale::try_from(pixels_per_point)?;
        png::render(&self.svg(graph, renderer, style, options)?, scale)
    }
}
impl Default for Exporter {
    fn default() -> Self {
        Self::new(FontDefinitions::default()).expect("Bundled export fonts must be valid")
    }
}

#[cfg(test)]
mod tests;
