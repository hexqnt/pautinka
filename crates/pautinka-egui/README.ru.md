# pautinka-egui

[English](README.md) · [Русский](README.ru.md)

Интерактивный холст `egui` для сетевых схем. Реализуйте `Graph` для своих данных: виджет заимствует подписи и пути, а приложение управляет расположением элементов, маршрутами и историей изменений. Общая геометрия и маршрутизация находятся в [pautinka-core](../pautinka-core).

## Начало работы

Холст требует wgpu. Для приложения на `eframe` подключите следующие зависимости.

```sh
cargo add pautinka-egui
cargo add egui@0.38
cargo add eframe@0.38 --no-default-features --features wgpu,wayland,x11
```

Используйте совместимую ветку `egui` и `eframe`, указанную в [зависимостях workspace Pautinka](../../Cargo.toml).

Выберите `eframe::Renderer::Wgpu` в `NativeOptions` или `WebOptions` и настройте холст при создании приложения до первого кадра.

```rust
# fn configure_canvas(cc: &eframe::CreationContext<'_>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
let state = cc.wgpu_render_state.as_ref().ok_or("Expected the wgpu render state")?;
pautinka_egui::wgpu::install_default(&cc.egui_ctx, state);
# Ok(())
# }
```

Храните `Canvas` между кадрами и готовьте маршруты при изменении данных.

```rust
use pautinka_egui::{Canvas, Graph, InteractionOptions};

fn network_ui(ui: &mut egui::Ui, canvas: &mut Canvas, graph: &dyn Graph) {
    canvas.options.interaction = InteractionOptions::read_only();
    if let Err(error) = canvas.try_show(ui, graph) {
        eprintln!("Cannot display network: {error}");
    }
}
```

## Возможности и примеры

Выделение, перетаскивание, вложенные группы, собственная отрисовка, подписи, анимации рёбер, разрывы и мостики, мини-карта, сетка и привязки. Выбор и отсечение используют обновляемые пространственные кеши; экспорт SVG/PNG работает без окна и GPU.

Запуск примера: `cargo run -p pautinka-egui --example <name>`.

| Пример | Что показывает |
| --- | --- |
| [basic](examples/basic.rs) | Маршрутизация и управление камерой |
| [custom](examples/custom.rs) | Условные обозначения, порты и оформление соединений |
| [shapes](examples/shapes.rs) | Формы узлов и соединения по контуру |
| [editing](examples/editing.rs) | Перемещение выбранных узлов, отмена и Undo |
| [petgraph](examples/petgraph.rs) | Адаптер неплотного `StableDiGraph` |
| [groups](examples/groups.rs) | Вложенные группы, перемещение и свёрнутые представления |
| [labels](examples/labels.rs) | Автоматическое размещение подписей |

Перетаскивание фона перемещает камеру, колесо или pinch меняет масштаб, двойной щелчок или Home вписывает граф. Ctrl/Command + щелчок переключает выбор, Shift + перетаскивание выделяет область. Стрелки переключают объекты, Ctrl/Command + A выбирает всё, F фокусирует выбор, Escape отменяет жест или снимает выбор.

## Интеграция

- `Graph` использует плотные индексы и стабильные ID. Увеличивайте версию топологии при добавлении, удалении и перестановке элементов, геометрии — при изменении координат, маршрутов и границ, оформления — при визуальных изменениях без смены границ. Кешируйте маршруты и границы вне отрисовки.
- Применяйте `CanvasEvent` к модели до следующего показа, очищающего события. События перемещения узлов содержат позиции, а смещения групп отсчитываются от начала жеста. Сохраняйте снимок для отмены. Холст сам не меняет граф.
- Вызывайте `Canvas::reset` при смене документа; для нескольких холстов используйте отдельные `ui.push_id`. `try_show` / `try_show_with` возвращают ошибки, `show` / `show_with` отображают их.
- Границы и hit-testing собственного `Renderer` должны соответствовать рисунку. Задавайте экранные отступы, обновляйте версию при смене геометрии и используйте `HitPoint::relative_to` для точного выбора. Подготовка и отрисовка должны использовать один renderer.
- `Graph::geometry_changes` включает локальные обновления. `PreparedGraph` позволяет подготовить индекс в рабочем потоке; устанавливайте его только для того же экземпляра и версии графа. `Canvas::stats()` возвращает статистику кешей.

Вызывайте `show` на каждом кадре egui; статичный холст не запрашивает непрерывную перерисовку. Для экономного простоя избегайте безусловного `Context::request_repaint()`; после внешнего изменения модели обновите версию графа и запросите перерисовку. Анимации рёбер приостанавливаются через `Canvas::set_edge_playback_paused`. Каждый вызов `show` заново собирает команды рисования, в том числе в кадрах, запрошенных другими виджетами.

Редактированием соединений и раскладкой управляет приложение. Маршрутизация не обходит препятствия; геометрия использует `f32`, поэтому выбирайте подходящие начало координат и единицы. Полные контракты — в [документации API](https://docs.rs/pautinka-egui).

## Оформление и анимации

- Возвращайте `NodeShape` из `Graph::node_shape` для кругов, эллипсов и многоугольников с необязательным скруглением углов.
- `EdgeStyle::pattern` задаёт штриховые линии, `Style::crossings` — разрывы и мостики. `Canvas::set_edge_crossings` переопределяет отдельные рёбра; петли, самопересечения и наложения не оформляются.
- `Renderer::edge_animation` поддерживает шевроны, сдвиг штрихов, частицы, пачки и импульсы. `edge_motion` добавляет отдельные потоки по направлениям, фазы и затухание у концов. Учитывайте их `screen_margin()` в границах renderer.
- Методы `Canvas` `emit_edge_packet`, `reveal_edge`, `play_edge_route`, `play_edge_wave` и `morph_edge` запускают анимации; `set_edge_progress` показывает заданный приложением прогресс. Есть пауза, смена скорости и перемотка. См. [custom](examples/custom.rs).
- `canvas.options.labels = Some(labels::LabelLayoutOptions::default())` включает автоматические подписи. Они избегают узлов и других подписей, но не рёбер. Собственная отрисовка узлов должна учитывать `show_label`.
- `canvas.style.label` задаёт шрифт, цвет, ореол и подложку; `Renderer::node_style` и `edge_label_style` переопределяют стиль элемента. В собственной отрисовке используйте `LabelStyle::draw` или `draw_galley`. См. [labels](examples/labels.rs).

Передавайте собственную `Geometry` через `GeometryPainter`, а текст и виджеты — через его `egui()` с сохранением порядка отрисовки. При нестандартных MSAA и буфере глубины вызывайте `wgpu::install` с фактическими параметрами рендерера.

## Группы, камера и привязки

Возвращайте заимствованные `Group` из `Graph::group`, начиная с внешних рамок, и включайте их в `Graph::bounds`. Приложение обрабатывает события перемещения и сворачивания, обновляя версию геометрии и журнал при изменении рамок. Привязка для групп не действует. См. [groups](examples/groups.rs).

Мини-карта включается через `canvas.options.navigator.enabled = true`. Видимость сетки и привязка независимы и задаются через `CanvasOptions`:

```rust
use pautinka_egui::{Canvas, GridOptions, GridSnapMode, SnapKinds};

let mut canvas = Canvas::default();
canvas.options.navigator.enabled = true;
canvas.options.grid = Some(GridOptions::default());
canvas.options.interaction.snapping = true;
canvas.options.snapping.kinds = SnapKinds::AXES | SnapKinds::DIAGONALS;
canvas.options.grid_snap = GridSnapMode::Fixed;
```

По умолчанию привязка выключена. `Fixed` использует базовый шаг сетки, `Adaptive` — отображаемый, `Disabled` — только направляющие узлов. `SnapKinds::NONE` оставляет привязку только к сетке. События перемещения содержат привязанные позиции; применяйте смещение ведущего узла к остальным выбранным узлам.

## Одноразовые пинги

`ping_element(ElementId)` подсвечивает вершину, ребро или группу, `ping_at(Pos2)` — мировую координату. `focus_and_ping_id(id, graph)` сначала фокусирует цель и возвращает `false` для отсутствующего ID. Длительность, цвет и размер задаются через `canvas.options.ping` (`PingOptions`); по умолчанию — секунда, золотой цвет и 32 экранные точки.

Пинги сохраняют выделение, работают с собственным renderer и не экспортируются. Повторный пинг цели перезапускает эффект. Невидимые и удалённые цели отменяют его; `clear_pings()` и `reset()` очищают все пинги.

## Экспорт SVG и PNG

Опция `svg` включает модуль `export`, `png` — оба формата. Верхний крейт `pautinka` передаёт одноимённые опции. Экспорт возвращает SVG как `String` или закодированный PNG как `Vec<u8>`; сохранение выполняет приложение.

```rust
# #[cfg(feature = "png")]
# fn save(graph: &impl pautinka_egui::Graph) -> Result<(), Box<dyn std::error::Error>> {
use pautinka_egui::{DefaultRenderer, Style, export::{ExportOptions, Exporter}};

let exporter = Exporter::default();
let options = ExportOptions::new(2.0, 24.0)?;
let style = Style::default();
std::fs::write("diagram.svg", exporter.svg(graph, &DefaultRenderer, &style, &options)?)?;
std::fs::write("diagram.png", exporter.png(graph, &DefaultRenderer, &style, &options, 2.0)?)?;
# Ok(())
# }
```

`ExportOptions` управляет масштабом, полями, обрезкой, фоном, подписями и петлями. Для автоматических подписей вызовите `with_label_layout(Some(options))?`. Экспорт пропускает элементы управления, выделение и анимации. SVG поддерживает `Geometry` и контуры текста; остальные фигуры egui возвращают `ExportError::UnsupportedShape`. PNG растеризует SVG. Собственные шрифты передавайте в `Exporter::new`.

```sh
cargo run -p pautinka-egui --features png --example export -- /tmp/pautinka-export
```
