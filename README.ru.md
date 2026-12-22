# Pautinka

[English](README.md) · [Русский](README.ru.md)

[![crates.io](https://img.shields.io/crates/v/pautinka.svg)](https://crates.io/crates/pautinka)
[![docs.rs](https://docs.rs/pautinka/badge.svg)](https://docs.rs/pautinka)
[![CI](https://github.com/hexqnt/pautinka/actions/workflows/pautinka.yml/badge.svg)](https://github.com/hexqnt/pautinka/actions/workflows/pautinka.yml)

Интерактивные сетевые схемы на Rust. Приложение владеет данными, раскладкой и историей изменений; Pautinka предоставляет геометрию и опциональный холст egui.

[Попробовать демо](http://pautinka.hexq.ru.website.yandexcloud.net/).

## Начало работы

```sh
cargo add pautinka --features egui
```

```rust
use pautinka::{EdgePath, RoutingMode, egui::{Canvas, Graph}};
```

Геометрия доступна в корне крейта, холст — в `pautinka::egui`. Для одной геометрии опустите `--features egui`.

- [pautinka-core](crates/pautinka-core): геометрия, трассировка рёбер, привязка и пространственный индекс.
- [pautinka-egui](crates/pautinka-egui): интерактивный холст; нужна [настройка wgpu](crates/pautinka-egui/README.ru.md#начало-работы).

```sh
cargo run -p pautinka-egui --example basic
cargo run -p pautinka-egui --example editing
```
