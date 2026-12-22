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
taskset -c 2 target/release/examples/stress 10000 120
taskset -c 2 target/release/examples/edge_animation 120
taskset -c 2 target/release/examples/wgpu --compare-lod
taskset -c 2 target/release/examples/memory --check
taskset -c 2 target/release/examples/wgpu_memory --check
```

Основной бинарник поддерживает сцены `network`, `dense`, `parallel`, `loops`, `hub`, `labels`, `orthogonal`, `straight`, `cubic`; виды `fit`/`local` и действия `idle`, `pan`, `zoom`, `pick`, `move`, `snap-move`. Остальные параметры — в `--help`. Оконные прогоны и TOML-сценарии описаны в [stress-демо](../../demos/stress/README.md#профилирование-и-сценарии).

Аллокации, экспорт и запись CPU-профиля:

```sh
cargo run --release --locked -p pautinka-profiling --features count-allocations -- --scene hub --sizes 10000 --view fit --action idle --frames 12 --output target/allocations.csv
cargo run --release --locked -p pautinka-profiling --features png --example export -- 9
perf record -g -F 497 -o target/hub.perf -- taskset -c 2 target/release/pautinka-profiling --scene hub --sizes 10000 --view local --action move --frames 60 --output target/hub-profile.csv
perf report --stdio --no-children -i target/hub.perf
```

Замеряйте время последовательно, без параллельной сборки и счётчика аллокаций. Для сравнения сохраните отдельные release-бинарники и чередуйте их порядок в трёх запусках.

## Результаты: 3 декабря 2026 года

База сравнения — `e9543af968b9af2bd691d2a17cc69a72820bf881`. Среда: Ryzen 9 7940HS, Radeon 780M / RADV / Vulkan, Rust 1.100.1, release, viewport 1440 × 1000, pixels_per_point = 1, CPU 2, governor `powersave`; фоновые приложения продолжали работать. Характеристики и хеши бинарников — в [metadata.json](results/metadata.json).

Проверены девять сцен, размеры 1000/10 000, fit/local и шесть действий; отдельно — 100 000 узлов, подписи, анимации, WGPU, экспорт и освобождение памяти. Нагрузка и счётчики геометрии совпали в 858 парных строках CSV.

Ниже медианы p50/p95 трёх запусков по 90 кадров, мс. Полные значения и диапазоны — в [comparison.csv](results/comparison.csv).

| Сцена, 10 000 узлов / 30 000 рёбер | p50 до | p50 после | Ускорение | p95 до → после |
| --- | ---: | ---: | ---: | ---: |
| Network, local move | 12,319 | 3,018 | 4,1× | 13,247 → 3,468 |
| Dense, local move | 160,495 | 37,387 | 4,3× | 173,489 → 41,720 |
| Orthogonal, local move | 8,599 | 1,518 | 5,7× | 9,046 → 1,634 |
| Hub, local move | 331,728 | 64,208 | 5,2× | 351,760 → 67,362 |
| Hub, fit idle | 55,979 | 53,070 | 1,05× | 58,758 → 56,139 |
| Network, fit idle | 6,296 | 6,164 | 1,02× | 6,598 → 6,436 |
| Parallel, fit idle | 4,831 | 4,587 | 1,05× | 6,922 → 6,654 |
| Labels, local zoom | 1,459 | 1,512 | — | 2,423 → 2,400 |

Основной выигрыш дали локальное обновление пересечений и переиспользование буферов. Малые изменения контрольных сцен не считаются доказанным ускорением или регрессией. Дополнительные серии подписей: [время](results/smart-labels.csv), [CPU-счётчики](results/smart-labels-counters.csv). Ускорение GPU не заявляется.

Медианы временных выделений на неподвижный fit-кадр после прогрева, 10 000 узлов / 30 000 рёбер, 12 кадров:

| Сцена | Аллокаций до → после | Выделено байт до → после |
| --- | ---: | ---: |
| Network | 1038 → 45 | 1 208 070 → 25 158 |
| Dense | 255 → 48 | 2 367 750 → 111 174 |
| Hub | 27 158 → 49 | 41 607 942 → 209 478 |

В измеренных кадрах `net_bytes = 0`. Пространственный кеш после снижения нагрузки со 100 000 до 100 узлов уменьшился до 70 688 байт; GPU instance-буферы четырёх холстов — с 64 МиБ до 256 КиБ. Это ёмкости кешей, а не RSS или память драйвера. Подробности: [аллокации](results/allocations.csv), [память](results/memory.csv), [экспорт](results/export.csv).

Dense и Hub сохраняют миллионы записей пересечений: первая подготовка Hub 10 000/30 000 занимала около 15 секунд. Используйте `PreparedGraph` для подготовки вне UI-потока или отключайте оформление пересечений. Нагрузка 100 000 узлов проверена без пересечений. Свободные GPU-слоты очищаются при следующей подготовке активного холста либо удалении `egui_wgpu::Renderer`.

## Подписи: 7 декабря 2026 года

Сравнение с `951f1737f034fa9c5d548f8a355cce0398789ad1`: 1000 узлов / 3000 прямых рёбер с подписями, без LOD, мини-карты и пересечений. Та же CPU-среда; три запуска по 120 кадров после 10 прогревочных, без GPU. Медианы p50:

| Сценарий | UI до, мс | UI после, мс |
| --- | ---: | ---: |
| Общий вид, статичный текст без ореола | 1,431 | 1,335 |
| Общий вид, статичный текст с ореолом | 3,954 | 2,818 |
| Общий вид, смена цвета без ореола | 18,847 | 1,331 |
| Локальный вид, статичный текст с ореолом | 0,585 | 0,310 |

Измерение текста с `Color32::PLACEHOLDER` сохраняет galley при смене цвета; предварительное отсечение убирает невидимые подписи. Ореол остаётся существенной затратой тесселяции. Число вершин после тесселяции совпало; полные данные — в [label-rendering.csv](results/label-rendering.csv).
