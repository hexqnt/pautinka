#![doc = include_str!("../README.ru.md")]

use egui::{Color32, Pos2, Vec2};
use rustc_hash::FxHashSet;

use hit::HitKey;
use interaction::{Marquee, NodeDrag};
use selection::SelectionState;
use spatial::SpatialCache;

pub use pautinka_core::{
    Alignment, AlignmentIndex, AlignmentSnap, Anchor, AnchorError, ChangeCoverage, CornerRadius,
    EdgeId, ElementId, ElementIndex as Selection, GeometryChanges, GraphId, GraphRevision,
    GroupFrame, GroupFrameError, GroupId, HitPoint, LoopOptions, NodeId, NodeShape, Port, PortId,
    RibbonLane, RibbonSpacing, RibbonSpacingError, RouteEndpoints, RoutingMode, ShapeError,
    ShapeKind, SnapGrid, SnapGuide, SnapIndex, SnapKind, SnapKinds, SnapOptions, SnapResult,
    SnapTarget, SpatialError,
};

pub use crossings::{
    BridgeSide, CrossingAngle, CrossingMode, CrossingOptions, CrossingOrder, CrossingPoints,
    CrossingSize, EdgeCrossings,
};
pub use spatial::{CanvasStats, PreparedGraph};

pub use events::CanvasEvent;
pub use graph::{Direction, Edge, Graph, Node};
pub use grid::{GridKind, GridOptions, GridSnapMode, draw_grid};
pub use groups::{
    Group, GroupInteraction, GroupState, GroupStyle, GroupVisual, draw_default_group,
};
pub use labels::{LabelBackground, LabelHalo, LabelStyle};
pub use navigator::{NavigatorCorner, NavigatorOptions};
pub use options::{
    CameraOptions, CanvasOptions, DetailLevel, InteractionOptions, LodOptions, ModifierKey,
    NodeInteraction, ZoomRange,
};
pub use ping::PingOptions;
pub use playback::{
    EdgeProgress, PacketOptions, PlaybackError, PlaybackRate, RevealEasing, RevealOptions,
    RouteOptions, RouteRepeat, RouteStep, TravelDirection, TravelPace, WaveStep,
};
pub use render::{
    BurstOptions, ConveyorOptions, DashShiftOptions, DefaultRenderer, EdgeAnimation, EdgeEndFade,
    EdgeFraction, EdgeMotion, EdgePhase, EdgeStyle, EdgeTrack, ElementState, Geometry,
    GeometryPainter, LinePattern, NodeGeometry, NodeStyle, NodeVisual, ParticleOptions,
    PulseOptions, RenderContext, Renderer, draw_default_node,
};
pub use response::{CanvasError, CanvasResponse};

pub use geometry::{Camera, Curve, EdgePath, PathError, PathSample};

mod crossings;
mod events;
#[cfg(feature = "svg")]
pub mod export;
pub mod geometry;
#[doc(hidden)]
#[cfg(feature = "geometry-probe")]
pub mod geometry_probe;
mod graph;
mod grid;
mod groups;
mod hit;
mod interaction;
pub mod labels;
mod navigator;
mod options;
mod paint;
mod ping;
mod playback;
mod render;
mod response;
mod selection;
mod snapping;
mod spatial;
mod ui;
pub mod wgpu;

/// Оформление холста и общие параметры подписей.
#[derive(Clone)]
pub struct Style {
    pub background: Color32,
    pub selection: Color32,
    pub highlight: Color32,
    pub label: LabelStyle,
    pub label_min_zoom: f32,
    pub crossings: CrossingOptions,
    pub accessibility_label: String,
    pub empty_text: String,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            background: Color32::from_rgb(20, 25, 34),
            selection: Color32::WHITE,
            highlight: Color32::GOLD,
            label: LabelStyle::default(),
            label_min_zoom: 1.0,
            crossings: CrossingOptions::default(),
            accessibility_label: "Graph canvas".into(),
            empty_text: "No nodes".into(),
        }
    }
}

/// Состояние интерактивного холста: камера, подписи, видимость петель и выбор.
///
/// Статичный холст не запрашивает непрерывную перерисовку. Для экономного простоя избегайте безусловного `egui::Context::request_repaint`; после внешнего изменения модели обновите версию графа и запросите кадр. Анимации рёбер приостанавливаются через [`Self::set_edge_playback_paused`].
/// Каждый вызов [`Self::show`] заново собирает команды рисования, включая кадры, запрошенные другими виджетами.
pub struct Canvas {
    instance_pool: wgpu::InstancePool,
    label_buffer: labels::LabelBuffer,
    navigator_cache: navigator::NavigatorCache,
    label_cache: Option<Box<labels::LabelCache>>,
    snapping: snapping::SnapCache,
    pub camera: Camera,
    labels: bool,
    show_loops: bool,
    edge_animations_enabled: bool,
    playback: Option<Box<playback::Playback>>,
    edge_progress: Option<Box<rustc_hash::FxHashMap<EdgeId, EdgeProgress>>>,
    animation_clock: Option<playback::AnimationClock>,
    selection: SelectionState,
    spatial: SpatialCache,
    crossings: crossings::CrossingCache,
    bridge_scratch: crossings::BridgeScratch,
    crossing_overrides: std::collections::BTreeMap<EdgeId, EdgeCrossings>,
    marquee: Option<Marquee>,
    focus_requested: bool,
    hovered: Option<ElementId>,
    context_target: Option<ElementId>,
    context_position: Option<Pos2>,
    hit_cache: Option<(HitKey, Option<Selection>)>,
    revision: Option<GraphRevision>,
    highlighted: FxHashSet<ElementId>,
    pings: Vec<ping::Ping>,
    viewport_size: Vec2,
    initial_fit_complete: bool,
    events: Vec<CanvasEvent>,
    notified_selection: u64,
    renderer_key: Option<render::RendererKey>,
    detail: DetailLevel,
    pub options: CanvasOptions,
    drag: Option<NodeDrag>,
    group_drag: Option<groups::GroupDrag>,
    pending_focus: Option<Selection>,
    pub style: Style,
}

impl Canvas {
    /// Восстанавливает подготовленную камеру без начального вписывания документа.
    pub fn set_camera(&mut self, camera: Camera) {
        self.camera = camera;
        self.initial_fit_complete = true;
        self.pending_focus = None;
    }

    /// События последнего вызова `show`; буфер переиспользуется между кадрами.
    pub fn events(&self) -> &[CanvasEvent] {
        &self.events
    }

    /// Подсветка связанных объектов не меняет локальный выбор и положение камеры.
    pub fn set_highlighted(&mut self, elements: impl IntoIterator<Item = ElementId>) {
        self.highlighted.clear();
        self.highlighted.extend(elements);
    }

    pub fn is_highlighted(&self, element: ElementId) -> bool {
        self.highlighted.contains(&element)
    }

    pub fn labels(&self) -> bool {
        self.labels
    }

    pub fn set_labels(&mut self, labels: bool) {
        self.labels = labels;
    }

    pub fn show_loops(&self) -> bool {
        self.show_loops
    }

    pub fn edge_animations_enabled(&self) -> bool {
        self.edge_animations_enabled
    }

    /// Отключает движение на всём холсте. При включении фаза берётся из текущего времени egui.
    pub fn set_edge_animations_enabled(&mut self, enabled: bool) {
        self.edge_animations_enabled = enabled;
    }

    /// Сбрасывает выбор и откладывает вписывание нового графа до следующего кадра.
    /// Вызывать при замене графа другим документом; перестановка элементов сохраняет выбор по ID.
    pub fn reset(&mut self) {
        self.instance_pool = wgpu::InstancePool::default();
        self.label_buffer = labels::LabelBuffer::default();
        self.navigator_cache = navigator::NavigatorCache::default();
        self.label_cache = None;
        self.snapping = snapping::SnapCache::default();
        self.selection.clear();
        self.spatial = SpatialCache::default();
        self.crossings = crossings::CrossingCache::default();
        self.bridge_scratch = crossings::BridgeScratch::default();
        self.crossing_overrides.clear();
        self.playback = None;
        self.edge_progress = None;
        self.animation_clock = None;
        self.revision = None;
        self.highlighted.clear();
        self.pings.clear();
        self.initial_fit_complete = false;
        self.drag = None;
        self.group_drag = None;
        self.marquee = None;
        self.hovered = None;
        self.context_target = None;
        self.context_position = None;
        self.renderer_key = None;
        self.hit_cache = None;
        self.events.clear();
        self.pending_focus = None;
        self.camera.fit = true;
    }

    fn visible_edges<'a>(
        &'a self,
        graph: &'a (impl Graph + ?Sized),
    ) -> impl Iterator<Item = (usize, Edge<'a>)> {
        (0..graph.edge_count())
            .map(|index| (index, graph.edge(index)))
            .filter(|(_, edge)| self.show_loops || !edge.is_loop)
    }
}
impl Default for Canvas {
    fn default() -> Self {
        Self {
            instance_pool: wgpu::InstancePool::default(),
            label_buffer: labels::LabelBuffer::default(),
            navigator_cache: navigator::NavigatorCache::default(),
            label_cache: None,
            snapping: snapping::SnapCache::default(),
            camera: Camera::default(),
            labels: true,
            show_loops: true,
            edge_animations_enabled: true,
            playback: None,
            edge_progress: None,
            animation_clock: None,
            selection: SelectionState::default(),
            spatial: SpatialCache::default(),
            crossings: crossings::CrossingCache::default(),
            bridge_scratch: crossings::BridgeScratch::default(),
            crossing_overrides: std::collections::BTreeMap::new(),
            marquee: None,
            focus_requested: false,
            hovered: None,
            context_target: None,
            context_position: None,
            hit_cache: None,
            revision: None,
            highlighted: FxHashSet::default(),
            pings: Vec::new(),
            viewport_size: Vec2::ZERO,
            initial_fit_complete: false,
            events: Vec::with_capacity(4),
            notified_selection: 0,
            renderer_key: None,
            detail: DetailLevel::Full,
            options: CanvasOptions::default(),
            drag: None,
            group_drag: None,
            pending_focus: None,
            style: Style::default(),
        }
    }
}
