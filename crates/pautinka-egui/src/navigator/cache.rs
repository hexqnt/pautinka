mod raster;

use egui::{Context, TextureHandle, TextureOptions, Vec2};

use crate::{Camera, Graph, GraphId, GraphRevision};

use super::Navigator;

#[derive(PartialEq)]
struct Key {
    context: Context,
    graph: GraphId,
    revision: GraphRevision,
    counts: [usize; 3],
    camera: Camera,
    size: Vec2,
    loops: bool,
    pixels_per_point: f32,
    anti_alias: bool,
}

#[derive(Default)]
pub(crate) struct NavigatorCache {
    key: Option<Key>,
    changed_frame: u64,
    texture: Option<TextureHandle>,
}

impl NavigatorCache {
    pub fn texture(
        &mut self,
        context: &Context,
        graph: &(impl Graph + ?Sized),
        navigator: &Navigator,
        loops: bool,
    ) -> Option<&TextureHandle> {
        let frame = context.cumulative_frame_nr();
        let key = Key {
            context: context.clone(),
            graph: graph.id(),
            revision: graph.revision(),
            counts: [graph.node_count(), graph.edge_count(), graph.group_count()],
            camera: navigator.camera,
            size: navigator.thumbnail.size(),
            loops,
            pixels_per_point: context.pixels_per_point(),
            anti_alias: context.tessellation_options(|options| options.feathering),
        };
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.changed_frame = frame;
            self.texture = None;
            context.request_repaint();
        } else if self.texture.is_none() && frame > self.changed_frame {
            // Растеризуем только после неподвижного кадра; анимация сохраняет векторный путь без лишних загрузок текстур.
            self.texture = raster::image(
                graph,
                navigator,
                loops,
                key.pixels_per_point,
                key.anti_alias,
            )
            .map(|image| context.load_texture("pautinka-navigator", image, TextureOptions::LINEAR));
        }
        self.texture.as_ref()
    }
}
