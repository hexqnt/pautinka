use std::time::Duration;

use egui::{Color32, Stroke};

use crate::{EdgeFraction, EdgeId};

use super::PlaybackError;

/// Направление отдельного прохода по пути ребра.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TravelDirection {
    #[default]
    Forward,
    Reverse,
}

impl TravelDirection {
    pub(crate) fn path_fraction(self, progress: f64) -> f64 {
        match self {
            Self::Forward => progress,
            Self::Reverse => 1.0 - progress,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    Screen(f32),
    World(f32),
    Duration(Duration),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RevealEasing {
    Linear,
    #[default]
    Smoothstep,
}

impl RevealEasing {
    pub(super) fn apply(self, t: f64) -> f64 {
        match self {
            Self::Linear => t,
            Self::Smoothstep => t * t * (3.0 - 2.0 * t),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteRepeat {
    #[default]
    Once,
    Loop,
}

/// Ребро и направление прохода. Порядок шагов маршрута задаёт приложение.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteStep {
    pub edge: EdgeId,
    pub direction: TravelDirection,
}

impl RouteStep {
    pub const fn new(edge: EdgeId, direction: TravelDirection) -> Self {
        Self { edge, direction }
    }
}

/// Оформление разового пакета. Размеры задаются в экранных пунктах. Нулевая длина хвоста оставляет круглую точку.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PacketOptions {
    speed: f32,
    pace: Option<TravelPace>,
    diameter: f32,
    tail_length: f32,
    color: Option<Color32>,
}

impl PacketOptions {
    /// Скорость в пунктах в секунду и диаметр должны быть конечными и положительными.
    /// Диаметр не превышает 256 пунктов. `None` наследует цвет ребра.
    pub fn new(
        speed: f32,
        diameter: f32,
        tail_length: f32,
        color: Option<Color32>,
    ) -> Option<Self> {
        (speed.is_finite()
            && speed > 0.0
            && diameter > 0.0
            && diameter <= 256.0
            && tail_length.is_finite()
            && tail_length >= 0.0)
            .then_some(Self {
                speed,
                pace: None,
                diameter,
                tail_length,
                color,
            })
    }

    /// Скорость из конструктора. При заданном режиме прохода используется `pace()`.
    pub const fn speed(self) -> f32 {
        self.speed
    }

    pub const fn with_pace(mut self, pace: TravelPace) -> Self {
        self.pace = Some(pace);
        self
    }

    pub const fn pace(self) -> TravelPace {
        match self.pace {
            Some(pace) => pace,
            None => TravelPace(Pace::Screen(self.speed)),
        }
    }
    pub const fn diameter(self) -> f32 {
        self.diameter
    }
    pub const fn tail_length(self) -> f32 {
        self.tail_length
    }
    pub const fn color(self) -> Option<Color32> {
        self.color
    }
}

impl Default for PacketOptions {
    fn default() -> Self {
        Self {
            speed: 96.0,
            pace: None,
            diameter: 6.0,
            tail_length: 18.0,
            color: None,
        }
    }
}

/// Способ задания времени прохода. Фиксированная длительность маршрута задаётся без пауз.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelPace(Pace);

impl TravelPace {
    pub fn screen(points_per_second: f32) -> Option<Self> {
        positive_rate(points_per_second).then_some(Self(Pace::Screen(points_per_second)))
    }

    pub fn world(units_per_second: f32) -> Option<Self> {
        positive_rate(units_per_second).then_some(Self(Pace::World(units_per_second)))
    }

    pub fn duration(duration: Duration) -> Option<Self> {
        (!duration.is_zero()).then_some(Self(Pace::Duration(duration)))
    }

    pub(super) fn travel(self, length: f64, zoom: f32) -> Result<f64, PlaybackError> {
        match self.0 {
            Pace::Screen(speed) if positive_rate(zoom) => {
                Ok(length * f64::from(zoom) / f64::from(speed))
            }
            Pace::Screen(_) => Err(PlaybackError::InvalidZoom),
            Pace::World(speed) => Ok(length / f64::from(speed)),
            Pace::Duration(duration) => Ok(duration.as_secs_f64()),
        }
    }
}

/// Проход пакета по ребру с задержкой от запуска волны.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaveStep {
    pub step: RouteStep,
    pub delay: Duration,
}

impl WaveStep {
    pub const fn new(step: RouteStep, delay: Duration) -> Self {
        Self { step, delay }
    }
}

/// Цветная часть ребра, управляемая прогрессом операции.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeProgress {
    pub fraction: EdgeFraction,
    pub direction: TravelDirection,
    stroke: Stroke,
}

impl EdgeProgress {
    pub fn new(fraction: EdgeFraction, direction: TravelDirection, stroke: Stroke) -> Option<Self> {
        (stroke.width > 0.0 && stroke.width <= 256.0).then_some(Self {
            fraction,
            direction,
            stroke,
        })
    }

    pub const fn stroke(self) -> Stroke {
        self.stroke
    }
}

/// Длительность и плавность появления ребра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevealOptions {
    duration: Duration,
    easing: RevealEasing,
}

impl RevealOptions {
    pub fn new(duration: Duration, easing: RevealEasing) -> Option<Self> {
        (!duration.is_zero()).then_some(Self { duration, easing })
    }

    pub const fn duration(self) -> Duration {
        self.duration
    }
    pub const fn easing(self) -> RevealEasing {
        self.easing
    }
}

impl Default for RevealOptions {
    fn default() -> Self {
        Self {
            duration: Duration::from_millis(650),
            easing: RevealEasing::Smoothstep,
        }
    }
}

/// Пауза применяется между соседними шагами, а при повторе также перед новым кругом.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteOptions {
    pub packet: PacketOptions,
    pub pause: Duration,
    pub repeat: RouteRepeat,
}

impl Default for RouteOptions {
    fn default() -> Self {
        Self {
            packet: PacketOptions {
                tail_length: 0.0,
                ..PacketOptions::default()
            },
            pause: Duration::from_millis(250),
            repeat: RouteRepeat::Once,
        }
    }
}
pub(super) fn positive_rate(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

