// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Cua AI, Inc.

//! The thin light that travels around the screen while an agent works.
//!
//! Pure pixel math, so platforms only move bytes to a window.

/// Depth of each edge strip in physical pixels at 100% scale.
pub const EDGE_DEPTH: f32 = 16.0;
/// Seconds for one lap.
pub const LAP_SECS: f32 = 4.0;

/// One edge of the screen: its origin and size in screen-local pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strip {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Four strips that frame a `width` × `height` screen without overlapping.
pub fn strips(width: u32, height: u32, depth: u32) -> [Strip; 4] {
    let depth = depth.min(width / 2).min(height / 2);
    let side = height - depth * 2;
    let strip = |x, y, width, height| Strip {
        x,
        y,
        width,
        height,
    };
    [
        strip(0, 0, width, depth),
        strip(width - depth, depth, depth, side),
        strip(0, height - depth, width, depth),
        strip(0, depth, depth, side),
    ]
}

/// Position of the nearest perimeter point, clockwise from top-left, in 0..1.
fn along(x: f32, y: f32, w: f32, h: f32) -> f32 {
    let (top, right, bottom, left) = (y, w - x, h - y, x);
    let nearest = top.min(right).min(bottom).min(left);
    let distance = if nearest == top {
        x
    } else if nearest == right {
        w + y
    } else if nearest == bottom {
        w + h + (w - x)
    } else {
        w * 2.0 + h + (h - y)
    };
    distance / (2.0 * (w + h))
}

/// Fill `out` with premultiplied BGRA for one strip at time `secs`.
/// `presence` fades the whole effect in and out.
#[allow(clippy::too_many_arguments)]
pub fn paint_strip(
    out: &mut [u8],
    strip: Strip,
    screen: (u32, u32),
    accent: [u8; 3],
    scale: f32,
    secs: f32,
    presence: f32,
) {
    let (w, h) = (screen.0 as f32, screen.1 as f32);
    let head = (secs / LAP_SECS).fract();
    for (index, pixel) in out.chunks_exact_mut(4).enumerate() {
        let x = (strip.x + index as u32 % strip.width) as f32 + 0.5;
        let y = (strip.y + index as u32 / strip.width) as f32 + 0.5;
        let depth = x.min(w - x).min(y).min(h - y) / scale;
        // A crisp 1.5 px line with a soft falloff behind it.
        let line = (2.0 - depth).clamp(0.0, 1.0);
        let halo = (1.0 - depth / EDGE_DEPTH).clamp(0.0, 1.0).powi(3);
        // Two comets, half a lap apart, each with a long tail.
        let lag = ((head - along(x, y, w, h)).rem_euclid(0.5)) * 2.0;
        let tail = (1.0 - lag / 0.7).max(0.0).powi(2) * ((lag / 0.02).min(1.0));
        let alpha =
            (line * (0.22 + 0.78 * tail) + halo * (0.06 + 0.42 * tail)).min(1.0) * presence;
        let channel = |c: u8| (f32::from(c) * alpha).round() as u8;
        pixel.copy_from_slice(&[
            channel(accent[2]),
            channel(accent[1]),
            channel(accent[0]),
            (alpha * 255.0).round() as u8,
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_frame_the_screen_once() {
        let strips = strips(800, 600, 16);
        let area: u32 = strips.iter().map(|s| s.width * s.height).sum();
        assert_eq!(area, 800 * 600 - (800 - 32) * (600 - 32));
    }

    #[test]
    fn light_is_bright_at_the_edge_and_gone_inside() {
        let strip = strips(400, 300, 17)[0];
        let mut pixels = vec![0; (strip.width * strip.height * 4) as usize];
        paint_strip(&mut pixels, strip, (400, 300), [255, 0, 0], 1.0, 0.5, 1.0);
        let alpha = |x: u32, y: u32| pixels[((y * strip.width + x) * 4 + 3) as usize];
        assert!(alpha(200, 0) > 40);
        assert_eq!(alpha(200, 16), 0);
        paint_strip(&mut pixels, strip, (400, 300), [255, 0, 0], 1.0, 0.5, 0.0);
        assert!(pixels.iter().all(|&b| b == 0));
    }
}
