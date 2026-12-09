use super::*;

#[cfg(feature = "png")]
#[test]
fn png_region_resolution_transparency_and_svg_parity() {
    let exporter = Exporter::default();
    let graph = Diagram::default();
    let options = ExportOptions::new(1.0, 99.0)
        .unwrap()
        .with_region(Rect::from_min_max(pos2(-100.0, -80.0), pos2(100.0, 80.0)))
        .unwrap()
        .with_background(None);
    let style = Style::default();
    let svg = exporter
        .svg(&graph, &DefaultRenderer, &style, &options)
        .unwrap();
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
    assert_eq!((tree.size().width(), tree.size().height()), (200.0, 160.0));
    let png = exporter
        .png(&graph, &DefaultRenderer, &style, &options, 2.0)
        .unwrap();
    let image = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    assert_eq!((image.width(), image.height()), (400, 320));
    assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
    assert!(image.pixels().iter().any(|pixel| pixel.alpha() > 0));
    let mut expected = resvg::tiny_skia::Pixmap::new(400, 320).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(2.0, 2.0),
        &mut expected.as_mut(),
    );
    assert_eq!(image, expected);
    let opaque = exporter
        .png(
            &graph,
            &DefaultRenderer,
            &style,
            &options.with_background(Some(Color32::from_rgb(17, 34, 51))),
            1.0,
        )
        .unwrap();
    assert_eq!(
        resvg::tiny_skia::Pixmap::decode_png(&opaque)
            .unwrap()
            .pixel(0, 0)
            .unwrap()
            .alpha(),
        255
    );
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY, 10_000.0] {
        assert!(
            exporter
                .png(
                    &graph,
                    &DefaultRenderer,
                    &style,
                    &ExportOptions::default(),
                    scale
                )
                .is_err()
        );
    }
}
