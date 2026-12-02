use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use pautinka::egui::{
    Canvas, DefaultRenderer, Edge, EdgeId, ElementId, Geometry, GeometryPainter, Graph, GraphId,
    GraphRevision, Node, NodeId, NodeVisual, PreparedGraph, RenderContext, Renderer, Style,
    export::{ExportOptions, Exporter},
};
use pautinka::{EdgePath, NodeShape, pos2};

struct Model {
    id: GraphId,
    path: EdgePath,
    shape: NodeShape,
}
impl Graph for Model {
    fn id(&self) -> GraphId {
        self.id
    }
    fn revision(&self) -> GraphRevision {
        GraphRevision::default()
    }
    fn node_count(&self) -> usize {
        2
    }
    fn edge_count(&self) -> usize {
        1
    }
    fn node(&self, index: usize) -> Node<'_> {
        Node::new(
            NodeId::new([20, 60][index]),
            [pos2(-100.0, 0.0), pos2(100.0, 0.0)][index],
            ["Source", "Consumer"][index],
        )
    }
    fn node_shape(&self, _: usize) -> Option<NodeShape> {
        Some(self.shape)
    }
    fn edge(&self, _: usize) -> Edge<'_> {
        Edge::new(EdgeId::new(100), &self.path)
    }
    fn bounds(&self) -> Rect {
        Rect::from_min_max(pos2(-120.0, -10.0), pos2(120.0, 10.0))
    }
}
struct Symbols;
impl Renderer for Symbols {
    fn draw_node(
        &self,
        context: &RenderContext<'_>,
        draw: &mut GeometryPainter<'_>,
        node: Node<'_>,
        visual: &NodeVisual,
    ) {
        DefaultRenderer.draw_node(context, draw, node, visual);
        draw.draw(Geometry::circle(
            visual.rect.center(),
            2.0,
            Color32::GREEN,
            Stroke::NONE,
        ));
    }
}
fn prepare_model(shape: NodeShape, path: EdgePath) -> (Model, PreparedGraph) {
    let model = Model {
        id: GraphId::fresh(),
        path,
        shape,
    };
    let renderer: &dyn Renderer = &Symbols;
    let prepared = PreparedGraph::new_with(&model, renderer).unwrap();
    (model, prepared)
}
pub fn run(shape: NodeShape, path: EdgePath) {
    #[cfg(not(target_arch = "wasm32"))]
    let (model, prepared) = std::thread::spawn(move || prepare_model(shape, path))
        .join()
        .unwrap();
    #[cfg(target_arch = "wasm32")]
    let (model, prepared) = prepare_model(shape, path);
    let mut canvas = Canvas::default();
    let renderer: &dyn Renderer = &Symbols;
    assert!(canvas.install_prepared_with(prepared, &model, renderer));
    let rebuilds = canvas.stats().rebuilds;
    assert!(canvas.select_id(Some(ElementId::Node(NodeId::new(20))), &model));
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let point = pos2(10.0, 20.0);
    assert!(
        canvas
            .camera
            .to_world(canvas.camera.to_screen(point, viewport), viewport)
            .distance(point)
            < 0.001
    );
    let graph: &dyn Graph = &model;
    let svg = Exporter::default()
        .svg(
            graph,
            renderer,
            &Style::default(),
            &ExportOptions::default(),
        )
        .unwrap();
    assert!(svg.contains("<circle") && svg.contains("#00ff00"));
    assert_eq!(canvas.stats().rebuilds, rebuilds);
    assert_eq!(canvas.selected_id(), Some(ElementId::Node(NodeId::new(20))));
    println!("Independent Pautinka consumer passed");
}
