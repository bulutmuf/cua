use cursor_overlay::{edge_light, message_card, palette, theme, CursorVisualState};
use serde_json::json;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

fn main() {
    let (w, h) = (900u32, 640u32);
    let mut page = Pixmap::new(w, h).unwrap();
    page.fill(Color::from_rgba8(30, 32, 36, 255));
    let mut light = Pixmap::new(w / 2, h).unwrap();
    light.fill(Color::from_rgba8(245, 245, 245, 255));
    page.draw_pixmap((w / 2) as i32, 0, light.as_ref(), &PixmapPaint::default(), Transform::identity(), None);

    let accent = palette::from_config(&json!({"cursor": {"palette": "ink"}})).accent;
    for strip in edge_light::strips(w, h, 17) {
        let mut bgra = vec![0; (strip.width * strip.height * 4) as usize];
        edge_light::paint_strip(&mut bgra, strip, (w, h), accent, 1.0, 1.1, 1.0);
        for p in bgra.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let mut layer = Pixmap::new(strip.width, strip.height).unwrap();
        layer.data_mut().copy_from_slice(&bgra);
        page.draw_pixmap(strip.x as i32, strip.y as i32, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    let text = "Ayarlarda görünüm sekmesini açıp koyu temayı seçiyorum";
    for (row, (name, _)) in palette::BUILTIN.iter().enumerate() {
        let colors = palette::from_config(&json!({"cursor": {"palette": name}}));
        let [r, g, b] = colors.surface;
        for x in [70.0f32, 520.0] {
            let y = 60.0 + row as f32 * 112.0;
            theme::paint_default_theme_with_fill(&mut page, &CursorVisualState::default(), x, y, std::f32::consts::FRAC_PI_4, 1.0, 1.0, [r, g, b, 255]);
            let card = message_card::card_layout(text, (x + 8.0, y + 8.0), 1.0, 1.0, Some((w as f32, h as f32))).unwrap();
            message_card::paint_card(&mut page, &card, colors, 1.0);
        }
    }
    image::save_buffer("preview.png", page.data(), w, h, image::ExtendedColorType::Rgba8).unwrap();
}
