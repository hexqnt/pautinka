mod clock;
mod morph;
mod options;
mod route;

use std::fmt;

use egui::{Context, Rect};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::{Canvas, EdgeFraction, EdgeId, EdgePath, ElementId, Graph, GraphId, Selection};

pub(crate) use clock::AnimationClock;
pub use clock::PlaybackRate;
pub(crate) use morph::Morph;
pub use options::{
    EdgeProgress, PacketOptions, RevealEasing, RevealOptions, RouteOptions, RouteRepeat, RouteStep,
    TravelDirection, TravelPace, WaveStep,
};
use route::Route;
pub(crate) use route::RouteFrame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackError {
    MissingEdge(EdgeId),
    EmptyPath(EdgeId),
    EmptyRoute,
    InvalidZoom,
    InvalidTime,
}

impl fmt::Display for PlaybackError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingEdge(id) => write!(out, "Edge {} is missing", id.get()),
            Self::EmptyPath(id) => write!(out, "Edge {} has zero path length", id.get()),
            Self::EmptyRoute => out.write_str("The route has no edges"),
            Self::InvalidZoom => out.write_str("Animation requires a finite, positive zoom"),
            Self::InvalidTime => out.write_str("Animation requires finite frame time"),
        }
    }
}

impl std::error::Error for PlaybackError {}

#[derive(Clone, Copy)]
struct Timing {
    start: f64,
    duration: f64,
}

impl Timing {
    fn elapsed(self, time: f64) -> f64 {
        (time - self.start).clamp(0.0, f64::MAX)
    }

    fn progress(self, time: f64) -> f64 {
        (self.elapsed(time) / self.duration).min(1.0)
    }

    fn finished(self, time: f64) -> bool {
        self.elapsed(time) >= self.duration
    }

    fn end(self) -> f64 {
        self.start + self.duration
    }
}

struct Packet {
    timing: Timing,
    direction: TravelDirection,
    options: PacketOptions,
}

#[derive(Clone, Copy)]
pub(crate) struct PacketFrame {
    pub direction: TravelDirection,
    pub options: PacketOptions,
    pub progress: f64,
}

struct Reveal {
    timing: Timing,
    direction: TravelDirection,
    easing: RevealEasing,
}

#[derive(Default)]
pub(crate) struct EdgePlayback {
    packets: SmallVec<[Packet; 2]>,
    reveal: Option<Reveal>,
    morph: Option<Box<Morph>>,
}

impl EdgePlayback {
    pub(crate) fn packets(&self, time: f64) -> impl Iterator<Item = PacketFrame> + '_ {
        self.packets
            .iter()
            .filter(move |packet| packet.timing.start <= time)
            .map(move |packet| PacketFrame {
                direction: packet.direction,
                options: packet.options,
                progress: packet.timing.progress(time),
            })
    }

    pub(crate) fn reveal(&self, time: f64) -> Option<(TravelDirection, f64)> {
        self.reveal
            .as_ref()
            .filter(|reveal| reveal.timing.start <= time)
            .map(|reveal| {
                let progress = reveal.easing.apply(reveal.timing.progress(time));
                (reveal.direction, progress)
            })
    }

    pub(crate) fn morph(&self, time: f64) -> Option<&Morph> {
        self.morph
            .as_deref()
            .filter(|morph| morph.timing.start <= time)
    }
}

/// Данные разовых эффектов, общие для отбора видимых рёбер и отрисовки кадра.
#[derive(Clone, Copy)]
pub(crate) struct PlaybackFrame {
    pub time: f64,
    pub margin: f32,
    pub route: Option<RouteFrame>,
    pub repaint: bool,
    pub morphs: bool,
}

struct PlaybackSchedule {
    first_start: f64,
    margin: f32,
    morphs: bool,
}

pub(crate) struct Playback {
    graph: GraphId,
    topology: u64,
    edges: FxHashMap<EdgeId, EdgePlayback>,
    route: Option<Route>,
}

impl Playback {
    fn new(graph: &(impl Graph + ?Sized)) -> Self {
        Self {
            graph: graph.id(),
            topology: graph.revision().topology(),
            edges: FxHashMap::default(),
            route: None,
        }
    }

    fn active(&self) -> bool {
        !self.edges.is_empty() || self.route.is_some()
    }

    fn schedule(&self, time: f64) -> PlaybackSchedule {
        let mut first_start = f64::INFINITY;
        let mut started = |start: f64| {
            first_start = first_start.min(start);
            start <= time
        };
        let mut margin = self
            .route
            .as_ref()
            .filter(|route| started(route.start()))
            .map_or(0.0, Route::screen_margin);
        let mut morphs = false;
        for edge in self.edges.values() {
            for packet in &edge.packets {
                if started(packet.timing.start) {
                    margin = margin.max(packet.options.diameter() * 0.5);
                }
            }
            if let Some(reveal) = &edge.reveal {
                started(reveal.timing.start);
            }
            if let Some(morph) = &edge.morph {
                morphs |= started(morph.timing.start);
            }
        }
        PlaybackSchedule {
            first_start,
            margin,
            morphs,
        }
    }

    pub(crate) fn edge(&self, id: EdgeId) -> Option<&EdgePlayback> {
        self.edges.get(&id)
    }

    fn synchronize(&mut self, graph: &(impl Graph + ?Sized), time: f64) {
        if self.graph != graph.id() {
            *self = Self::new(graph);
            return;
        }
        let topology = graph.revision().topology();
        if self.topology != topology {
            self.topology = topology;
            self.edges.retain(|&id, edge| {
                if let Ok((index, _)) = find_edge(graph, id) {
                    if let Some(morph) = &mut edge.morph {
                        morph.index = index;
                    }
                    true
                } else {
                    false
                }
            });
            if self
                .route
                .as_mut()
                .is_some_and(|route| !route.resolve_legs(graph))
            {
                self.route = None;
            }
        }
        self.edges.retain(|_, edge| {
            edge.packets.retain(|packet| !packet.timing.finished(time));
            if edge
                .reveal
                .as_ref()
                .is_some_and(|reveal| reveal.timing.finished(time))
            {
                edge.reveal = None;
            }
            if edge
                .morph
                .as_ref()
                .is_some_and(|morph| morph.timing.finished(time))
            {
                edge.morph = None;
            }
            !edge.packets.is_empty() || edge.reveal.is_some() || edge.morph.is_some()
        });
        if self
            .route
            .as_ref()
            .is_some_and(|route| route.finished(time))
        {
            self.route = None;
        }
    }
}

impl Canvas {
    pub(crate) fn prepare_playback(
        &mut self,
        graph: &(impl Graph + ?Sized),
        context: &Context,
    ) -> Option<PlaybackFrame> {
        if !self.playback.as_deref().is_some_and(Playback::active) {
            return None;
        }
        let time = self.edge_playback_time(context).ok()?;
        let repaint = !self.edge_playback_paused();
        let playback = self.playback.as_deref_mut()?;
        playback.synchronize(graph, time);
        if !self.edge_animations_enabled || !playback.active() {
            return None;
        }
        let schedule = playback.schedule(time);
        if schedule.first_start > time {
            if repaint {
                context.request_repaint_after(self.playback_delay(schedule.first_start - time));
            }
            return None;
        }
        Some(PlaybackFrame {
            time,
            margin: schedule.margin,
            route: playback
                .route
                .as_ref()
                .and_then(|route| route.sample(graph, time)),
            repaint,
            morphs: schedule.morphs,
        })
    }

    /// Показывает долю пути поверх ребра. `None` убирает прогресс для этого ID. Учитывайте половину толщины в `edge_screen_margin`.
    pub fn set_edge_progress(&mut self, id: EdgeId, progress: Option<EdgeProgress>) {
        if let Some(progress) = progress.filter(|progress| {
            progress.fraction != EdgeFraction::ZERO && !progress.stroke().is_empty()
        }) {
            self.edge_progress
                .get_or_insert_with(Default::default)
                .insert(id, progress);
        } else if let Some(active) = &mut self.edge_progress {
            active.remove(&id);
            if active.is_empty() {
                self.edge_progress = None;
            }
        }
    }

    /// Интерполирует вид ребра от старого пути к пути в текущем графе.
    /// Выбор и расчёт пересечений используют целевую геометрию. Остальные эффекты ребра уступают место переходу.
    pub fn morph_edge(
        &mut self,
        context: &Context,
        graph: &(impl Graph + ?Sized),
        id: EdgeId,
        from: &EdgePath,
        options: RevealOptions,
    ) -> Result<(), PlaybackError> {
        let start = self.edge_playback_time(context)?;
        let (index, edge) = find_edge(graph, id)?;
        path_length(edge)?;
        let morph = Morph::new(index, from, edge.path, start, options);
        self.playback_for(graph, start)
            .edges
            .entry(id)
            .or_default()
            .morph = Some(Box::new(morph));
        context.request_repaint();
        Ok(())
    }

    pub(crate) fn prepare_visible_morphs(
        &mut self,
        graph: &(impl Graph + ?Sized),
        viewport: Rect,
        frame: PlaybackFrame,
    ) {
        let Some(playback) = &mut self.playback else {
            return;
        };
        let count = self.spatial.visible_edges.len();
        for morph in playback
            .edges
            .values_mut()
            .filter_map(|edge| edge.morph.as_mut())
        {
            if frame.time < morph.timing.start
                || (!self.show_loops && graph.edge(morph.index).is_loop)
            {
                continue;
            }
            let listed = self.spatial.visible_edges[..count]
                .binary_search(&morph.index)
                .is_ok();
            if listed {
                morph.sample(frame.time);
                continue;
            }
            let margin = graph.edge_screen_margin(morph.index).max(frame.margin);
            let bounds = self.camera.rect_to_world(viewport.expand(margin), viewport);
            if bounds.intersects(morph.swept_bounds) {
                morph.sample(frame.time);
                if bounds.intersects(morph.bounds()) {
                    self.spatial.visible_edges.push(morph.index);
                }
            }
        }
        if self.spatial.visible_edges.len() != count {
            self.spatial.visible_edges.sort_unstable();
        }
    }

    /// Посылает один пакет. Несколько пакетов на одном ребре могут двигаться одновременно.
    /// Длительность задаёт режим `PacketOptions::pace`. Экранная скорость использует масштаб на момент запуска.
    pub fn emit_edge_packet(
        &mut self,
        context: &Context,
        graph: &(impl Graph + ?Sized),
        step: RouteStep,
        options: PacketOptions,
    ) -> Result<(), PlaybackError> {
        let start = self.edge_playback_time(context)?;
        let packet = prepare_packet(graph, step, start, options, self.camera.zoom)?;
        self.playback_for(graph, start)
            .edges
            .entry(step.edge)
            .or_default()
            .packets
            .push(packet);
        context.request_repaint();
        Ok(())
    }

    /// Расставляет пакеты по рёбрам с заданными задержками. Ошибка отменяет запуск всей волны.
    pub fn play_edge_wave(
        &mut self,
        context: &Context,
        graph: &(impl Graph + ?Sized),
        steps: impl IntoIterator<Item = WaveStep>,
        options: PacketOptions,
    ) -> Result<(), PlaybackError> {
        let start = self.edge_playback_time(context)?;
        let packets = steps
            .into_iter()
            .map(|item| {
                let when = start + item.delay.as_secs_f64();
                Ok((
                    item.step.edge,
                    prepare_packet(graph, item.step, when, options, self.camera.zoom)?,
                ))
            })
            .collect::<Result<Vec<_>, PlaybackError>>()?;
        if !packets.is_empty() {
            let playback = self.playback_for(graph, start);
            for (id, packet) in packets {
                playback.edges.entry(id).or_default().packets.push(packet);
            }
            context.request_repaint();
        }
        Ok(())
    }

    /// Проявляет ребро от указанного конца. Повторный запуск начинает прорисовку заново.
    pub fn reveal_edge(
        &mut self,
        context: &Context,
        graph: &(impl Graph + ?Sized),
        step: RouteStep,
        options: RevealOptions,
    ) -> Result<(), PlaybackError> {
        let start = self.edge_playback_time(context)?;
        path_length(find_edge(graph, step.edge)?.1)?;
        self.playback_for(graph, start)
            .edges
            .entry(step.edge)
            .or_default()
            .reveal = Some(Reveal {
            timing: Timing {
                start,
                duration: options.duration().as_secs_f64(),
            },
            direction: step.direction,
            easing: options.easing(),
        });
        context.request_repaint();
        Ok(())
    }

    /// Запускает маркер по последовательности рёбер. Подготавливает весь маршрут до замены текущего.
    /// Режим `PacketOptions::pace` задаёт длительность прохода по рёбрам и переходам. Паузы добавляются отдельно.
    /// Между шагами маркер соединяет конечный и начальный порты. При повторе начинает маршрут заново.
    pub fn play_edge_route(
        &mut self,
        context: &Context,
        graph: &(impl Graph + ?Sized),
        steps: impl IntoIterator<Item = RouteStep>,
        options: RouteOptions,
    ) -> Result<(), PlaybackError> {
        let start = self.edge_playback_time(context)?;
        let route = Route::prepare(graph, steps, options, start, self.camera.zoom)?;
        self.playback_for(graph, start).route = Some(route);
        context.request_repaint();
        Ok(())
    }

    /// Останавливает сквозное движение, запущенное через `play_edge_route`.
    pub fn stop_edge_route(&mut self) {
        if let Some(playback) = &mut self.playback {
            playback.route = None;
        }
    }

    fn playback_for(&mut self, graph: &(impl Graph + ?Sized), time: f64) -> &mut Playback {
        let playback = self
            .playback
            .get_or_insert_with(|| Box::new(Playback::new(graph)));
        playback.synchronize(graph, time);
        playback
    }
}

fn frame_time(context: &Context) -> Result<f64, PlaybackError> {
    let time = context.input(|input| input.time);
    time.is_finite()
        .then_some(time)
        .ok_or(PlaybackError::InvalidTime)
}

fn find_edge(
    graph: &(impl Graph + ?Sized),
    id: EdgeId,
) -> Result<(usize, crate::Edge<'_>), PlaybackError> {
    if let Some(Selection::Edge(index)) = graph.resolve(ElementId::Edge(id))
        && index < graph.edge_count()
    {
        let edge = graph.edge(index);
        if edge.id == id {
            return Ok((index, edge));
        }
    }
    Err(PlaybackError::MissingEdge(id))
}

fn path_length(edge: crate::Edge<'_>) -> Result<f64, PlaybackError> {
    let length = f64::from(edge.path.length());
    (length > 0.0)
        .then_some(length)
        .ok_or(PlaybackError::EmptyPath(edge.id))
}

fn prepare_packet(
    graph: &(impl Graph + ?Sized),
    step: RouteStep,
    start: f64,
    options: PacketOptions,
    zoom: f32,
) -> Result<Packet, PlaybackError> {
    let length = path_length(find_edge(graph, step.edge)?.1)?;
    let duration = options.pace().travel(length, zoom)?;
    Ok(Packet {
        timing: Timing { start, duration },
        direction: step.direction,
        options,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn pending_packets_do_not_increase_the_viewport_margin() {
        let packets = [(1.0, 6.0), (3.0, 256.0)].map(|(start, diameter)| Packet {
            timing: Timing {
                start,
                duration: 4.0,
            },
            direction: TravelDirection::Forward,
            options: PacketOptions::new(1.0, diameter, 0.0, None).unwrap(),
        });
        let mut edges = FxHashMap::default();
        edges.insert(
            EdgeId::new(0),
            EdgePlayback {
                packets: SmallVec::from_buf(packets),
                ..EdgePlayback::default()
            },
        );
        let playback = Playback {
            graph: GraphId::fresh(),
            topology: 0,
            edges,
            route: None,
        };
        let waiting = playback.schedule(0.0);
        assert_eq!(waiting.first_start, 1.0);
        assert_eq!(waiting.margin, 0.0);
        assert_eq!(playback.schedule(2.0).margin, 3.0);
        assert_eq!(playback.schedule(3.0).margin, 128.0);
    }

    #[test]
    fn finite_animation_options_and_easing_are_bounded() {
        assert!(RevealOptions::new(Duration::ZERO, RevealEasing::Linear).is_none());
        assert!(PacketOptions::new(48.0, 6.0, f32::INFINITY, None).is_none());
        assert!(PacketOptions::new(48.0, 259.0, 0.0, None).is_none());
        let timing = Timing {
            start: 5.0,
            duration: 2.0,
        };
        assert_eq!(timing.progress(4.0), 0.0);
        assert_eq!(timing.progress(6.0), 0.5);
        assert_eq!(timing.progress(8.0), 1.0);
        assert_eq!(RevealEasing::Smoothstep.apply(0.25), 0.15625);
        assert_eq!(TravelDirection::Reverse.path_fraction(0.25), 0.75);
    }
}
