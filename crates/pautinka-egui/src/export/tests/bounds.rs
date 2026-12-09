use super::*;

#[cfg(feature = "png")]
#[test]
fn full_export_fits_labels_and_padding_and_loop_toggle_changes_content() {
    let exporter = Exporter::default();
    let graph = Diagram::default();
    let style = Style {
        background: Color32::from_rgb(21, 43, 65),
        ..Style::default()
    };
    let render = |options: &ExportOptions| {
        let svg = exporter
            .svg(&graph, &DefaultRenderer, &style, options)
            .unwrap();
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
        (svg, tree.size())
    };
    let (all, size) = render(&ExportOptions::new(1.0, 0.0).unwrap());
    let (_, padded) = render(&ExportOptions::new(1.0, 8.0).unwrap());
    assert!((padded.width() - size.width() - 16.0).abs() < 0.001);
    assert!((padded.height() - size.height() - 16.0).abs() < 0.001);
    assert!(all.contains("#152b41"));
    let (no_loops, _) = render(&ExportOptions::default().with_loops(false));
    assert!(!no_loops.contains(" C"));
    let (_, no_labels) = render(&ExportOptions::new(1.0, 0.0).unwrap().with_labels(false));
    assert!(size.width() > no_labels.width());
}

#[test]
fn empty_diagram_exports_without_ui_placeholder() {
    struct Empty;
    impl Graph for Empty {
        fn id(&self) -> GraphId {
            GraphId::fresh()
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
            unreachable!()
        }
        fn edge(&self, _: usize) -> Edge<'_> {
            unreachable!()
        }
        fn bounds(&self) -> Rect {
            Rect::ZERO
        }
    }
    let svg = Exporter::default()
        .svg(
            &Empty,
            &DefaultRenderer,
            &Style::default(),
            &ExportOptions::default().with_background(None),
        )
        .unwrap();
    assert!(!svg.contains("<path"));
    assert!(!svg.contains("No nodes"));
    assert!(!svg.contains("<rect"));
}

#[test]
fn a_node_at_large_absolute_coordinates_has_finite_export_bounds() {
    struct SingleNode {
        id: GraphId,
        position: egui::Pos2,
    }
    impl Graph for SingleNode {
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
            Node::new(NodeId::new(0), self.position, "Node")
        }
        fn edge(&self, _: usize) -> Edge<'_> {
            unreachable!()
        }
        fn bounds(&self) -> Rect {
            Rect::from_min_max(self.position, self.position)
        }
    }
    let exporter = Exporter::default();
    for coordinate in [2.0e38, -2.0e38, f32::from_bits(1)] {
        let graph = SingleNode {
            id: GraphId::fresh(),
            position: pos2(coordinate, coordinate),
        };
        let svg = exporter
            .svg(
                &graph,
                &DefaultRenderer,
                &Style::default(),
                &ExportOptions::default(),
            )
            .unwrap();
        assert!(svg.contains("<circle"));
        assert!(!svg.contains("NaN"));
        assert!(!svg.contains("inf"));
    }
}
