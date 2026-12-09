use std::assert_matches;

use egui::{Color32, Rect, Vec2, pos2};

use crate::{
    DefaultRenderer, Direction, Edge, EdgeId, EdgePath, GraphId, GraphRevision, Node, NodeId,
    NodeShape, NodeVisual, RenderContext, RouteEndpoints, RoutingMode,
};

use super::*;

struct Diagram {
    id: GraphId,
    paths: Vec<EdgePath>,
    labels: [&'static str; 2],
}

impl Default for Diagram {
    fn default() -> Self {
        Self {
            id: GraphId::fresh(),
            paths: vec![
                EdgePath::try_line(pos2(-50.0, 0.0), pos2(50.0, 0.0)).unwrap(),
                EdgePath::try_line(pos2(0.0, -50.0), pos2(0.0, 50.0)).unwrap(),
                EdgePath::try_quadratic([pos2(-50.0, 0.0), pos2(0.0, 90.0), pos2(50.0, 0.0)])
                    .unwrap(),
                RoutingMode::Curved
                    .route(
                        RouteEndpoints::Loop {
                            position: pos2(50.0, 0.0),
                        },
                        0.0,
                        0,
                    )
                    .unwrap(),
            ],
            labels: ["Насос <A> & B", "Клапан\nValve"],
        }
    }
}

impl Graph for Diagram {
    fn id(&self) -> GraphId {
        self.id
    }
    fn revision(&self) -> GraphRevision {
        GraphRevision::default()
    }
    fn node_count(&self) -> usize {
        self.labels.len()
    }
    fn edge_count(&self) -> usize {
        self.paths.len()
    }
    fn node(&self, index: usize) -> Node<'_> {
        Node::new(
            NodeId::new(index as u64),
            pos2(if index == 0 { -50.0 } else { 50.0 }, 0.0),
            self.labels[index],
        )
    }
    fn edge(&self, index: usize) -> Edge<'_> {
        let mut edge = Edge::new(EdgeId::new(index as u64), &self.paths[index]);
        edge.direction = Direction::Both;
        edge.is_loop = index == 3;
        edge
    }
    fn bounds(&self) -> Rect {
        self.paths.iter().fold(
            Rect::from_min_max(pos2(-50.0, -50.0), pos2(50.0, 50.0)),
            |bounds, path| bounds.union(path.bounds()),
        )
    }
    fn node_shape(&self, index: usize) -> Option<NodeShape> {
        (index == 1).then(|| NodeShape::rectangle(Vec2::new(30.0, 20.0)).unwrap())
    }
}

mod bounds;
mod errors;
mod geometry;
mod labels;
#[cfg(feature = "png")]
mod png;
