// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Cua AI, Inc.

//! An optional one-sentence note the agent hangs under its cursor.
//!
//! A flat, opaque surface with a hairline and a short neutral shadow. It reads
//! over any app and carries no decoration of its own.

use crate::palette::Palette;
use fontdue::layout::{CoordinateSystem, Layout, LayoutSettings, TextStyle, WrapStyle};
use std::sync::OnceLock;
use tiny_skia::{
    Color, FillRule, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};

pub const MAX_MESSAGE_CHARS: usize = 90;
/// Fade-in and fade-out duration, seconds.
pub const CARD_FADE_SECS: f64 = 0.16;

const FONT_BYTES: &[u8] = include_bytes!("../assets/Inter.ttf");
const FONT_SIZE: f32 = 12.5;
const TEXT_WIDTH: f32 = 236.0;
const PAD_X: f32 = 11.0;
const PAD_Y: f32 = 8.0;
const RADIUS: f32 = 8.0;
const OFFSET_X: f32 = 12.0;
const OFFSET_Y: f32 = 22.0;
const RISE: f32 = 4.0;
/// Room the shadow needs around the card.
pub const CARD_BLEED: f32 = 8.0;

fn font() -> Option<&'static fontdue::Font> {
    static FONT: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default()).ok()
    })
    .as_ref()
}

/// Collapse whitespace, drop control characters and bound the length.
pub fn sanitize_message(input: &str) -> Option<String> {
    let words = input
        .split_whitespace()
        .map(|word| word.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if words.is_empty() {
        return None;
    }
    if words.chars().count() <= MAX_MESSAGE_CHARS {
        return Some(words);
    }
    let mut short: String = words.chars().take(MAX_MESSAGE_CHARS - 1).collect();
    short.push('…');
    Some(short)
}

pub struct CardLayout {
    pub rect: Rect,
    scale: f32,
    text: Layout,
}

/// Place the card below and right of `anchor`, flipping at the surface edges.
pub fn card_layout(
    message: &str,
    anchor: (f32, f32),
    scale: f32,
    progress: f32,
    clip: Option<(f32, f32)>,
) -> Option<CardLayout> {
    let font = font()?;
    let scale = scale.max(1.0);
    let mut text = Layout::new(CoordinateSystem::PositiveYDown);
    text.reset(&LayoutSettings {
        max_width: Some(TEXT_WIDTH * scale),
        wrap_style: WrapStyle::Word,
        line_height: 1.3,
        ..LayoutSettings::default()
    });
    text.append(&[font], &TextStyle::new(message, FONT_SIZE * scale, 0));
    let text_width = text
        .glyphs()
        .iter()
        .map(|g| g.x + g.width as f32)
        .fold(0.0, f32::max);
    if text_width <= 0.0 {
        return None;
    }
    let width = (text_width + PAD_X * 2.0 * scale).ceil();
    let height = (text.height() + PAD_Y * 2.0 * scale).ceil();
    let mut x = anchor.0 + OFFSET_X * scale;
    let mut y = anchor.1 + OFFSET_Y * scale;
    if let Some((clip_w, clip_h)) = clip {
        if x + width > clip_w - CARD_BLEED {
            x = anchor.0 - OFFSET_X * scale - width;
        }
        if y + height > clip_h - CARD_BLEED {
            y = anchor.1 - OFFSET_Y * scale - height;
        }
        x = x.max(CARD_BLEED);
        y = y.max(CARD_BLEED);
    }
    let rise = (1.0 - ease_out(progress)) * RISE * scale;
    let rect = Rect::from_xywh(x.round(), (y + rise).round(), width, height)?;
    Some(CardLayout { rect, scale, text })
}

fn ease_out(t: f32) -> f32 {
    let inverse = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inverse * inverse * inverse
}

fn rounded(rect: Rect, radius: f32) -> Option<Path> {
    const K: f32 = 0.552_284_8;
    let (x, y, w, h) = (rect.x(), rect.y(), rect.width(), rect.height());
    let r = radius.min(w / 2.0).min(h / 2.0);
    let c = r * (1.0 - K);
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - c, y, x + w, y + c, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - c, x + w - c, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + c, y + h, x, y + h - c, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + c, x + c, y, x + r, y);
    b.close();
    b.finish()
}

fn solid(rgb: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(Color::from_rgba8(
        rgb[0],
        rgb[1],
        rgb[2],
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ));
    paint
}

pub fn paint_card(pixmap: &mut Pixmap, layout: &CardLayout, palette: Palette, progress: f32) {
    let alpha = ease_out(progress);
    let Some(font) = font() else { return };
    if alpha <= 0.0 {
        return;
    }
    let (rect, scale) = (layout.rect, layout.scale);
    for (spread, strength) in [(5.0, 0.04), (3.0, 0.07), (1.5, 0.12)] {
        let spread = spread * scale;
        let shadow = Rect::from_xywh(
            rect.x() - spread,
            rect.y() - spread + 2.0 * scale,
            rect.width() + spread * 2.0,
            rect.height() + spread * 2.0,
        )
        .and_then(|r| rounded(r, RADIUS * scale + spread));
        if let Some(path) = shadow {
            let paint = solid([0, 0, 0], strength * alpha);
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    let Some(path) = rounded(rect, RADIUS * scale) else {
        return;
    };
    let surface = solid(palette.surface, alpha);
    pixmap.fill_path(&path, &surface, FillRule::Winding, Transform::identity(), None);
    let stroke = Stroke {
        width: scale,
        ..Stroke::default()
    };
    let line = solid(palette.line, alpha);
    pixmap.stroke_path(&path, &line, &stroke, Transform::identity(), None);

    for glyph in layout.text.glyphs() {
        let (metrics, coverage) = font.rasterize_config(glyph.key);
        if metrics.width == 0 || metrics.height == 0 {
            continue;
        }
        let Some(mut bitmap) = Pixmap::new(metrics.width as u32, metrics.height as u32) else {
            continue;
        };
        for (pixel, value) in bitmap.data_mut().chunks_exact_mut(4).zip(coverage) {
            let a = f32::from(value) / 255.0 * alpha;
            let channel = |c: u8| (f32::from(c) * a).round() as u8;
            pixel.copy_from_slice(&[
                channel(palette.text[0]),
                channel(palette.text[1]),
                channel(palette.text[2]),
                (a * 255.0).round() as u8,
            ]);
        }
        pixmap.draw_pixmap(
            (rect.x() + PAD_X * scale + glyph.x).round() as i32,
            (rect.y() + PAD_Y * scale + glyph.y).round() as i32,
            bitmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_bounded_single_line_text() {
        assert_eq!(sanitize_message("  a\n\tb \u{7} "), Some("a b".into()));
        assert_eq!(sanitize_message(" \n "), None);
        let long = sanitize_message(&"word ".repeat(60)).unwrap();
        assert_eq!(long.chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn card_stays_on_the_surface_and_wraps() {
        let text = "Ayarlar penceresinde görünüm sekmesini açıp koyu temayı seçiyorum";
        let free = card_layout(text, (100.0, 100.0), 1.0, 1.0, None).unwrap();
        assert!(free.rect.width() <= TEXT_WIDTH + PAD_X * 2.0 + 1.0);
        assert!(free.rect.height() > 40.0, "two lines");
        let corner =
            card_layout(text, (795.0, 595.0), 1.0, 1.0, Some((800.0, 600.0))).unwrap();
        assert!(corner.rect.right() <= 800.0 && corner.rect.bottom() <= 600.0);
    }
}
