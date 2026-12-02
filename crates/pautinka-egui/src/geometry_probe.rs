//! Доступ к командам геометрии для тестов без графического устройства.

use std::sync::LazyLock;

use egui::{Context, Id, Painter, Rect};

use crate::Geometry;

pub(crate) type Probe = fn(&Painter, Rect, Geometry<'_>);

static PROBE_ID: LazyLock<Id> = LazyLock::new(|| Id::unique("pautinka::geometry_probe"));

pub fn install(ctx: &Context, probe: fn(&Painter, Rect, Geometry<'_>)) {
    ctx.data_mut(|data| data.insert_temp(*PROBE_ID, probe));
}

pub(crate) fn get(ctx: &Context) -> Option<Probe> {
    ctx.data(|data| data.get_temp(*PROBE_ID))
}

/// Позволяет измерить подготовку пакетов wgpu без отправки команд на GPU.
pub fn install_for_cpu_profiling(ctx: &Context) {
    crate::wgpu::install_for_cpu_profiling(ctx);
}
