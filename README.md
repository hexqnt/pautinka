# Pautinka

[English](README.md) · [Русский](README.ru.md)

[![crates.io](https://img.shields.io/crates/v/pautinka.svg)](https://crates.io/crates/pautinka)
[![docs.rs](https://docs.rs/pautinka/badge.svg)](https://docs.rs/pautinka)
[![CI](https://github.com/hexqnt/pautinka/actions/workflows/pautinka.yml/badge.svg)](https://github.com/hexqnt/pautinka/actions/workflows/pautinka.yml)

Interactive network diagrams for Rust. Your application owns the data, layout and editing history; Pautinka provides geometry and an optional egui canvas.

[Try the demo](http://pautinka.hexq.ru.website.yandexcloud.net/).

## Getting started

```sh
cargo add pautinka --features egui
```

```rust
use pautinka::{EdgePath, RoutingMode, egui::{Canvas, Graph}};
```

Geometry lives at the crate root, the canvas in `pautinka::egui`. For geometry alone, omit `--features egui`.

- [pautinka-core](crates/pautinka-core): geometry, routing, snapping and spatial indexing.
- [pautinka-egui](crates/pautinka-egui): interactive canvas; requires [wgpu setup](crates/pautinka-egui/README.md#getting-started).

```sh
cargo run -p pautinka-egui --example basic
cargo run -p pautinka-egui --example editing
```
