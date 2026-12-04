use std::time::Duration;

use egui::Context;

use crate::Canvas;

use super::{PlaybackError, frame_time, options::positive_rate};

/// Множитель хода времени анимации.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackRate(f32);

impl PlaybackRate {
    pub fn new(rate: f32) -> Option<Self> {
        positive_rate(rate).then_some(Self(rate))
    }

    pub const fn get(self) -> f32 {
        self.0
    }
}

impl Default for PlaybackRate {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AnimationClock {
    anchor: f64,
    time: f64,
    rate: PlaybackRate,
    paused: bool,
}

impl AnimationClock {
    fn from_time(time: f64) -> Self {
        Self {
            anchor: time,
            time,
            rate: PlaybackRate::default(),
            paused: false,
        }
    }

    fn at(self, real: f64) -> f64 {
        if self.paused {
            self.time
        } else {
            (self.time + (real - self.anchor).max(0.0) * f64::from(self.rate.get())).min(f64::MAX)
        }
    }

    fn at_anchor(mut self, real: f64) -> Self {
        self.time = self.at(real);
        self.anchor = real;
        self
    }
}

impl Canvas {
    pub fn edge_playback_time(&self, context: &Context) -> Result<f64, PlaybackError> {
        let time = frame_time(context)?;
        Ok(self.animation_clock.map_or(time, |clock| clock.at(time)))
    }

    pub fn edge_playback_paused(&self) -> bool {
        self.animation_clock.is_some_and(|clock| clock.paused)
    }

    /// При продолжении сохраняет текущую фазу.
    pub fn set_edge_playback_paused(
        &mut self,
        context: &Context,
        paused: bool,
    ) -> Result<(), PlaybackError> {
        if self.edge_playback_paused() == paused {
            return Ok(());
        }
        let mut clock = self.clock_at(context)?;
        clock.paused = paused;
        self.animation_clock = Some(clock);
        context.request_repaint();
        Ok(())
    }

    pub fn set_edge_playback_rate(
        &mut self,
        context: &Context,
        rate: PlaybackRate,
    ) -> Result<(), PlaybackError> {
        if self
            .animation_clock
            .map_or_else(PlaybackRate::default, |clock| clock.rate)
            == rate
        {
            return Ok(());
        }
        let mut clock = self.clock_at(context)?;
        clock.rate = rate;
        self.animation_clock = Some(clock);
        context.request_repaint();
        Ok(())
    }

    /// Перематывает циклические эффекты и текущие запуски на абсолютное время анимации в секундах. Завершившиеся запуски удаляются.
    pub fn seek_edge_playback(
        &mut self,
        context: &Context,
        time: f64,
    ) -> Result<(), PlaybackError> {
        if !time.is_finite() {
            return Err(PlaybackError::InvalidTime);
        }
        let mut clock = self.clock_at(context)?;
        clock.time = time;
        self.animation_clock = Some(clock);
        context.request_repaint();
        Ok(())
    }

    fn clock_at(&self, context: &Context) -> Result<AnimationClock, PlaybackError> {
        let real = frame_time(context)?;
        Ok(self.animation_clock.map_or_else(
            || AnimationClock::from_time(real),
            |clock| clock.at_anchor(real),
        ))
    }

    pub(super) fn playback_delay(&self, delay: f64) -> Duration {
        // Ограничиваем один интервал ожидания, чтобы он помещался в таймер платформы.
        const MAX_DELAY_SECONDS: f64 = 86_400.0;
        let rate = self
            .animation_clock
            .map_or(1.0, |clock| f64::from(clock.rate.get()));
        Duration::from_secs_f64((delay / rate).min(MAX_DELAY_SECONDS))
    }
}
