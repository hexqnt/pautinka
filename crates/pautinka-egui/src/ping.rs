use std::time::Duration;

use egui::{Color32, Pos2};

use crate::{Canvas, ElementId, Graph, Selection};

mod paint;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Element(ElementId),
    Point(Pos2),
}

/// Оформление одноразового привлечения внимания; размеры заданы в экранных точках.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PingOptions {
    duration: Duration,
    color: Color32,
    size: f32,
}

impl PingOptions {
    /// `size` — начальный отступ внешнего кольца или рамки от границ цели.
    /// Длительность и размер должны быть положительными, размер — конечным.
    pub fn new(duration: Duration, color: Color32, size: f32) -> Option<Self> {
        (!duration.is_zero() && size.is_finite() && size > 0.0).then_some(Self {
            duration,
            color,
            size,
        })
    }

    pub fn duration(self) -> Duration {
        self.duration
    }

    pub fn color(self) -> Color32 {
        self.color
    }

    pub fn size(self) -> f32 {
        self.size
    }
}

impl Default for PingOptions {
    fn default() -> Self {
        Self {
            duration: Duration::from_secs(1),
            color: Color32::GOLD,
            size: 32.0,
        }
    }
}

pub(super) struct Ping {
    target: Target,
    options: PingOptions,
    started: Option<f64>,
    index: Option<Selection>,
}

impl Ping {
    fn remaining(&mut self, now: f64) -> Option<f32> {
        let elapsed = (now - *self.started.get_or_insert(now)).max(0.0);
        let duration = self.options.duration.as_secs_f64();
        (elapsed < duration).then_some((1.0 - elapsed / duration) as f32)
    }

    fn resolve(&mut self, id: ElementId, graph: &(impl Graph + ?Sized)) -> Option<Selection> {
        self.index = self
            .index
            .filter(|&index| graph.identity(index) == Some(id))
            .or_else(|| graph.resolve(id));
        self.index
    }
}

impl Canvas {
    /// Запускает пинг при следующем `show`, не меняя выбор, фокус и камеру.
    /// Повторный вызов для того же ID перезапускает эффект с текущими `options.ping`.
    /// Отсутствующая или невидимая в текущем viewport цель отменяет пинг.
    /// Видимость проверяется при отрисовке после применения перехода камеры.
    pub fn ping_element(&mut self, element: ElementId) {
        self.push_ping(Target::Element(element), None);
    }

    /// Выбирает элемент, переводит к нему камеру и пингует после перехода при следующем `show`.
    /// Отсутствующий ID не меняет состояние; повторный переход перезапускает пинг.
    pub fn focus_and_ping_id(&mut self, id: ElementId, graph: &(impl Graph + ?Sized)) -> bool {
        if !self.focus_id(id, graph) {
            return false;
        }
        self.push_ping(Target::Element(id), self.selected());
        true
    }

    /// Пингует мировую координату внутри viewport; неконечная позиция игнорируется.
    /// Выход точки за viewport при следующем `show` отменяет эффект.
    pub fn ping_at(&mut self, position: Pos2) {
        if position.is_finite() {
            self.push_ping(Target::Point(position), None);
        }
    }

    /// Отменяет все активные и ожидающие пинги.
    pub fn clear_pings(&mut self) {
        self.pings.clear();
    }

    fn push_ping(&mut self, target: Target, index: Option<Selection>) {
        let ping = Ping {
            target,
            options: self.options.ping,
            started: None,
            index,
        };
        if let Some(previous) = self.pings.iter_mut().find(|ping| ping.target == target) {
            *previous = ping;
        } else {
            self.pings.push(ping);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_starts_on_first_frame_and_expires_at_full_precision() {
        let mut canvas = Canvas::default();
        canvas.ping_at(Pos2::ZERO);
        let ping = &mut canvas.pings[0];
        assert_eq!(ping.remaining(0.0), Some(1.0));
        assert_eq!(ping.remaining(-1.0), Some(1.0));
        assert_eq!(ping.remaining(0.5), Some(0.5));
        assert!(
            ping.remaining(1.0 - f64::EPSILON)
                .is_some_and(|remaining| remaining > 0.0)
        );
        assert_eq!(ping.remaining(1.0), None);
        assert_eq!(ping.remaining(2.0), None);
    }

    #[test]
    fn options_reject_invalid_sizes_and_zero_duration() {
        for size in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
            assert!(PingOptions::new(Duration::from_secs(1), Color32::GOLD, size).is_none());
        }
        assert!(PingOptions::new(Duration::ZERO, Color32::GOLD, 32.0).is_none());
        let options = PingOptions::default();
        assert_eq!(
            PingOptions::new(options.duration(), options.color(), options.size()),
            Some(options)
        );
    }
}
