use super::*;

#[test]
fn invalid_options_fonts_and_unrepresentable_transforms_return_errors() {
    for value in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
        assert!(ExportOptions::new(value, 0.0).is_err());
    }
    assert!(ExportOptions::new(1.0, -1.0).is_err());
    assert!(ExportOptions::default().with_region(Rect::ZERO).is_err());
    assert!(Exporter::new(FontDefinitions::empty()).is_err());
    assert!(
        Exporter::default()
            .svg(
                &Diagram::default(),
                &DefaultRenderer,
                &Style::default(),
                &ExportOptions::new(f32::MAX, 1.0).unwrap()
            )
            .is_err()
    );
}

#[test]
fn unsupported_custom_painting_fails_instead_of_disappearing() {
    struct EguiGeometry;
    impl Renderer for EguiGeometry {
        fn draw_node(
            &self,
            _: &RenderContext<'_>,
            draw: &mut GeometryPainter<'_>,
            _: Node<'_>,
            visual: &NodeVisual,
        ) {
            draw.egui(|painter| painter.circle_filled(visual.rect.center(), 13.0, Color32::RED));
        }
    }
    assert_matches!(
        Exporter::default().svg(
            &Diagram::default(),
            &EguiGeometry,
            &Style::default(),
            &ExportOptions::default()
        ),
        Err(ExportError::UnsupportedShape(_))
    );
}
