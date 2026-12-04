use egui::Pos2;

use crate::{Edge, EdgeId, Graph};

use super::{
    PacketFrame, PacketOptions, PlaybackError, RouteOptions, RouteRepeat, RouteStep, Timing,
    TravelDirection, find_edge, path_length,
};

#[derive(Clone, Copy)]
pub(crate) enum RouteFrame {
    Edge(EdgeId, PacketFrame),
    Transfer {
        edge_index: usize,
        position: Pos2,
        options: PacketOptions,
    },
}

struct Leg {
    step: RouteStep,
    edge_index: usize,
    travel: Timing,
    transfer: Option<Timing>,
    end: f64,
}

pub(super) struct Route {
    legs: Vec<Leg>,
    clock: Timing,
    options: RouteOptions,
}

impl Route {
    pub(super) fn prepare(
        graph: &(impl Graph + ?Sized),
        steps: impl IntoIterator<Item = RouteStep>,
        options: RouteOptions,
        start: f64,
        zoom: f32,
    ) -> Result<Self, PlaybackError> {
        let pause = options.pause.as_secs_f64();
        let steps = steps.into_iter();
        let mut legs: Vec<Leg> = Vec::with_capacity(steps.size_hint().0);
        let mut previous_end = None;
        let mut total_length = 0.0;
        for step in steps {
            let (edge_index, edge) = find_edge(graph, step.edge)?;
            let length = path_length(edge)?;
            let [from, to] = endpoints(edge, step.direction);
            if let Some((leg, previous_end)) = legs.last_mut().zip(previous_end) {
                let transfer_length = distance(previous_end, from);
                total_length += transfer_length;
                leg.transfer = (transfer_length > 0.0).then_some(Timing {
                    start: 0.0,
                    duration: transfer_length,
                });
            }
            total_length += length;
            legs.push(Leg {
                step,
                edge_index,
                travel: Timing {
                    start: 0.0,
                    duration: length,
                },
                transfer: None,
                end: 0.0,
            });
            previous_end = Some(to);
        }
        if legs.is_empty() {
            return Err(PlaybackError::EmptyRoute);
        }
        let scale = options.packet.pace().travel(total_length, zoom)? / total_length;
        let mut cursor = 0.0;
        let last = legs.len() - 1;
        // Переводим длины в интервалы после расчёта общей длительности.
        for (index, leg) in legs.iter_mut().enumerate() {
            leg.travel.start = cursor;
            leg.travel.duration *= scale;
            cursor = leg.travel.end();
            if index != last || options.repeat == RouteRepeat::Loop {
                cursor += pause;
            }
            if let Some(transfer) = &mut leg.transfer {
                transfer.start = cursor;
                transfer.duration *= scale;
                cursor = transfer.end();
            }
            leg.end = cursor;
        }
        Ok(Self {
            legs,
            clock: Timing {
                start,
                duration: cursor,
            },
            options,
        })
    }

    pub(super) fn sample(&self, graph: &(impl Graph + ?Sized), time: f64) -> Option<RouteFrame> {
        if time < self.clock.start {
            return None;
        }
        let elapsed = self.clock.elapsed(time);
        let elapsed = match self.options.repeat {
            RouteRepeat::Once => elapsed,
            RouteRepeat::Loop => elapsed.rem_euclid(self.clock.duration),
        };
        let index = self.legs.partition_point(|leg| leg.end <= elapsed);
        let leg = self.legs.get(index)?;
        if let Some(transfer) = leg.transfer.filter(|transfer| elapsed >= transfer.start) {
            let next = self.legs.get(index + 1)?;
            let [_, from] = endpoints(graph.edge(leg.edge_index), leg.step.direction);
            let [to, _] = endpoints(graph.edge(next.edge_index), next.step.direction);
            return Some(RouteFrame::Transfer {
                edge_index: leg.edge_index,
                position: from.lerp(to, transfer.progress(elapsed) as f32),
                options: self.options.packet,
            });
        }
        Some(RouteFrame::Edge(
            leg.step.edge,
            PacketFrame {
                direction: leg.step.direction,
                options: self.options.packet,
                progress: leg.travel.progress(elapsed),
            },
        ))
    }

    pub(super) fn finished(&self, time: f64) -> bool {
        self.options.repeat == RouteRepeat::Once && self.clock.finished(time)
    }

    pub(super) fn start(&self) -> f64 {
        self.clock.start
    }

    pub(super) fn screen_margin(&self) -> f32 {
        self.options.packet.diameter() * 0.5
    }

    pub(super) fn resolve_legs(&mut self, graph: &(impl Graph + ?Sized)) -> bool {
        self.legs.iter_mut().all(|leg| {
            if let Ok((index, _)) = find_edge(graph, leg.step.edge) {
                leg.edge_index = index;
                true
            } else {
                false
            }
        })
    }
}

fn endpoints(edge: Edge<'_>, direction: TravelDirection) -> [Pos2; 2] {
    let points = edge.path.points();
    let first = points[0];
    let last = points[points.len() - 1];
    match direction {
        TravelDirection::Forward => [first, last],
        TravelDirection::Reverse => [last, first],
    }
}

fn distance(a: Pos2, b: Pos2) -> f64 {
    (f64::from(a.x) - f64::from(b.x)).hypot(f64::from(a.y) - f64::from(b.y))
}
