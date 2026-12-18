use super::*;
use rlabels_model::*;

fn doc_with(objects: Vec<(f64, f64, f64, f64, ObjectKind)>) -> Document {
    let mut d = Document::default();
    d.profile.length = LengthMode::Fixed { length_mm: 30.0 };
    d.profile.orientation = rlabels_model::Orientation::Horizontal;
    for (x, y, w, h, k) in objects {
        let id = d.alloc_id();
        d.objects.push(Object::new(id, x, y, w, h, k));
    }
    d
}

fn filled_box() -> ObjectKind {
    ObjectKind::Box(ShapeStyle { stroke: None, fill: Some(Color::BLACK), corner_radius_mm: 0.0 })
}

#[test]
fn print_bitmap_has_head_geometry() {
    let d = doc_with(vec![(5.0, 2.0, 10.0, 8.0, filled_box())]);
    let mut r = Renderer::new();
    let (bmp, warnings) = print_bitmap(&mut r, &d, &no_values);
    assert!(warnings.is_empty());
    assert_eq!(bmp.dots, 70);
    assert_eq!(bmp.lines, (30.0f64 * 180.0 / 25.4).round() as u32);
    // The box covers the band's middle from x = 5 mm to 15 mm (dots 35..106 along the tape).
    assert!(bmp.get(70, 35));
    assert!(!bmp.get(20, 35));
    assert!(!bmp.get(120, 35));
}

#[test]
fn vertical_labels_turn_for_the_head() {
    let mut d = doc_with(vec![(0.0, 0.0, 12.0, 5.0, filled_box())]);
    d.profile.orientation = Orientation::Vertical;
    let mut r = Renderer::new();
    let (bmp, _) = print_bitmap(&mut r, &d, &no_values);
    assert_eq!(bmp.dots, 70);
    assert_eq!(bmp.lines, (30.0f64 * 180.0 / 25.4).round() as u32);
    // The top 5 mm of the design are the first lines along the tape, across the whole band.
    assert!(bmp.get(5, 0) && bmp.get(5, 69));
    assert!(!bmp.get(60, 10));
}

#[test]
fn text_and_placeholders_render() {
    let text = TextObject { text: "{{name}}".into(), font: FontSpec { size_pt: 20.0, ..Default::default() }, ..Default::default() };
    let d = doc_with(vec![(1.0, 1.0, 28.0, 10.0, ObjectKind::Text(text))]);
    let mut r = Renderer::new();
    let (a, _) = print_bitmap(&mut r, &d, &no_values);
    let (b, _) = print_bitmap(&mut r, &d, &|n: &str| (n == "name").then(|| "W".to_string()));
    assert!(a.ink() > 0 && b.ink() > 0);
    assert!(b.ink() < a.ink(), "one letter has less ink than the placeholder text");
}

#[test]
fn auto_shrink_keeps_text_inside_the_frame() {
    let text = TextObject {
        text: "A long line that cannot fit at this size".into(),
        font: FontSpec { size_pt: 30.0, ..Default::default() },
        auto_shrink: true,
        align: HAlign::Left,
        ..Default::default()
    };
    let d = doc_with(vec![(2.0, 2.0, 20.0, 8.0, ObjectKind::Text(text))]);
    let mut r = Renderer::new();
    let (bmp, _) = print_bitmap(&mut r, &d, &no_values);
    let right_edge = (22.0f64 * 180.0 / 25.4).ceil() as u32 + 1;
    assert!(bmp.ink() > 0);
    for line in right_edge..bmp.lines {
        for dot in 0..bmp.dots {
            assert!(!bmp.get(line, dot), "ink past the frame at line {line}");
        }
    }
}

#[test]
fn qr_modules_are_whole_dots_in_print() {
    let qr = ObjectKind::Barcode(BarcodeObject::new(Symbology::Qr, "hello"));
    // 21 modules plus 4 quiet modules each side = 29 in a 9 mm frame at 180 dpi (63.8 dots):
    // 2 dots per module, the dark part 21 * 2 = 42 dots wide.
    let d = doc_with(vec![(1.0, 1.5, 9.0, 9.0, qr)]);
    let mut r = Renderer::new();
    let (bmp, w) = print_bitmap(&mut r, &d, &no_values);
    assert!(w.is_empty(), "{w:?}");
    let lit: Vec<u32> = (0..bmp.lines).filter(|&l| (0..bmp.dots).any(|d| bmp.get(l, d))).collect();
    let span = lit.last().copied().unwrap_or(0) - lit.first().copied().unwrap_or(0) + 1;
    assert_eq!(span, 42);
}

#[test]
fn bad_barcode_data_and_missing_images_warn() {
    let ean = ObjectKind::Barcode(BarcodeObject::new(Symbology::Ean13, "nope"));
    let img = ObjectKind::Image(ImageObject { asset: "gone.png".into(), fit: Fit::Contain, monochrome: Monochrome::Dither });
    let d = doc_with(vec![(1.0, 1.0, 10.0, 8.0, ean), (12.0, 1.0, 8.0, 8.0, img)]);
    let mut r = Renderer::new();
    let out = r.render(&d, &no_values, RenderOptions::preview(300.0));
    assert_eq!(out.warnings.len(), 2);
}

#[test]
fn images_dither_for_print() {
    let mut png = std::io::Cursor::new(Vec::new());
    ::image::RgbaImage::from_fn(16, 16, |x, _| ::image::Rgba([(x * 16) as u8, 0, 0, 255]))
        .write_to(&mut png, ::image::ImageFormat::Png)
        .expect("png");
    let mut d = doc_with(vec![]);
    let key = d.add_asset("ramp.png", png.into_inner());
    let id = d.alloc_id();
    d.objects.push(Object::new(
        id,
        1.0,
        1.0,
        10.0,
        10.0,
        ObjectKind::Image(ImageObject { asset: key, fit: Fit::Stretch, monochrome: Monochrome::Dither }),
    ));
    let mut r = Renderer::new();
    let (bmp, w) = print_bitmap(&mut r, &d, &no_values);
    assert!(w.is_empty(), "{w:?}");
    assert!(bmp.ink() > 100);
    let png = r.render(&d, &no_values, RenderOptions::preview(100.0)).to_png().expect("png");
    assert!(png.starts_with(b"\x89PNG"));
}

#[test]
fn svg_images_render_shapes_and_text() {
    let svg = |body: &str| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">{body}</svg>"#);
    let ink = |body: String| {
        let mut d = doc_with(vec![]);
        let key = d.add_asset("test.svg", body.into_bytes());
        let id = d.alloc_id();
        let img = ImageObject { asset: key, fit: Fit::Contain, monochrome: Monochrome::Threshold { level: 128 } };
        d.objects.push(Object::new(id, 1.0, 1.0, 20.0, 8.0, ObjectKind::Image(img)));
        let (bmp, warnings) = print_bitmap(&mut Renderer::new(), &d, &no_values);
        assert!(warnings.is_empty(), "{warnings:?}");
        bmp.ink()
    };
    assert!(ink(svg(r#"<rect x="5" y="5" width="30" height="10"/>"#)) > 0);
    // Text needs a system font (the font resolver), so this fails when fonts are not wired up.
    assert!(ink(svg(r#"<text x="2" y="16" font-family="sans-serif" font-size="16">Ab</text>"#)) > 0);
}
