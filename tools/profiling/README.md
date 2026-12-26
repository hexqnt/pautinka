# Профилирование Pautinka

Воспроизводимые сценарии используют `CpuUiHarness` из `tools/test-support`. CPU-замеры исключают GPU и AccessKit; `cpu_total` включает UI и тесселяцию. Сценарий WGPU отдельно отправляет команды и ждёт завершения GPU: его `complete` включает CPU и ожидание, а не только шейдеры.

## Запуск

Из корня репозитория:

```sh
cargo build --release --locked -p pautinka-profiling --bins --examples --features wgpu
taskset -c 2 target/release/pautinka-profiling --scene hub --sizes 10000 --view local --action move --frames 90 --output target/hub.csv
taskset -c 2 target/release/examples/geometry 100000 9
taskset -c 2 target/release/examples/static_graph 120 --pointer
taskset -c 2 target/release/examples/label_rendering 120
taskset -c 2 target/release/examples/node_labels 120
taskset -c 2 target/release/examples/stress 10000 120
taskset -c 2 target/release/examples/edge_animation 120
taskset -c 2 target/release/examples/wgpu --compare-lod
taskset -c 2 target/release/examples/wgpu --labels
taskset -c 2 target/release/examples/memory --check
taskset -c 2 target/release/examples/wgpu_memory --check
```

`label_rendering` сравнивает стили подписей, смену цвета и ракурсы; `wgpu --labels` — стресс-модель с подписями и без них, включая число GPU callbacks и ожидание GPU.

`node_labels` измеряет автоматическую раскладку на 1000 вершинах с бюджетом 20 и 1000 подписей в покое и при перемещении камеры. С `--features count-allocations` в stderr выводится число аллокаций всего прогретого кадра в покое.

Основной бинарник поддерживает сцены `network`, `dense`, `parallel`, `loops`, `hub`, `labels`, `orthogonal`, `straight`, `cubic`; виды `fit`/`local` и действия `idle`, `pan`, `zoom`, `pick`, `move`, `snap-move`. Остальные параметры — в `--help`. Оконные прогоны и TOML-сценарии описаны в [stress-демо](../../demos/stress/README.md#профилирование-и-сценарии).

Аллокации, экспорт и запись CPU-профиля:

```sh
cargo run --release --locked -p pautinka-profiling --features count-allocations -- --scene hub --sizes 10000 --view fit --action idle --frames 12 --output target/allocations.csv
cargo run --release --locked -p pautinka-profiling --features png --example export -- 9
perf record -g -F 497 -o target/hub.perf -- taskset -c 2 target/release/pautinka-profiling --scene hub --sizes 10000 --view local --action move --frames 60 --output target/hub-profile.csv
perf report --stdio --no-children -i target/hub.perf
```

Замеряйте время последовательно, без параллельной сборки и счётчика аллокаций. Для сравнения сохраните отдельные release-бинарники и чередуйте их порядок в трёх запусках.

## Результаты

- 3 декабря 2026: [условия и хеши бинарников](results/metadata.json), [сравнение сцен](results/comparison.csv), [аллокации](results/allocations.csv), [память](results/memory.csv), [экспорт](results/export.csv).
- Автоматические подписи: [время](results/smart-labels.csv), [CPU-счётчики](results/smart-labels-counters.csv).
- 7 декабря 2026: [отрисовка подписей](results/label-rendering.csv).
- 23 декабря 2026: [отчёт о порядке отрисовки, CPU/WGPU и исходные CSV](reports/render-layers.md).

Dense и Hub с оформлением пересечений требуют значительного времени и памяти на подготовку. Используйте `PreparedGraph` вне UI-потока или отключайте пересечения. Ёмкости кешей в отчётах не равны RSS или памяти драйвера.
