use crate::{EdgeAnimation, EdgeId};

/// Доля пути или цикла.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeFraction(f32);

impl EdgeFraction {
    pub const ZERO: Self = Self(0.0);
    pub const ONE: Self = Self(1.0);

    pub fn new(value: f32) -> Option<Self> {
        (0.0..=1.0).contains(&value).then_some(Self(value))
    }

    pub const fn get(self) -> f32 {
        self.0
    }
}

/// Начальное смещение в долях цикла. Смещение по идентификатору стабильно между кадрами.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum EdgePhase {
    #[default]
    Aligned,
    Offset(EdgeFraction),
    ByEdgeId,
}

impl EdgePhase {
    pub(crate) fn resolve(self, id: EdgeId) -> f64 {
        match self {
            Self::Aligned => 0.0,
            Self::Offset(fraction) => f64::from(fraction.get()),
            Self::ByEdgeId => {
                let mut value = id.get();
                value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                ((value ^ (value >> 31)) >> 11) as f64 / 9_007_199_254_740_992.0
            }
        }
    }
}

/// Отступ и затухание шевронов и частиц у обоих концов ребра, в экранных пунктах.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeEndFade {
    padding: f32,
    length: f32,
}

impl EdgeEndFade {
    pub fn new(padding: f32, length: f32) -> Option<Self> {
        (padding.is_finite() && padding >= 0.0 && length.is_finite() && length >= 0.0)
            .then_some(Self { padding, length })
    }

    pub const fn padding(self) -> f32 {
        self.padding
    }
    pub const fn length(self) -> f32 {
        self.length
    }
}

/// Оформление одного потока или одинаковых встречных потоков.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeTrack {
    pub animation: EdgeAnimation,
    pub phase: EdgePhase,
    pub end_fade: Option<EdgeEndFade>,
}

impl EdgeTrack {
    pub const fn new(animation: EdgeAnimation) -> Self {
        Self {
            animation,
            phase: EdgePhase::Aligned,
            end_fade: None,
        }
    }

    pub(crate) fn marker_fade(self) -> Option<EdgeEndFade> {
        self.end_fade.filter(|fade| {
            (fade.padding() > 0.0 || fade.length() > 0.0)
                && matches!(
                    self.animation,
                    EdgeAnimation::Conveyor(_)
                        | EdgeAnimation::Particles(_)
                        | EdgeAnimation::Bursts(_)
                )
        })
    }
}

/// Настройки потоков для разрешённых моделью направлений.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeMotion {
    Shared(EdgeTrack),
    Directional {
        forward: Option<EdgeTrack>,
        reverse: Option<EdgeTrack>,
    },
}

impl EdgeMotion {
    /// Запас для `Renderer::edge_screen_margin`.
    pub fn screen_margin(self) -> f32 {
        match self {
            Self::Shared(track) => track.animation.screen_margin(),
            Self::Directional { forward, reverse } => forward
                .into_iter()
                .chain(reverse)
                .map(|track| track.animation.screen_margin())
                .fold(0.0, f32::max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_by_id_is_stable_and_stays_within_one_cycle() {
        let phase = EdgePhase::ByEdgeId;
        let id = EdgeId::new(42);
        let offset = phase.resolve(id);
        assert!((0.0..1.0).contains(&offset));
        assert_ne!(offset, phase.resolve(EdgeId::new(43)));
        assert_eq!(offset, phase.resolve(id));
        assert!(EdgeFraction::new(f32::NAN).is_none());
        assert!(EdgeEndFade::new(-1.0, 0.0).is_none());
    }
}
