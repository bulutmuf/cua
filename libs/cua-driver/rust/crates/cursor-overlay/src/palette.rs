// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Cua AI, Inc.

//! Color palettes for the agent cursor, its message card and the working edge.
//!
//! `~/.cua-driver/config.json` selects one and may add more:
//!
//! ```json
//! {"cursor": {"palette": "ink",
//!             "palettes": {"mine": {"surface": "#101010", "accent": "#7ddc9a"}}}}
//! ```
//!
//! The file is read again when it changes, so a switch applies at once.

use serde_json::Value;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Cursor body and card background.
    pub surface: [u8; 3],
    /// Card hairline.
    pub line: [u8; 3],
    /// Card text.
    pub text: [u8; 3],
    /// Working edge and click effects.
    pub accent: [u8; 3],
}

const fn palette(surface: u32, line: u32, text: u32, accent: u32) -> Palette {
    const fn rgb(v: u32) -> [u8; 3] {
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    }
    Palette {
        surface: rgb(surface),
        line: rgb(line),
        text: rgb(text),
        accent: rgb(accent),
    }
}

pub const DEFAULT_PALETTE: &str = "graphite";

pub const BUILTIN: &[(&str, Palette)] = &[
    ("graphite", palette(0x161616, 0x343434, 0xEDEDED, 0xE6E6E6)),
    ("ink", palette(0x0C0C0C, 0x262626, 0xE8E8E8, 0x7FA8FF)),
    ("ember", palette(0x161616, 0x3A2E28, 0xF2EDE9, 0xFF8A4C)),
    ("moss", palette(0x0C0C0C, 0x223028, 0xE9F0EC, 0x6FD69A)),
    ("paper", palette(0xF4F4F2, 0xD6D6D2, 0x161616, 0x161616)),
];

fn hex(value: &Value) -> Option<[u8; 3]> {
    let text = value.as_str()?.strip_prefix('#')?;
    if text.len() != 6 || !text.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(text, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn builtin(name: &str) -> Option<Palette> {
    BUILTIN.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// Pick the palette a config document asks for. Unknown names and bad colors
/// fall back to the default, field by field.
pub fn from_config(config: &Value) -> Palette {
    let base = builtin(DEFAULT_PALETTE).expect("default palette is built in");
    let Some(cursor) = config.get("cursor") else {
        return base;
    };
    let name = cursor
        .get("palette")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PALETTE);
    let Some(custom) = cursor.get("palettes").and_then(|all| all.get(name)) else {
        return builtin(name).unwrap_or(base);
    };
    let pick = |key: &str, fallback: [u8; 3]| custom.get(key).and_then(hex).unwrap_or(fallback);
    Palette {
        surface: pick("surface", base.surface),
        line: pick("line", base.line),
        text: pick("text", base.text),
        accent: pick("accent", base.accent),
    }
}

struct Cache {
    palette: Palette,
    edge_light: bool,
    modified: Option<SystemTime>,
    checked: Option<Instant>,
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

/// The palette to paint with now. Looks at the file at most five times a second.
pub fn active() -> Palette {
    let cache = CACHE.get_or_init(|| {
        Mutex::new(Cache {
            palette: from_config(&Value::Null),
            edge_light: true,
            modified: None,
            checked: None,
        })
    });
    let mut cache = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Unit tests must not depend on the developer's own config.
    if cfg!(test) || cache.checked.is_some_and(|at| at.elapsed().as_millis() < 200) {
        return cache.palette;
    }
    cache.checked = Some(Instant::now());
    if let Some(path) = crate::motion_defaults::default_config_path() {
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if modified != cache.modified {
            cache.modified = modified;
            let config = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
            cache.palette = from_config(&config);
            cache.edge_light = config
                .get("cursor")
                .and_then(|cursor| cursor.get("edge_light"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
        }
    }
    cache.palette
}

/// `cursor.edge_light` in the config file; on unless set to `false`.
pub fn edge_light_enabled() -> bool {
    active();
    CACHE
        .get()
        .is_none_or(|cache| cache.lock().map_or(true, |cache| cache.edge_light))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn config_selects_builtin_and_custom_palettes() {
        assert_eq!(from_config(&Value::Null).surface, [0x16; 3]);
        let ink = from_config(&json!({"cursor": {"palette": "ink"}}));
        assert_eq!(ink.surface, [0x0C; 3]);
        let mine = from_config(&json!({"cursor": {"palette": "mine",
            "palettes": {"mine": {"accent": "#010203", "text": "red"}}}}));
        assert_eq!(mine.accent, [1, 2, 3]);
        assert_eq!(mine.text, builtin(DEFAULT_PALETTE).unwrap().text);
        let unknown = from_config(&json!({"cursor": {"palette": "nope"}}));
        assert_eq!(unknown, builtin(DEFAULT_PALETTE).unwrap());
    }
}
