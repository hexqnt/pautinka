use super::*;

#[test]
fn group_only_export_includes_frames_and_uses_the_group_renderer() {
    use crate::{Group, GroupFrame, GroupId, GroupState, GroupVisual};
    use std::cell::Cell;

    struct Groups {
        id: GraphId,
        frame: GroupFrame,
    }
    impl Graph for Groups {
        fn id(&self) -> GraphId {
            self.id
        }
        fn revision(&self) -> GraphRevision {
            GraphRevision::default()
        }
        fn node_count(&self) -> usize {
            0
        }
        fn edge_count(&self) -> usize {
            0
        }
        fn node(&self, _: usize) -> Node<'_> {
            panic!("No nodes")
        }
        fn edge(&self, _: usize) -> Edge<'_> {
            panic!("No edges")
        }
        fn bounds(&self) -> Rect {
            Rect::ZERO
        }
        fn group_count(&self) -> usize {
            1
        }
        fn group(&self, _: usize) -> Group<'_> {
            let mut group = Group::new(GroupId::new(0), self.frame, "Control cabinet");
            group.state = Some(GroupState::Collapsed);
            group
        }
    }
    struct Recorder(Cell<usize>);
    impl Renderer for Recorder {
        fn draw_group(
            &self,
            _: &RenderContext<'_>,
            draw: &mut GeometryPainter<'_>,
            group: Group<'_>,
            visual: &GroupVisual,
        ) {
            self.0.set(self.0.get() + 1);
            crate::draw_default_group(draw, group, visual);
        }
    }
    let graph = Groups {
        id: GraphId::fresh(),
        frame: GroupFrame::new(
            Rect::from_min_size(pos2(200.0, 100.0), Vec2::new(180.0, 80.0)),
            24.0,
        )
        .unwrap(),
    };
    let renderer = Recorder(Cell::new(0));
    let exporter = Exporter::default();
    let options = ExportOptions::default();
    let svg = exporter
        .svg(&graph, &renderer, &Style::default(), &options)
        .unwrap();
    assert!(renderer.0.get() > 0);
    assert!(svg.contains("<path"));
    #[cfg(feature = "png")]
    assert!(
        exporter
            .png(&graph, &renderer, &Style::default(), &options, 1.0)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
}

#[test]
fn custom_renderer_and_crossing_decorations_are_exported() {
    struct Custom;
    impl Renderer for Custom {
        fn draw_node(
            &self,
            _: &RenderContext<'_>,
            draw: &mut GeometryPainter<'_>,
            _: Node<'_>,
            visual: &NodeVisual,
        ) {
            draw.draw(crate::Geometry::circle(
                visual.rect.center(),
                13.0,
                Color32::from_rgb(1, 2, 3),
                egui::Stroke::NONE,
            ));
        }
    }
    let exporter = Exporter::default();
    let graph = Diagram::default();
    let mut style = Style::default();
    style.crossings.mode = crate::CrossingMode::None;
    let plain = exporter
        .svg(&graph, &Custom, &style, &ExportOptions::default())
        .unwrap();
    style.crossings.mode = crate::CrossingMode::Gap;
    let gaps = exporter
        .svg(&graph, &Custom, &style, &ExportOptions::default())
        .unwrap();
    style.crossings.mode = crate::CrossingMode::Bridge;
    let bridges = exporter
        .svg(&graph, &Custom, &style, &ExportOptions::default())
        .unwrap();
    assert!(plain.contains("#010203"));
    assert!(gaps.matches("<path").count() > plain.matches("<path").count());
    assert!(bridges.matches("<path").count() > gaps.matches("<path").count());
}

#[test]
fn bezier_crossing_exports_retain_curve_commands_for_gaps_and_bridges() {
    let graph = Diagram {
        paths: vec![
            EdgePath::try_quadratic([pos2(-100.0, 40.0), pos2(0.0, -40.0), pos2(100.0, 40.0)])
                .unwrap(),
            EdgePath::try_cubic([
                pos2(-40.0, -100.0),
                pos2(40.0 / 3.0, -100.0 / 3.0),
                pos2(40.0 / 3.0, 100.0 / 3.0),
                pos2(-40.0, 100.0),
            ])
            .unwrap(),
        ],
        ..Diagram::default()
    };
    let exporter = Exporter::default();
    let mut style = Style::default();
    for (mode, quadratics, cubics) in [
        (crate::CrossingMode::None, 1, 1),
        (crate::CrossingMode::Gap, 1, 2),
        (crate::CrossingMode::Bridge, 2, 1),
    ] {
        style.crossings.mode = mode;
        let svg = exporter
            .svg(&graph, &DefaultRenderer, &style, &ExportOptions::default())
            .unwrap();
        assert_eq!(svg.matches(" Q").count(), quadratics);
        assert_eq!(svg.matches(" C").count(), cubics);
    }
}

#[test]
fn dotted_edge_patterns_export_circles_and_dashes_for_paths_and_bridges() {
    use crate::{EdgeStyle, ElementState, LinePattern};

    struct PatternRenderer(LinePattern);
    impl Renderer for PatternRenderer {
        fn edge_style(
            &self,
            index: usize,
            edge: Edge<'_>,
            state: ElementState,
            style: &Style,
        ) -> EdgeStyle {
            EdgeStyle {
                pattern: self.0,
                ..DefaultRenderer.edge_style(index, edge, state, style)
            }
        }
        fn draw_node(
            &self,
            _: &RenderContext<'_>,
            _: &mut GeometryPainter<'_>,
            _: Node<'_>,
            _: &NodeVisual,
        ) {
        }
    }
    let graph = Diagram::default();
    let exporter = Exporter::default();
    let options = ExportOptions::default().with_labels(false);
    let mut style = Style::default();
    style.crossings.mode = crate::CrossingMode::Bridge;
    for pattern in [
        LinePattern::Dotted { gap: 4.0 },
        LinePattern::DashDot {
            dash: 8.0,
            gap: 4.0,
        },
        LinePattern::DashDotDot {
            dash: 8.0,
            gap: 4.0,
        },
    ] {
        let svg = exporter
            .svg(&graph, &PatternRenderer(pattern), &style, &options)
            .unwrap();
        assert!(svg.matches("<circle").count() > 4);
        assert!(svg.contains("<path"));
    }
}

#[test]
fn vector_export_uses_only_static_edges() {
    struct Animated;
    impl Renderer for Animated {
        fn edge_animation(
            &self,
            _: usize,
            _: Edge<'_>,
            _: crate::ElementState,
        ) -> Option<crate::EdgeAnimation> {
            panic!("Export must not evaluate edge animations");
        }
    }

    let exporter = Exporter::default();
    let diagram = Diagram::default();
    let style = Style::default();
    let options = ExportOptions::default();
    let baseline = exporter
        .svg(&diagram, &DefaultRenderer, &style, &options)
        .unwrap();
    let animated = exporter.svg(&diagram, &Animated, &style, &options).unwrap();
    assert_eq!(animated, baseline);
}

#[test]
fn built_in_shapes_export_their_contours_with_the_default_renderer() {
    struct ShapedNode {
        id: GraphId,
        shape: NodeShape,
    }
    impl Graph for ShapedNode {
        fn id(&self) -> GraphId {
            self.id
        }
        fn revision(&self) -> GraphRevision {
            GraphRevision::default()
        }
        fn node_count(&self) -> usize {
            1
        }
        fn edge_count(&self) -> usize {
            0
        }
        fn node(&self, _: usize) -> Node<'_> {
            Node::new(NodeId::new(0), egui::Pos2::ZERO, "Shape")
        }
        fn node_shape(&self, _: usize) -> Option<NodeShape> {
            Some(self.shape)
        }
        fn edge(&self, _: usize) -> Edge<'_> {
            panic!("No edges")
        }
        fn bounds(&self) -> Rect {
            self.shape.bounds(egui::Pos2::ZERO)
        }
    }
    let size = Vec2::new(100.0, 80.0);
    let mut shapes = vec![
        NodeShape::circle(40.0).unwrap(),
        NodeShape::ellipse(size).unwrap(),
    ];
    for shape in [
        NodeShape::rectangle(size).unwrap(),
        NodeShape::triangle(size).unwrap(),
        NodeShape::diamond(size).unwrap(),
    ]
    .into_iter()
    .chain((3..=8).map(|sides| NodeShape::regular_polygon(50.0, sides).unwrap()))
    {
        shapes.push(shape);
        shapes.push(shape.with_corner_radius(20.0.try_into().unwrap()));
    }
    let options = ExportOptions::default()
        .with_labels(false)
        .with_background(None)
        .with_region(Rect::from_center_size(egui::Pos2::ZERO, Vec2::splat(120.0)))
        .unwrap();
    let exporter = Exporter::default();
    for shape in shapes {
        let graph = ShapedNode {
            id: GraphId::fresh(),
            shape,
        };
        let svg = exporter
            .svg(&graph, &DefaultRenderer, &Style::default(), &options)
            .unwrap();
        let element = match shape.kind() {
            crate::ShapeKind::Circle => "<circle",
            crate::ShapeKind::Ellipse => "<ellipse",
            _ => "<path",
        };
        assert!(svg.contains(element), "{shape:?}");
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{shape:?}");
        #[cfg(feature = "png")]
        {
            let png = exporter
                .png(&graph, &DefaultRenderer, &Style::default(), &options, 1.0)
                .unwrap();
            let pixmap = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
            assert_eq!(pixmap.pixel(60, 60).unwrap().alpha(), 255, "{shape:?}");
            assert_eq!(pixmap.pixel(1, 1).unwrap().alpha(), 0, "{shape:?}");
            if shape.kind() != crate::ShapeKind::Rectangle || shape.corner_radius().get() > 0.0 {
                assert_eq!(pixmap.pixel(109, 21).unwrap().alpha(), 0, "{shape:?}");
            }
        }
    }
}

#[test]
fn svg_records_geometry_directly_in_order_with_text() {
    use egui::{Align2, FontId, Stroke};

    let context = Context::default();
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.0));
    let clip = viewport.shrink(20.0);
    let mut output = context.run_ui(
        RawInput {
            screen_rect: Some(viewport),
            ..RawInput::default()
        },
        |ui| {
            let painter = ui.painter_at(viewport);
            let mut draw = GeometryPainter::svg(&painter);
            draw.draw(crate::Geometry::circle(
                clip.center(),
                25.0,
                Color32::RED,
                Stroke::NONE,
            ));
            draw.draw_clipped(
                clip,
                crate::Geometry::circle(clip.center(), 15.0, Color32::BLUE, Stroke::NONE),
            );
            draw.egui(|painter| {
                painter.text(
                    clip.center(),
                    Align2::CENTER_CENTER,
                    "Label",
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
            });
            draw.draw(crate::Geometry::circle(
                clip.center(),
                5.0,
                Color32::YELLOW,
                Stroke::NONE,
            ));
            draw.finish();
        },
    );
    output.textures_delta.clear();
    let items = record::items(&output.shapes);
    let entries: Vec<_> = items.clone().collect();
    let [first, clipped, label, last] = entries.as_slice() else {
        panic!("Expected geometry batches interleaved with a label");
    };
    for item in [first, clipped, last] {
        assert!(matches!(item.content, record::Content::Geometry(_, _)));
    }
    assert!(matches!(label.content, record::Content::Text(_)));
    assert_eq!(clipped.clip, clip);
    let bounds = Rect::from_center_size(clip.center(), Vec2::splat(50.0));
    assert_eq!(first.visible_bounds(), bounds);

    let document = svg::document(items, viewport, None, &FontDefinitions::default()).unwrap();
    let offsets =
        ["#ff0000", "#0000ff", "#ffffff", "#ffff00"].map(|color| document.find(color).unwrap());
    assert!(offsets.is_sorted());
    assert!(document.contains("<clipPath id=\"c1\">"));
}

#[test]
fn svg_geometry_batches_follow_layer_transforms() {
    use egui::{Stroke, emath::TSTransform};

    let context = Context::default();
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.0));
    let transform = TSTransform::new(Vec2::new(7.0, 11.0), 2.0);
    let center = pos2(20.0, 30.0);
    let mut output = context.run_ui(
        RawInput {
            screen_rect: Some(viewport),
            ..RawInput::default()
        },
        |ui| {
            let painter = ui.painter_at(viewport);
            context.set_transform_layer(painter.layer_id(), transform);
            let mut draw = GeometryPainter::svg(&painter);
            draw.draw(crate::Geometry::circle(
                center,
                5.0,
                Color32::RED,
                Stroke::NONE,
            ));
            draw.finish();
        },
    );
    output.textures_delta.clear();
    let items = record::items(&output.shapes);
    let mut recorded = items.clone();
    let batch = recorded.next().unwrap();
    assert!(recorded.next().is_none());
    assert_eq!(
        batch.visible_bounds(),
        transform * Rect::from_center_size(center, Vec2::splat(10.0))
    );
    let document = svg::document(items, viewport, None, &FontDefinitions::default()).unwrap();
    assert!(document.contains("transform=\"translate(7 11) scale(2)\""));
}
