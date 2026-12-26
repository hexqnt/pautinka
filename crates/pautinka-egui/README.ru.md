# pautinka-egui

[English](README.md) · [Русский](README.ru.md)

Интерактивный холст `egui` для сетевых схем. Реализуйте `Graph` для своих данных; приложение управляет раскладкой, маршрутами и историей изменений. Геометрия — в [pautinka-core](../pautinka-core).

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

Выделение и перетаскивание, группы, собственная отрисовка, подписи, анимации рёбер, мостики, мини-карта, сетка и привязки.

Запуск: `cargo run -p pautinka-egui --example <name>`.

| Пример                           | Что показывает               |
| -------------------------------- | ---------------------------- |
| [basic](examples/basic.rs)       | Маршрутизация и камера       |
| [custom](examples/custom.rs)     | Порты, оформление и анимации |
| [shapes](examples/shapes.rs)     | Формы узлов                  |
| [editing](examples/editing.rs)   | Перемещение, отмена и Undo   |
| [petgraph](examples/petgraph.rs) | Адаптер `StableDiGraph`      |
| [groups](examples/groups.rs)     | Вложенные группы             |
| [labels](examples/labels.rs)     | Автоматические подписи       |

Перетаскивание фона перемещает камеру, колесо/pinch меняет масштаб, Home вписывает граф. Ctrl/Command + щелчок переключает выбор, Shift + перетаскивание выделяет область, Escape отменяет жест.

## Интеграция

- `Graph` использует плотные индексы и стабильные ID. Обновляйте версии топологии, геометрии и оформления при соответствующих изменениях; маршруты и границы кешируйте вне отрисовки.
- Применяйте `CanvasEvent` до следующего показа. Позиции узлов абсолютные, смещения групп отсчитываются от начала жеста; сохраняйте снимок для отмены.
- Вызывайте `show` на каждом кадре egui, `Canvas::reset` — при смене документа. Для нескольких холстов используйте отдельные `ui.push_id`. После внешних изменений обновите версию графа и запросите перерисовку; статичный холст не требует непрерывного repaint.
- Границы и hit-testing собственного `Renderer` должны соответствовать рисунку и учитывать экранные отступы. Для локальных обновлений есть `Graph::geometry_changes`, для подготовки в рабочем потоке — `PreparedGraph`.
- Передавайте геометрию через `GeometryPainter`, подписи — через `LabelStyle::draw` / `draw_galley`. После геометрии рисуются подложки подписей, текст и верхние эффекты; экспорт сохраняет этот порядок. Перед вставкой `egui()` поверх подписей вызовите `flush_labels()`. Для нестандартных MSAA/depth используйте `wgpu::install`.

Маршрутизация не обходит препятствия; геометрия использует `f32`. Полные настройки привязок, подписей, анимаций и пингов — в [документации API](https://docs.rs/pautinka-egui).

## Экспорт SVG и PNG

Опция `svg` включает SVG, `png` — оба формата. Экспорт работает без окна и GPU; возвращает данные для сохранения приложением и пропускает элементы управления, выделение и анимации. Собственная отрисовка должна использовать поддерживаемую `Geometry` и текст.

```sh
cargo run -p pautinka-egui --features png --example export -- /tmp/pautinka-export
```

См. [пример экспорта](examples/export.rs) и `export::Exporter` в документации API. Верхний крейт `pautinka` передаёт одноимённые опции.
