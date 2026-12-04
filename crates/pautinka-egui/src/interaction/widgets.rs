use egui::{Id, Modifiers, Pos2, Rect, Response, Role, Sense, Ui, WidgetInfo};

use crate::{Camera, Canvas, CanvasEvent, Graph, graph::ResolvedElement};

pub(crate) struct WidgetInput {
    pub pointer: Option<Pos2>,
    pub origin: Option<Pos2>,
    pub modifiers: Modifiers,
    focused: Option<Id>,
    pub accessibility: bool,
    pub blocked: bool,
    pub viewport: Rect,
}

impl WidgetInput {
    pub fn new(ui: &Ui, viewport: Rect, blocked: bool) -> Self {
        let (pointer, origin, modifiers) = ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.press_origin(),
                input.modifiers,
            )
        });
        Self {
            pointer,
            origin,
            modifiers,
            viewport,
            blocked,
            focused: ui.memory(egui::Memory::focused),
            accessibility: ui
                .ctx()
                .accesskit_node_builder(ui.scope_id(), |_| ())
                .is_some(),
        }
    }

    pub fn click_sense(&self, id: Id, hovered: bool, keyboard: bool) -> Sense {
        if hovered || self.accessibility || self.focused == Some(id) {
            Sense::click()
        } else if keyboard {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        }
    }

    pub fn selected_info(
        &self,
        ui: &Ui,
        response: &Response,
        enabled: bool,
        selected: bool,
        label: &str,
    ) {
        response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, label));
        if self.accessibility {
            ui.ctx().accesskit_node_builder(response.id, |builder| {
                builder.set_selected(selected);
            });
        }
    }

    pub fn event_position(&self, response: &Response, camera: Camera, fallback: Pos2) -> Pos2 {
        if synthetic_click(response) {
            fallback
        } else {
            response
                .interact_pointer_pos()
                .map_or(fallback, |point| camera.to_world(point, self.viewport))
        }
    }
}

impl Canvas {
    pub(crate) fn element_clicked(
        &mut self,
        graph: &(impl Graph + ?Sized),
        element: ResolvedElement,
        response: &Response,
        input: &WidgetInput,
        fallback: Pos2,
    ) {
        self.focus_requested = true;
        self.interactive_select(Some(element.index), input.modifiers, graph);
        if self.options.interaction.activation {
            let position = input.event_position(response, self.camera, fallback);
            self.events.push(CanvasEvent::Clicked {
                target: Some(element.id),
                position,
            });
            if synthetic_click(response) {
                self.events.push(CanvasEvent::Activated {
                    element: element.id,
                    position,
                });
            }
        }
        response.ctx.request_repaint();
    }
}

pub(crate) fn synthetic_click(response: &Response) -> bool {
    response.clicked() && !response.clicked_by(egui::PointerButton::Primary)
}
