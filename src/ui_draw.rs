//! Minimal GDI layered surface (`Canvas`, used by desktop icon snow overlays)
//! and sampled scene `Thumbnail` helper.

use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
};

#[derive(PartialEq, Eq)]
pub struct Thumbnail(Vec<u32>);

impl Thumbnail {
    pub fn sample(w: u32, h: u32, rgba: &[u8]) -> Self {
        let mut pixels = Vec::with_capacity(160 * 90);
        for y in 0..90 {
            for x in 0..160 {
                let offset = ((y * h / 90 * w + x * w / 160) * 4) as usize;
                pixels.push(u32::from_be_bytes([
                    0,
                    rgba[offset],
                    rgba[offset + 1],
                    rgba[offset + 2],
                ]));
            }
        }
        Self(pixels)
    }
}

pub struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Canvas {
    pub unsafe fn new(hdc: HDC, w: i32, h: i32) -> Option<Self> {
        let w = w.max(1);
        let h = h.max(1);
        let dc = CreateCompatibleDC(hdc);
        if dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
        if bmp.is_null() || raw.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp as _);
        SetBkMode(dc, TRANSPARENT as _);
        Some(Self {
            dc,
            bmp,
            old,
            bits: raw.cast(),
            w,
            h,
        })
    }

    pub fn flush(&self) {
        unsafe {
            GdiFlush();
        }
    }

    // Layered child windows expect premultiplied BGRA.
    pub unsafe fn present_alpha(&mut self, hwnd: HWND, pixels: &[u32]) -> bool {
        assert_eq!(pixels.len(), (self.w * self.h) as usize);
        self.flush();
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, pixels.len());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            std::ptr::null(),
            &SIZE {
                cx: self.w,
                cy: self.h,
            },
            self.dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp as _);
            DeleteDC(self.dc);
        }
    }
}
