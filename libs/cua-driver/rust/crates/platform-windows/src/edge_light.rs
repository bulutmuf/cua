// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Cua AI, Inc.

//! Four click-through strips around the primary screen that carry the
//! working light. They never take focus or input and are left out of screen
//! captures, so the agent's screenshots stay clean.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How long a fresh action keeps the light on before its cursor is drawn.
const GRACE_MS: u64 = 600;
const FADE_MS: f32 = 320.0;
const FRAME: Duration = Duration::from_millis(33);

static LAST_ACTION_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    // Offset by one so that zero keeps meaning "never".
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Note that an agent just acted. Starts the painter on first use.
pub(crate) fn touch() {
    LAST_ACTION_MS.store(now_ms(), Ordering::Relaxed);
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        if let Err(error) = std::thread::Builder::new()
            .name("cua-edge-light".into())
            .spawn(run)
        {
            tracing::warn!("edge light unavailable: {error}");
        }
    });
}

fn run() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetSystemMetrics, PeekMessageW, MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN,
    };
    let started = Instant::now();
    let mut windows: Vec<Edge> = Vec::new();
    let mut size = (0u32, 0u32);
    let mut presence = 0.0f32;
    loop {
        let last = LAST_ACTION_MS.load(Ordering::Relaxed);
        let working = last != 0
            // The grace period covers the gap before the first frame.
            && (crate::overlay::any_agent_cursor_visible() || now_ms().saturating_sub(last) < GRACE_MS)
            && cursor_overlay::palette::edge_light_enabled();
        let step = FRAME.as_millis() as f32 / FADE_MS;
        presence = if working {
            (presence + step).min(1.0)
        } else {
            (presence - step).max(0.0)
        };
        if presence == 0.0 {
            windows.clear();
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        // SAFETY: metrics queries and this thread's own message queue.
        unsafe {
            let screen = (
                GetSystemMetrics(SM_CXSCREEN).max(1) as u32,
                GetSystemMetrics(SM_CYSCREEN).max(1) as u32,
            );
            let scale = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
            if windows.is_empty() || screen != size {
                size = screen;
                let depth = (cursor_overlay::edge_light::EDGE_DEPTH * scale).ceil() as u32 + 1;
                windows = cursor_overlay::edge_light::strips(screen.0, screen.1, depth)
                    .into_iter()
                    .filter_map(|strip| Edge::new(strip))
                    .collect();
            }
            let accent = cursor_overlay::palette::active().accent;
            for edge in &mut windows {
                edge.paint(size, accent, scale, started.elapsed().as_secs_f32(), presence);
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(FRAME);
    }
}

/// One strip: a layered window and the bitmap it is updated from.
struct Edge {
    strip: cursor_overlay::edge_light::Strip,
    window: windows::Win32::Foundation::HWND,
    dc: windows::Win32::Graphics::Gdi::HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    bits: *mut u8,
}

impl Edge {
    unsafe fn new(strip: cursor_overlay::edge_light::Strip) -> Option<Self> {
        use windows::core::w;
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        };
        // The system "STATIC" class needs no registration and no window proc.
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            strip.x as i32,
            strip.y as i32,
            strip.width as i32,
            strip.height as i32,
            None,
            None,
            None,
            None,
        )
        .ok()?;
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: strip.width as i32,
                // Negative height: rows run top to bottom.
                biHeight: -(strip.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
            return None;
        }
        SelectObject(dc, bitmap.into());
        Some(Self {
            strip,
            window,
            dc,
            bitmap,
            bits: bits.cast(),
        })
    }

    unsafe fn paint(
        &mut self,
        screen: (u32, u32),
        accent: [u8; 3],
        scale: f32,
        secs: f32,
        presence: f32,
    ) {
        use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
        use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
        use windows::Win32::UI::WindowsAndMessaging::{
            ShowWindow, UpdateLayeredWindow, SW_SHOWNOACTIVATE, ULW_ALPHA,
        };
        let length = (self.strip.width * self.strip.height * 4) as usize;
        // SAFETY: the DIB section owns exactly `length` bytes for its lifetime.
        let pixels = std::slice::from_raw_parts_mut(self.bits, length);
        cursor_overlay::edge_light::paint_strip(
            pixels, self.strip, screen, accent, scale, secs, presence,
        );
        let position = POINT {
            x: self.strip.x as i32,
            y: self.strip.y as i32,
        };
        let size = SIZE {
            cx: self.strip.width as i32,
            cy: self.strip.height as i32,
        };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            self.window,
            None,
            Some(&position),
            Some(&size),
            Some(self.dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
    }
}

impl Drop for Edge {
    fn drop(&mut self) {
        use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject};
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        // SAFETY: all three handles were created by `new` on this thread.
        unsafe {
            let _ = DestroyWindow(self.window);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}
