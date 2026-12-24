# Stress laboratory

Демо производительности Pautinka: от 100 до 20 000 вершин, по умолчанию три исходящих ребра на вершину. Вершины движутся по орбитам; автоматической раскладки нет.

## Запуск

```sh
cargo run --release -p pautinka-stress
```

Для браузера нужны [Trunk](https://trunkrs.dev/), WebAssembly и WebGPU или WebGL2:

```sh
rustup target add wasm32-unknown-unknown
cd demos/stress
trunk serve --release
```

Откройте `http://localhost:8081`. Для измерений используйте release.

## Управление и метрики

**Animate** включает движение, **Continuous rendering** — непрерывную перерисовку, **Auto grow** — рост графа, **Restart** применяет seed и сбрасывает размер. Меню задают нагрузку, топологию, движение и оформление. Генератор детерминирован по seed и параметрам; петель и повторных направленных пар нет.

Перетаскивание фона перемещает камеру, колесо/pinch меняет масштаб, Home вписывает граф. **Auto fit** следит за движущимся графом. Перетаскивание вершины приостанавливает рост и Auto fit; Escape отменяет жест.

HUD показывает FPS, p50/p95/p99, CPU модели и холста, число элементов и память индекса. FPS включает vsync и задержки браузера; CPU холста исключает панели, тесселяцию и GPU; память индекса — не память процесса. Для сравнения сохраняйте одинаковые настройки и ракурс.

Для перерисовки только по вводу выключите **Animate** и **Continuous rendering**. В простое HUD показывает `IDLE`; ожидание ввода исключено из FPS. Сценарии с лимитами `run` рендерятся непрерывно.

## Профилирование и сценарии

На Linux из корня репозитория (нужен `perf`):

```sh
./profile.sh
./profile.sh --config demos/stress/scenarios/growth.toml
./profile.sh --config demos/stress/scenarios/fixed.toml target/fixed.perf.data
```

Закройте окно для завершения записи. По умолчанию профили и копии TOML сохраняются в `target/stress-profile/`; существующие файлы не перезаписываются.

Без `perf`:

```sh
cargo run --release -p pautinka-stress -- --config demos/stress/scenarios/growth.toml
```

Примеры настроек: [рост](scenarios/growth.toml), [фиксированная нагрузка](scenarios/fixed.toml). Все поля необязательны; неверные настройки отклоняются до открытия окна. `run` ограничивает время или размер с выдержкой `hold_secs`; без ограничений демо работает до закрытия окна. Браузер TOML не читает.

Замеры без окна, на GPU и описание метрик — в [руководстве профилирования](../../tools/profiling/README.md).

## Сборка и публикация

```sh
cd demos/stress
trunk build --release --public-url ./
```

Загрузите `target/stress-dist/` на статический HTTPS-хостинг с MIME `application/wasm` для `.wasm`.

CI создаёт артефакт `stress-demo`; push основной ветки публикует его в Yandex Object Storage. Локальная сборка из корня: `./build_and_push.sh --build-only`. Настройки — в [workflow](../../.github/workflows/pautinka.yml).
