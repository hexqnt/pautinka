use std::sync::Arc;

use egui::{
    PaintCallback, Painter, Rect, Shape, emath::TSTransform, epaint::ClippedShape, layers::ShapeIdx,
};

use crate::Geometry;

use super::svg;

pub(crate) struct SvgPainter<'a> {
    painter: &'a Painter,
    open: Option<Run>,
}

struct Run {
    index: ShapeIdx,
    fragment: Fragment,
}

/// SVG-фрагмент сохраняется на позиции пакета в слое egui между подписями и пользовательскими фигурами.
pub(super) struct Fragment {
    pub(super) content: String,
    pub(super) bounds: Rect,
    pub(super) len: usize,
    pub(super) valid: bool,
    clip: Rect,
}

impl Fragment {
    fn get(shape: &Shape) -> Option<(&Self, TSTransform)> {
        let Shape::Callback(callback) = shape else {
            return None;
        };
        let fragment = callback.callback.downcast_ref::<Self>()?;
        let transform = if callback.rect == fragment.clip {
            TSTransform::IDENTITY
        } else {
            let axis = usize::from(fragment.clip.height() > fragment.clip.width());
            let scale = callback.rect.size()[axis] / fragment.clip.size()[axis];
            TSTransform::new(callback.rect.min - fragment.clip.min * scale, scale)
        };
        Some((fragment, transform))
    }
}

pub(super) struct Item<'a> {
    pub(super) clip: Rect,
    pub(super) content: Content<'a>,
}

pub(super) enum Content<'a> {
    Geometry(&'a Fragment, TSTransform),
    Egui(&'a Shape),
}

impl Item<'_> {
    pub(super) fn visible_bounds(&self) -> Rect {
        let bounds = match self.content {
            Content::Geometry(fragment, transform) => transform * fragment.bounds,
            Content::Egui(shape) => shape.visual_bounding_rect(),
        };
        bounds.intersect(self.clip)
    }

    pub(super) fn shape_count(&self) -> usize {
        match self.content {
            Content::Geometry(fragment, _) => fragment.len,
            Content::Egui(_) => 1,
        }
    }
}

pub(super) fn items(shapes: &[ClippedShape]) -> impl Iterator<Item = Item<'_>> + Clone {
    shapes.iter().map(|clipped| {
        let content = match Fragment::get(&clipped.shape) {
            Some((fragment, transform)) => Content::Geometry(fragment, transform),
            None => Content::Egui(&clipped.shape),
        };
        Item {
            clip: clipped.clip_rect,
            content,
        }
    })
}

impl<'a> SvgPainter<'a> {
    pub(crate) const fn new(painter: &'a Painter) -> Self {
        Self {
            painter,
            open: None,
        }
    }

    pub(crate) fn draw(&mut self, clip: Rect, geometry: Geometry<'_>) {
        if !clip.is_positive() || self.painter.opacity() == 0.0 {
            return;
        }
        if self
            .open
            .as_ref()
            .is_some_and(|run| run.fragment.clip != clip)
        {
            self.flush();
        }
        let run = self.open.get_or_insert_with(|| Run {
            index: self.painter.add(Shape::Noop),
            fragment: Fragment {
                content: String::new(),
                bounds: Rect::NOTHING,
                clip,
                len: 0,
                valid: true,
            },
        });
        let fragment = &mut run.fragment;
        fragment.len += 1;
        if let Ok(bounds) = svg::geometry(&mut fragment.content, geometry, self.painter.opacity()) {
            fragment.bounds |= bounds;
        } else {
            fragment.valid = false;
        }
    }

    pub(crate) fn flush_if_interleaved(&mut self) {
        if let Some(run) = &self.open
            && self.painter.ctx().graphics(|layers| {
                layers
                    .get(self.painter.layer_id())
                    .is_some_and(|list| list.next_idx().0 > run.index.0 + 1)
            })
        {
            self.flush();
        }
    }

    pub(crate) fn flush(&mut self) {
        if let Some(run) = self.open.take() {
            let painter = self.painter.with_clip_rect(run.fragment.clip);
            painter.set(
                run.index,
                PaintCallback {
                    rect: run.fragment.clip,
                    callback: Arc::new(run.fragment),
                },
            );
        }
    }
}
