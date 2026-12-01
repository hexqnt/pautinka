use std::num::NonZeroU16;

use egui::{Color32, Stroke, Vec2};

const MAX_SCREEN_MARGIN: f32 = 128.0;

/// Движущийся рисунок ребра. Направление задаёт `Edge::direction`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum EdgeAnimation {
    Conveyor(ConveyorOptions),
    /// Сдвиг существующего `LinePattern` у однонаправленного ребра.
    DashShift(DashShiftOptions),
    /// Равномерно расположенные круглые частицы.
    Particles(ParticleOptions),
    /// Повторяющиеся пачки частиц с паузой между ними.
    Bursts(BurstOptions),
    /// Повторяющиеся импульсы с затухающим хвостом.
    Pulse(PulseOptions),
}

impl EdgeAnimation {
    /// Запас для `Renderer::edge_screen_margin` с учётом встречных потоков.
    /// Для `DashShift` достаточно запаса исходного штриха и его halo.
    pub fn screen_margin(self) -> f32 {
        match self {
            Self::Conveyor(options) => options.screen_margin(),
            Self::DashShift(_) => 0.0,
            Self::Particles(options) => options.screen_margin(),
            Self::Bursts(options) => options.particle().screen_margin(),
            Self::Pulse(options) => options.screen_margin(),
        }
    }
}

/// Повторяющиеся шевроны. Скорость, размеры и интервалы заданы в экранных пунктах.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConveyorOptions {
    speed: f32,
    spacing: f32,
    marker_size: Vec2,
    stroke: Option<Stroke>,
}

impl ConveyorOptions {
    /// Скорость в пунктах в секунду и размеры должны быть конечными и положительными; шаг — не меньше пункта.
    /// Шеврон со штрихом и смещением должен помещаться в пределах 128 пунктов от оси ребра.
    /// `None` использует цвет основного штриха и толщину 1,8 пункта.
    pub fn new(
        speed: f32,
        spacing: f32,
        marker_size: Vec2,
        stroke: Option<Stroke>,
    ) -> Option<Self> {
        let options = Self {
            speed,
            spacing,
            marker_size,
            stroke,
        };
        (valid_motion(speed, spacing)
            && positive(marker_size.x)
            && positive(marker_size.y)
            && stroke.is_none_or(|stroke| positive(stroke.width))
            && options.screen_margin() <= MAX_SCREEN_MARGIN)
            .then_some(options)
    }

    pub const fn speed(self) -> f32 {
        self.speed
    }

    pub const fn spacing(self) -> f32 {
        self.spacing
    }

    /// Полная длина и ширина шеврона.
    pub const fn marker_size(self) -> Vec2 {
        self.marker_size
    }

    pub const fn stroke(self) -> Option<Stroke> {
        self.stroke
    }

    /// Запас для `Renderer::edge_screen_margin` с учётом встречных потоков.
    pub fn screen_margin(self) -> f32 {
        self.margin(true)
    }

    pub(crate) fn margin(self, both: bool) -> f32 {
        let half = self.marker_size * 0.5;
        half.x.hypot(half.y + self.lane_offset(both))
            + self.resolved_stroke(Color32::BLACK).width * 0.5
    }

    pub(crate) fn lane_offset(self, both: bool) -> f32 {
        if both {
            self.marker_size.y * 0.5 + 2.0
        } else {
            0.0
        }
    }

    pub(crate) fn resolved_stroke(self, color: Color32) -> Stroke {
        self.stroke.unwrap_or_else(|| Stroke::new(1.8, color))
    }
}

impl Default for ConveyorOptions {
    fn default() -> Self {
        Self {
            speed: 48.0,
            spacing: 24.0,
            marker_size: Vec2::splat(7.0),
            stroke: None,
        }
    }
}

/// Скорость сдвига существующего пунктира. Сплошные и двунаправленные рёбра сохраняют статический рисунок.
/// Рисунок с периодом меньше экранного пункта тоже остаётся статичным.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DashShiftOptions {
    speed: f32,
}

impl DashShiftOptions {
    /// Скорость в экранных пунктах в секунду должна быть конечной и положительной.
    pub fn new(speed: f32) -> Option<Self> {
        positive(speed).then_some(Self { speed })
    }

    pub const fn speed(self) -> f32 {
        self.speed
    }
}

impl Default for DashShiftOptions {
    fn default() -> Self {
        Self { speed: 48.0 }
    }
}

/// Движущиеся круглые частицы. Размеры и шаг заданы в экранных пунктах.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleOptions {
    speed: f32,
    spacing: f32,
    diameter: f32,
    color: Option<Color32>,
}

impl ParticleOptions {
    /// Скорость и диаметр должны быть конечными и положительными. Шаг — не меньше пункта.
    /// Частица со смещением должна помещаться в пределах 128 пунктов от оси. `None` наследует цвет ребра.
    pub fn new(speed: f32, spacing: f32, diameter: f32, color: Option<Color32>) -> Option<Self> {
        let options = Self {
            speed,
            spacing,
            diameter,
            color,
        };
        (valid_motion(speed, spacing)
            && positive(diameter)
            && options.screen_margin() <= MAX_SCREEN_MARGIN)
            .then_some(options)
    }

    pub const fn speed(self) -> f32 {
        self.speed
    }

    pub const fn spacing(self) -> f32 {
        self.spacing
    }

    pub const fn diameter(self) -> f32 {
        self.diameter
    }

    pub const fn color(self) -> Option<Color32> {
        self.color
    }

    /// Запас для `Renderer::edge_screen_margin` с учётом встречных потоков.
    pub fn screen_margin(self) -> f32 {
        self.diameter + 2.0
    }
}

impl Default for ParticleOptions {
    fn default() -> Self {
        Self {
            speed: 48.0,
            spacing: 28.0,
            diameter: 4.0,
            color: None,
        }
    }
}

/// Пачки частиц с шагом внутри пачки и отдельным промежутком до следующей.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurstOptions {
    count: NonZeroU16,
    particle: ParticleOptions,
    gap: f32,
}

impl BurstOptions {
    /// `gap` — расстояние от последней частицы до следующей пачки, не меньше экранного пункта.
    pub fn new(count: NonZeroU16, particle: ParticleOptions, gap: f32) -> Option<Self> {
        (gap.is_finite() && gap >= 1.0).then_some(Self {
            count,
            particle,
            gap,
        })
    }

    pub const fn count(self) -> NonZeroU16 {
        self.count
    }
    pub const fn particle(self) -> ParticleOptions {
        self.particle
    }
    pub const fn gap(self) -> f32 {
        self.gap
    }
}

impl Default for BurstOptions {
    fn default() -> Self {
        Self {
            count: NonZeroU16::new(4).unwrap(),
            particle: ParticleOptions {
                spacing: 10.0,
                ..ParticleOptions::default()
            },
            gap: 48.0,
        }
    }
}

/// Импульс вдоль линии с яркой передней частью и затухающим хвостом.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PulseOptions {
    speed: f32,
    spacing: f32,
    tail_length: f32,
    stroke: Option<Stroke>,
}

impl PulseOptions {
    /// Скорость, длина хвоста и толщина должны быть конечными и положительными.
    /// Шаг — не меньше пункта и не меньше длины хвоста. `None` наследует цвет ребра и задаёт толщину 3 пункта.
    pub fn new(speed: f32, spacing: f32, tail_length: f32, stroke: Option<Stroke>) -> Option<Self> {
        let options = Self {
            speed,
            spacing,
            tail_length,
            stroke,
        };
        (valid_motion(speed, spacing)
            && positive(tail_length)
            && tail_length <= spacing
            && stroke.is_none_or(|stroke| positive(stroke.width))
            && options.screen_margin() <= MAX_SCREEN_MARGIN)
            .then_some(options)
    }

    pub const fn speed(self) -> f32 {
        self.speed
    }

    pub const fn spacing(self) -> f32 {
        self.spacing
    }

    pub const fn tail_length(self) -> f32 {
        self.tail_length
    }

    pub const fn stroke(self) -> Option<Stroke> {
        self.stroke
    }

    /// Запас для `Renderer::edge_screen_margin` с учётом встречных потоков.
    pub fn screen_margin(self) -> f32 {
        self.resolved_stroke(Color32::BLACK).width + 2.0
    }

    pub(crate) fn resolved_stroke(self, color: Color32) -> Stroke {
        self.stroke.unwrap_or_else(|| Stroke::new(3.0, color))
    }
}

impl Default for PulseOptions {
    fn default() -> Self {
        Self {
            speed: 48.0,
            spacing: 64.0,
            tail_length: 20.0,
            stroke: None,
        }
    }
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

fn valid_motion(speed: f32, spacing: f32) -> bool {
    positive(speed) && spacing.is_finite() && spacing >= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conveyor_validates_geometry_and_density_before_rendering() {
        let size = Vec2::splat(7.0);
        assert!(ConveyorOptions::new(48.0, 24.0, size, None).is_some());
        assert!(ConveyorOptions::new(0.0, 24.0, size, None).is_none());
        assert!(ConveyorOptions::new(f32::NAN, 24.0, size, None).is_none());
        assert!(ConveyorOptions::new(48.0, 0.25, size, None).is_none());
        assert!(ConveyorOptions::new(48.0, 24.0, Vec2::splat(f32::MAX), None).is_none());
        assert!(
            ConveyorOptions::new(48.0, 24.0, size, Some(Stroke::new(-1.0, Color32::WHITE)))
                .is_none()
        );
    }

    #[test]
    fn dash_particles_and_pulse_options_validate_before_rendering() {
        assert!(DashShiftOptions::new(f32::INFINITY).is_none());
        assert!(DashShiftOptions::new(40.0).is_some());
        assert!(ParticleOptions::new(48.0, 20.0, -1.0, None).is_none());
        assert!(ParticleOptions::new(48.0, 20.0, 127.0, None).is_none());
        assert!(PulseOptions::new(48.0, 20.0, 21.0, None).is_none());
        assert!(PulseOptions::new(48.0, 20.0, 20.0, None).is_some());
    }
}
