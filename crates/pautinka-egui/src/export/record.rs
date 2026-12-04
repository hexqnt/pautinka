use std::sync::Arc;

use egui::{
    PaintCallback, Painter, Rect, Shape,
    emath::TSTransform,
    epaint::{ClippedShape, TextShape},
    layers::ShapeIdx,
};

use crate::Geometry;

use super::svg;

pub(super) enum Content<'a> {
    Geometry(&'a Fragment, TSTransform),
    Text(&'a TextShape),
    Unsupported,
}

pub(crate) struct SvgPainter<'a> {
    painter: &'a Painter,
    open: Option<Run>,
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
                valid: true,
            },
        });
        let fragment = &mut run.fragment;
        if let Ok(bounds) = svg::geometry(&mut fragment.content, geometry, self.painter.opacity()) {
            fragment.bounds |= bounds;
        } else {
            fragment.valid = false;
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
struct Run {
    index: ShapeIdx,
    fragment: Fragment,
}

/// SVG-фрагмент сохраняется на позиции пакета в слое egui между подписями.
pub(super) struct Fragment {
    pub(super) content: String,
    pub(super) bounds: Rect,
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

impl Item<'_> {
    pub(super) fn visible_bounds(&self) -> Rect {
        let bounds = match self.content {
            Content::Geometry(fragment, transform) => transform * fragment.bounds,
            Content::Text(text) => text.visual_bounding_rect(),
            Content::Unsupported => Rect::NOTHING,
        };
        bounds.intersect(self.clip)
    }
}

pub(super) fn items(shapes: &[ClippedShape]) -> impl Iterator<Item = Item<'_>> + Clone {
    shapes.iter().filter_map(|clipped| {
        let content = match &clipped.shape {
            Shape::Noop => return None,
            Shape::Text(text) => Content::Text(text),
            shape => Fragment::get(shape).map_or(Content::Unsupported, |(fragment, transform)| {
                Content::Geometry(fragment, transform)
            }),
        };
        Some(Item {
            clip: clipped.clip_rect,
            content,
        })
    })
}

