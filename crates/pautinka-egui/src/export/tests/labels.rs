use super::*;

#[test]
fn export_uses_the_requested_label_layout_and_validates_its_options() {
    use crate::labels::{LabelLayoutOptions, NodeLabelVisual};
    use std::cell::Cell;

    struct Recorder(Cell<usize>);
    impl Renderer for Recorder {
        fn draw_node_label(
            &self,
            _: &RenderContext<'_>,
            draw: &mut GeometryPainter<'_>,
            _: Node<'_>,
            visual: &NodeLabelVisual<'_>,
        ) {
            self.0.set(self.0.get() + 1);
            crate::labels::draw_node_label(draw, visual);
        }
    }
    let graph = Diagram::default();
    let renderer = Recorder(Cell::new(0));
    let exporter = Exporter::default();
    let options = ExportOptions::default()
        .with_label_layout(Some(LabelLayoutOptions::default()))
        .unwrap();
    let svg = exporter
        .svg(&graph, &renderer, &Style::default(), &options)
        .unwrap();
    assert!(svg.starts_with("<svg"));
    assert!(renderer.0.get() > 0);
    renderer.0.set(0);
    exporter
        .svg(
            &graph,
            &renderer,
            &Style::default(),
            &options.with_labels(false),
        )
        .unwrap();
    assert_eq!(renderer.0.get(), 0);
    assert_matches!(
        ExportOptions::default().with_label_layout(Some(LabelLayoutOptions {
            switch_margin: f32::NAN,
            ..LabelLayoutOptions::default()
        })),
        Err(ExportError::InvalidOptions)
    );
}

#[test]
fn labels_are_self_contained_vector_outlines_and_do_not_require_xml_escaping() {
    let exporter = Exporter::default();
    let graph = Diagram::default();
    let options = ExportOptions::default();
    let with_labels = exporter
        .svg(&graph, &DefaultRenderer, &Style::default(), &options)
        .unwrap();
    let without = exporter
        .svg(
            &graph,
            &DefaultRenderer,
            &Style::default(),
            &options.with_labels(false),
        )
        .unwrap();
    assert!(with_labels.starts_with("<svg xmlns="));
    assert!(!with_labels.contains("<text"));
    assert!(!with_labels.contains("<image"));
    assert!(!with_labels.contains("Насос"));
    assert!(with_labels.matches("<path").count() > without.matches("<path").count() + 10);
    assert!(with_labels.contains(" Q"));
    assert!(with_labels.contains(" C"));
    assert!(with_labels.contains("<circle"));
    assert_eq!(
        with_labels,
        exporter
            .svg(
                &graph,
                &DefaultRenderer,
                &Style::default(),
                &ExportOptions::default()
            )
            .unwrap()
    );
}

#[test]
fn styled_text_preserves_utf8_section_boundaries_across_empty_sections_and_rows() {
    struct Styled;
    impl Renderer for Styled {
        fn draw_node(
            &self,
            _: &RenderContext<'_>,
            draw: &mut GeometryPainter<'_>,
            _: Node<'_>,
            visual: &NodeVisual,
        ) {
            let mut job = egui::text::LayoutJob::default();
            for (text, color) in [
                ("Ж\n", Color32::from_rgb(1, 2, 3)),
                ("", Color32::from_rgb(4, 5, 6)),
                ("\n", Color32::from_rgb(7, 8, 9)),
                ("Б\t", Color32::from_rgb(10, 11, 12)),
                ("C", Color32::from_rgb(13, 14, 15)),
            ] {
                job.append(
                    text,
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(11.0),
                        color,
                        ..egui::TextFormat::default()
                    },
                );
            }
            draw.egui(|painter| {
                let galley = painter.layout_job(job);
                painter.galley(visual.rect.min, galley, Color32::WHITE);
            });
        }
    }
    let svg = Exporter::default()
        .svg(
            &Diagram::default(),
            &Styled,
            &Style::default(),
            &ExportOptions::default(),
        )
        .unwrap();
    for color in ["#010203", "#0a0b0c", "#0d0e0f"] {
        assert_eq!(svg.matches(&format!("fill=\"{color}\"")).count(), 2);
    }
    for color in ["#040506", "#070809"] {
        assert!(!svg.contains(color));
    }
}

#[test]
fn shared_label_style_and_per_edge_overrides_reach_both_label_paths_and_exports() {
    use crate::{LabelBackground, LabelHalo, LabelStyle, labels::EdgeLabelVisual};
    use std::cell::Cell;

    struct Styled(Cell<usize>);
    impl Renderer for Styled {
        fn edge_label(&self, index: usize) -> Option<&str> {
            (index == 0).then_some("Flow")
        }
        fn edge_label_style(
            &self,
            _: usize,
            _: Edge<'_>,
            _: crate::ElementState,
            style: &Style,
        ) -> LabelStyle {
            LabelStyle {
                font: egui::FontId::monospace(26.0),
                color: Color32::from_rgb(12, 34, 56),
                ..style.label.clone()
            }
        }
        fn draw_edge_label(
            &self,
            _: &RenderContext<'_>,
            draw: &mut GeometryPainter<'_>,
            _: Edge<'_>,
            visual: &EdgeLabelVisual<'_>,
        ) {
            assert_eq!(visual.index, 0);
            assert_eq!(
                visual.galley.job.sections[0].format.font_id,
                egui::FontId::monospace(26.0)
            );
            assert!(
                visual.rect.contains_rect(
                    visual
                        .galley
                        .mesh_bounds
                        .translate(visual.position.to_vec2())
                )
            );
            self.0.set(self.0.get() + 1);
            let painted = visual
                .style
                .draw_galley(draw, visual.position, visual.galley);
            assert_eq!(painted, visual.rect);
        }
    }

    let exporter = Exporter::default();
    let graph = Diagram::default();
    let renderer = Styled(Cell::new(0));
    let style = Style {
        label: LabelStyle {
            font: egui::FontId::proportional(17.0),
            color: Color32::from_rgb(21, 43, 65),
            halo: LabelHalo::new(1.5, Color32::from_rgb(32, 54, 76)),
            background: LabelBackground::new(4.0, Color32::from_rgb(43, 65, 87)),
        },
        ..Style::default()
    };
    for layout in [None, Some(crate::labels::LabelLayoutOptions::default())] {
        let options = ExportOptions::default().with_label_layout(layout).unwrap();
        let svg = exporter.svg(&graph, &renderer, &style, &options).unwrap();
        assert_eq!(renderer.0.replace(0), 1);
        for color in ["#0c2238", "#152b41", "#20364c", "#2b4157"] {
            assert!(svg.contains(color), "Missing {color}");
        }
        let background = svg.find("#2b4157").unwrap();
        let halo = svg.find("#20364c").unwrap();
        let text = svg.find("#0c2238").unwrap();
        assert!(background < halo && halo < text);

        let svg = exporter
            .svg(&graph, &renderer, &style, &options.with_labels(false))
            .unwrap();
        assert_eq!(renderer.0.get(), 0);
        for color in ["#0c2238", "#152b41", "#20364c", "#2b4157"] {
            assert!(!svg.contains(color));
        }
    }
}

#[cfg(feature = "png")]
#[test]
fn full_export_reserves_large_fonts_and_decorations_without_renderer_margin_overrides() {
    use crate::{LabelBackground, LabelHalo, LabelStyle};

    let graph = Diagram {
        paths: Vec::new(),
        labels: ["Wide WWWWWWWWWWWW", ""],
        ..Diagram::default()
    };
    let style = Style {
        label: LabelStyle {
            font: egui::FontId::monospace(72.0),
            background: LabelBackground::new(80.0, Color32::BLUE),
            halo: LabelHalo::new(2.0, Color32::RED),
            ..LabelStyle::default()
        },
        ..Style::default()
    };
    let context = Context::default();
    let mut expected = Vec2::ZERO;
    let output = context.run_ui(RawInput::default(), |ui| {
        let galley = ui.painter().layout_no_wrap(
            graph.labels[0].into(),
            style.label.font.clone(),
            style.label.color,
        );
        expected = style.label.bounds(&galley).size();
    });
    output.drop_without_applying_deltas();
    let exporter = Exporter::default();
    for layout in [
        None,
        Some(crate::labels::LabelLayoutOptions {
            gap: 8.0,
            ..crate::labels::LabelLayoutOptions::default()
        }),
    ] {
        let options = ExportOptions::new(1.0, 0.0)
            .unwrap()
            .with_background(None)
            .with_label_layout(layout)
            .unwrap();
        let svg = exporter
            .svg(&graph, &DefaultRenderer, &style, &options)
            .unwrap();
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
        assert!(
            tree.size().width() >= expected.x - 0.01,
            "Layout {layout:?}, expected {expected:?}, actual {:?}",
            tree.size()
        );
        assert!(tree.size().height() >= expected.y - 0.01);
        let png = exporter
            .png(&graph, &DefaultRenderer, &style, &options, 1.0)
            .unwrap();
        let image = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let mut raster = resvg::tiny_skia::Pixmap::new(image.width(), image.height()).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut raster.as_mut(),
        );
        assert_eq!(image, raster);
    }
}

#[test]
fn labels_with_empty_glyphs_or_unrepresentable_extents_emit_no_shapes() {
    use crate::{LabelBackground, LabelStyle};

    let context = Context::default();
    let mut output = context.run_ui(RawInput::default(), |ui| {
        let mut draw = GeometryPainter::svg(ui.painter());
        let style = LabelStyle::default();
        for text in ["", "   ", "\n"] {
            assert_eq!(
                style.draw(&mut draw, Pos2::ZERO, egui::Align2::LEFT_TOP, text),
                Rect::NOTHING
            );
        }
        let style = LabelStyle {
            background: LabelBackground::new(f32::MAX * 0.75, Color32::BLUE),
            ..style
        };
        let galley = style.layout(ui.painter(), "Label");
        let bounds = style.bounds(&galley);
        assert!(bounds.is_finite());
        assert!(!bounds.size().is_finite());
        assert_eq!(
            style.draw_galley(&mut draw, Pos2::ZERO, &galley),
            Rect::NOTHING
        );
        draw.finish();
    });
    assert!(record::items(&output.shapes).next().is_none());
    output.textures_delta.clear();
}
