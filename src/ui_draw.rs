use std::collections::HashMap;
use std::ptr::null_mut;
use windows::{
    Win32::{
        Foundation::RECT as DcRect,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC as DcHandle,
        },
    },
    core::{Interface, PCWSTR, Result as WinResult, w},
};

use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON, ULW_ALPHA, UpdateLayeredWindow},
};

// 晴空 · light settings palette
pub const BG_CANVAS: u32 = 0xF5F7FB;
pub const BG_CARD: u32 = 0xFFFFFF;
pub const BG_SUBTLE: u32 = 0xF1F4FA;
pub const BG_HOVER: u32 = 0xECF1FA;
pub const BG_PRESS: u32 = 0xE0E8F8;
pub const BG_ACCENT_SOFT: u32 = 0xE7EFFF;
pub const BG_ACCENT_SOFT_HOVER: u32 = 0xD7E5FF;

pub const BORDER: u32 = 0xE3E8F1;
pub const BORDER_STRONG: u32 = 0xB9C7DD;
pub const BORDER_ACCENT: u32 = 0x91AFE9;

pub const ACCENT: u32 = 0x475FDF;
pub const ACCENT_HOVER: u32 = 0x244FAA;
pub const ACCENT_PRESS: u32 = 0x1F428E;

pub const TEXT_PRIMARY: u32 = 0x182640;
pub const TEXT_SECONDARY: u32 = 0x485975;
pub const TEXT_MUTED: u32 = 0x64738C;
pub const TEXT_DISABLED: u32 = 0xA6B5C4;

pub const GREEN_FG: u32 = 0x346757;
pub const GREEN_BG: u32 = 0xE3F5EA;
pub const GREEN_DOT: u32 = 0x18A477;

pub const AMBER_FG: u32 = 0xA45C0A;
pub const AMBER_BG: u32 = 0xFEF3DC;
pub const AMBER_DOT: u32 = 0xE08A16;

pub const SLATE_FG: u32 = 0x475569;
pub const SLATE_BG: u32 = 0xE9EEF3;
pub const SLATE_DOT: u32 = 0x64748B;

pub const PURPLE_FG: u32 = 0x6B21A8;
pub const PURPLE_BG: u32 = 0xF1E8FF;
pub const PURPLE_DOT: u32 = 0x7E22CE;

pub fn colorref(hex: u32) -> u32 {
    let r = (hex >> 16) & 0xFF;
    let g = (hex >> 8) & 0xFF;
    let b = hex & 0xFF;
    r | (g << 8) | (b << 16)
}

#[derive(Clone, Copy, Default)]
pub struct BoxF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BoxF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

// The settings panel paints shapes into a DIB. Composite all labels in one
// Direct2D pass, retaining the viewport that was active for each label.
struct Label {
    text: Vec<u16>,
    rect: BoxF,
    clip: [i32; 4],
    font: HFONT,
    rgb: u32,
    flags: u32,
}

struct TextRenderer {
    write: IDWriteFactory6,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    formats: HashMap<HFONT, (IDWriteTextFormat, f32)>,
}

impl TextRenderer {
    unsafe fn new() -> WinResult<Self> {
        let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            // The panel already converts the layout and font sizes to pixels.
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        })?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
        Ok(Self {
            write,
            target,
            brush,
            formats: HashMap::new(),
        })
    }

    unsafe fn add_font(
        &mut self,
        key: HFONT,
        face: &str,
        size: f32,
        weight: i32,
        spacing: f32,
    ) -> WinResult<()> {
        let axis = DWRITE_FONT_AXIS_VALUE {
            axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT,
            value: weight as f32,
        };
        let format: IDWriteTextFormat = self
            .write
            .CreateTextFormat(
                PCWSTR(crate::w(face).as_ptr()),
                None,
                &[axis],
                size,
                w!("zh-CN"),
            )?
            .into();
        let sign = self.write.CreateEllipsisTrimmingSign(&format)?;
        format.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            },
            &sign,
        )?;
        self.formats.insert(key, (format, spacing));
        Ok(())
    }

    unsafe fn layout(&self, label: &Label) -> WinResult<IDWriteTextLayout> {
        let (format, spacing) = &self.formats[&label.font];
        let r = label.rect;
        let layout = self.write.CreateTextLayout(&label.text, format, r.w, r.h)?;
        if label.flags & DT_SINGLELINE != 0 {
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        }
        if label.flags & DT_CENTER != 0 {
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        } else if label.flags & DT_RIGHT != 0 {
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        }
        if *spacing != 0.0 {
            let range = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: label.text.len() as u32,
            };
            layout
                .cast::<IDWriteTextLayout1>()?
                .SetCharacterSpacing(0.0, *spacing, 0.0, range)?;
        }
        Ok(layout)
    }

    unsafe fn draw(&self, canvas: &Canvas) -> WinResult<()> {
        // Prepare layouts before BeginDraw so a failure can fall back for the whole frame.
        let layouts = canvas
            .labels
            .iter()
            .map(|l| self.layout(l))
            .collect::<WinResult<Vec<_>>>()?;
        let area = DcRect {
            left: 0,
            top: 0,
            right: canvas.w,
            bottom: canvas.h,
        };
        self.target.BindDC(DcHandle(canvas.dc), &area)?;
        self.target.BeginDraw();
        for (label, layout) in canvas.labels.iter().zip(layouts) {
            let channel = |shift: u32| ((label.rgb >> shift) & 255) as f32 / 255.0;
            self.brush.SetColor(&D2D1_COLOR_F {
                r: channel(16),
                g: channel(8),
                b: channel(0),
                a: 1.0,
            });
            let [left, top, right, bottom] = label.clip.map(|v| v as f32);
            let clip = D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            };
            self.target
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            let origin = windows_numerics::Vector2::new(label.rect.x, label.rect.y);
            self.target
                .DrawTextLayout(origin, &layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            self.target.PopAxisAlignedClip();
        }
        self.target.EndDraw(None, None)
    }
}

pub struct Fonts {
    renderer: Option<TextRenderer>,
    pub title: HFONT,
    pub brand: HFONT,
    pub scene: HFONT,
    pub section: HFONT,
    pub mode: HFONT,
    pub value: HFONT,
    pub heading: HFONT,
    pub nav: HFONT,
    pub nav_active: HFONT,
    pub body: HFONT,
    pub body_semi: HFONT,
    pub small: HFONT,
    pub badge: HFONT,
}

impl Fonts {
    pub unsafe fn new(dpi: i32) -> Self {
        let mut renderer = TextRenderer::new().ok();
        let scale = dpi as f32 / 96.0;
        let mut make = |size: i32, weight: i32, face: &str, spacing: f32| {
            let h = -((size * dpi + 48) / 96);
            let font = CreateFontW(
                h,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                ANTIALIASED_QUALITY.into(),
                0,
                crate::w(face).as_ptr(),
            );
            let family = face.strip_suffix(" Medium").unwrap_or(face);
            if let Some(text) = &mut renderer
                && text
                    .add_font(font, family, size as f32 * scale, weight, spacing * scale)
                    .is_err()
            {
                renderer = None;
            }
            font
        };
        let cn = if std::env::var_os("WINDIR").is_some_and(|dir| {
            std::path::Path::new(&dir)
                .join(r"Fonts\NotoSansSC-VF.ttf")
                .exists()
        }) {
            "Noto Sans SC"
        } else {
            "Microsoft YaHei UI"
        };
        let medium = if cn == "Noto Sans SC" {
            "Noto Sans SC Medium"
        } else {
            cn
        };
        Self {
            title: make(25, 660, cn, 0.625),
            brand: make(21, 680, "Segoe UI", -0.75),
            scene: make(32, 670, cn, 1.12),
            section: make(18, 620, cn, 0.36),
            mode: make(20, 620, cn, 0.2),
            value: make(17, 575, cn, 0.0),
            heading: make(16, 570, cn, 0.0),
            nav: make(15, 480, medium, 0.0),
            nav_active: make(15, 645, cn, 0.0),
            body: make(14, 465, medium, 0.0),
            body_semi: make(14, 580, cn, 0.0),
            small: make(13, 420, medium, 0.0),
            badge: make(12, 530, cn, 0.0),
            renderer,
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [
            self.title,
            self.brand,
            self.scene,
            self.section,
            self.mode,
            self.value,
            self.heading,
            self.nav,
            self.nav_active,
            self.body,
            self.body_semi,
            self.small,
            self.badge,
        ] {
            if !f.is_null() {
                unsafe {
                    DeleteObject(f as _);
                }
            }
        }
    }
}

#[derive(PartialEq, Eq)]
pub struct Thumbnail(Vec<u32>);

impl Thumbnail {
    // A small hint of the selected landscape, mixed into the UI blue only.
    pub fn accent(&self) -> u32 {
        let samples: Vec<[u8; 4]> = self
            .0
            .iter()
            .step_by(37)
            .map(|v| {
                let [_, r, g, b] = v.to_be_bytes();
                [r, g, b, 255]
            })
            .collect();
        let [r, g, b, _] = crate::accent::color(&samples, &[0.; 32]).to_le_bytes();
        let tint = |a: u8, c: u8| ((a as u16 * 3 + c as u16) / 4) as u8;
        let [_, x, y, z] = ACCENT.to_be_bytes();
        u32::from_be_bytes([0, tint(x, r), tint(y, g), tint(z, b)])
    }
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
    labels: Vec<Label>,
    clip: [i32; 4], // x0, y0, x1, y1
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
                biHeight: -h, // top-down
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
            labels: Vec::new(),
            clip: [0, 0, w, h],
        })
    }

    pub fn set_clip(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let nx0 = x0.clamp(0, self.w);
        let ny0 = y0.clamp(0, self.h);
        let nx1 = x1.clamp(nx0, self.w);
        let ny1 = y1.clamp(ny0, self.h);
        self.clip = [nx0, ny0, nx1, ny1];
    }

    pub fn reset_clip(&mut self) {
        self.set_clip(0, 0, self.w, self.h);
    }

    pub fn flush(&self) {
        unsafe {
            GdiFlush();
        }
    }

    pub fn pixels_at(&self, x: i32, y: i32) -> &[u8] {
        assert!((0..self.w).contains(&x) && (0..self.h).contains(&y));
        self.flush();
        let offset = (y * self.w + x) as usize;
        unsafe {
            std::slice::from_raw_parts(
                self.bits.add(offset).cast(),
                (self.w as usize * self.h as usize - offset) * 4,
            )
        }
    }
    pub unsafe fn blit(&self, target: HDC) {
        BitBlt(target, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY);
    }

    // Layered child windows expect premultiplied BGRA, unlike the opaque panel.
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

    #[inline(always)]
    unsafe fn blend_px(&mut self, x: i32, y: i32, rgb: u32, alpha: f32) {
        if alpha <= 0.002 {
            return;
        }
        let a = alpha.min(1.0);
        let idx = (y * self.w + x) as usize;
        let dst = *self.bits.add(idx);
        let sr = ((rgb >> 16) & 0xFF) as f32;
        let sg = ((rgb >> 8) & 0xFF) as f32;
        let sb = (rgb & 0xFF) as f32;
        if a >= 0.998 {
            *self.bits.add(idx) = 0xFF000000 | (rgb & 0x00FFFFFF);
        } else {
            let dr = ((dst >> 16) & 0xFF) as f32;
            let dg = ((dst >> 8) & 0xFF) as f32;
            let db = (dst & 0xFF) as f32;
            let ia = 1.0 - a;
            let r = (sr * a + dr * ia + 0.5) as u32;
            let g = (sg * a + dg * ia + 0.5) as u32;
            let b = (sb * a + db * ia + 0.5) as u32;
            *self.bits.add(idx) = 0xFF000000 | (r << 16) | (g << 8) | b;
        }
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: u32, alpha: f32) {
        let x0 = (x.floor() as i32).max(self.clip[0]);
        let y0 = (y.floor() as i32).max(self.clip[1]);
        let x1 = ((x + w).ceil() as i32).min(self.clip[2]);
        let y1 = ((y + h).ceil() as i32).min(self.clip[3]);
        if x0 >= x1 || y0 >= y1 || alpha <= 0.002 {
            return;
        }
        let solid = 0xFF000000 | (rgb & 0x00FFFFFF);
        unsafe {
            if alpha >= 0.998 {
                for py in y0..y1 {
                    let row = self.bits.add((py * self.w + x0) as usize);
                    for i in 0..(x1 - x0) as usize {
                        *row.add(i) = solid;
                    }
                }
            } else {
                for py in y0..y1 {
                    for px in x0..x1 {
                        self.blend_px(px, py, rgb, alpha);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn round_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<u32>,
        fill_alpha: f32,
        border: Option<u32>,
        border_w: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        let hw = w * 0.5;
        let hh = h * 0.5;
        let cx = x + hw;
        let cy = y + hh;
        let bw = border_w.max(0.0);
        let x0 = ((x - 1.0).floor() as i32).max(self.clip[0]);
        let y0 = ((y - 1.0).floor() as i32).max(self.clip[1]);
        let x1 = ((x + w + 1.0).ceil() as i32).min(self.clip[2]);
        let y1 = ((y + h + 1.0).ceil() as i32).min(self.clip[3]);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let bx = hw - r;
        let by = hh - r;
        let solid_fill = fill
            .filter(|_| fill_alpha >= 0.998)
            .map(|c| 0xFF000000 | (c & 0xFFFFFF));

        unsafe {
            for py in y0..y1 {
                let dy = (py as f32 + 0.5 - cy).abs() - by;
                for px in x0..x1 {
                    let dx = (px as f32 + 0.5 - cx).abs() - bx;
                    // Fast interior solid fill path
                    if dx < -1.0 && dy < -1.0 && bw <= 0.0 {
                        if let Some(c) = solid_fill {
                            *self.bits.add((py * self.w + px) as usize) = c;
                        } else if let Some(c) = fill {
                            self.blend_px(px, py, c, fill_alpha);
                        }
                        continue;
                    }
                    let ox = dx.max(0.0);
                    let oy = dy.max(0.0);
                    let d = (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r;
                    let outer = (0.5 - d).clamp(0.0, 1.0);
                    if outer <= 0.002 {
                        continue;
                    }
                    if let Some(fc) = fill {
                        self.blend_px(px, py, fc, outer * fill_alpha);
                    }
                    if let Some(bc) = border
                        && bw > 0.0
                    {
                        let inner = (0.5 - (d + bw)).clamp(0.0, 1.0);
                        let ring = (outer - inner).clamp(0.0, 1.0);
                        if ring > 0.002 {
                            self.blend_px(px, py, bc, ring);
                        }
                    }
                }
            }
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, rgb: u32, alpha: f32) {
        let x0 = ((cx - r - 1.0).floor() as i32).max(self.clip[0]);
        let y0 = ((cy - r - 1.0).floor() as i32).max(self.clip[1]);
        let x1 = ((cx + r + 1.0).ceil() as i32).min(self.clip[2]);
        let y1 = ((cy + r + 1.0).ceil() as i32).min(self.clip[3]);
        unsafe {
            for py in y0..y1 {
                let dy = py as f32 + 0.5 - cy;
                for px in x0..x1 {
                    let dx = px as f32 + 0.5 - cx;
                    let d = (dx * dx + dy * dy).sqrt() - r;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.002 {
                        self.blend_px(px, py, rgb, cov * alpha);
                    }
                }
            }
        }
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, rgb: u32, alpha: f32) {
        let half = thickness * 0.5;
        let x0 = ((cx - r - half - 1.0).floor() as i32).max(self.clip[0]);
        let y0 = ((cy - r - half - 1.0).floor() as i32).max(self.clip[1]);
        let x1 = ((cx + r + half + 1.0).ceil() as i32).min(self.clip[2]);
        let y1 = ((cy + r + half + 1.0).ceil() as i32).min(self.clip[3]);
        unsafe {
            for py in y0..y1 {
                let dy = py as f32 + 0.5 - cy;
                for px in x0..x1 {
                    let dx = px as f32 + 0.5 - cx;
                    let d = ((dx * dx + dy * dy).sqrt() - r).abs() - half;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.002 {
                        self.blend_px(px, py, rgb, cov * alpha);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        thickness: f32,
        rgb: u32,
        alpha: f32,
    ) {
        let half = thickness * 0.5;
        let pad = half + 1.5;
        let ix0 = (x1.min(x2) - pad).floor() as i32;
        let iy0 = (y1.min(y2) - pad).floor() as i32;
        let ix1 = (x1.max(x2) + pad).ceil() as i32;
        let iy1 = (y1.max(y2) + pad).ceil() as i32;
        let x0 = ix0.max(self.clip[0]);
        let y0 = iy0.max(self.clip[1]);
        let x_end = ix1.min(self.clip[2]);
        let y_end = iy1.min(self.clip[3]);
        let vx = x2 - x1;
        let vy = y2 - y1;
        let len2 = (vx * vx + vy * vy).max(0.0001);
        unsafe {
            for py in y0..y_end {
                let fy = py as f32 + 0.5;
                for px in x0..x_end {
                    let fx = px as f32 + 0.5;
                    let t = (((fx - x1) * vx + (fy - y1) * vy) / len2).clamp(0.0, 1.0);
                    let dx = fx - (x1 + t * vx);
                    let dy = fy - (y1 + t * vy);
                    let d = (dx * dx + dy * dy).sqrt() - half;
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.002 {
                        self.blend_px(px, py, rgb, cov * alpha);
                    }
                }
            }
        }
    }

    pub fn text(&mut self, s: &str, rect: BoxF, font: HFONT, rgb: u32, flags: u32) {
        if s.is_empty()
            || rect.w <= 0.0
            || rect.h <= 0.0
            || rect.bottom() <= self.clip[1] as f32
            || rect.y >= self.clip[3] as f32
        {
            return;
        }
        self.labels.push(Label {
            text: s.encode_utf16().collect(),
            rect,
            clip: self.clip,
            font,
            rgb,
            flags,
        });
    }

    pub unsafe fn draw_labels(&mut self, fonts: &mut Fonts) {
        if let Some(renderer) = &fonts.renderer {
            if renderer.draw(self).is_ok() {
                return;
            }
            fonts.renderer = None;
        }

        // Older Windows versions and failed DC targets retain readable GDI labels.
        for label in &self.labels {
            let [left, top, right, bottom] = label.clip;
            let saved = SaveDC(self.dc);
            IntersectClipRect(self.dc, left, top, right, bottom);
            SelectObject(self.dc, label.font as _);
            SetTextColor(self.dc, colorref(label.rgb));
            let rect = label.rect;
            let mut r = RECT {
                left: rect.x.round() as i32,
                top: rect.y.round() as i32,
                right: rect.right().round() as i32,
                bottom: rect.bottom().round() as i32,
            };
            DrawTextW(
                self.dc,
                label.text.as_ptr(),
                label.text.len() as i32,
                &mut r,
                label.flags | DT_NOPREFIX,
            );
            RestoreDC(self.dc, saved);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_single(
        &mut self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        font: HFONT,
        rgb: u32,
        align: u32,
    ) {
        self.text(
            s,
            BoxF::new(x, y, w, h),
            font,
            rgb,
            align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    pub fn poster(&mut self, image: &Thumbnail, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let scale = (w / 160.).max(h / 90.);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        for py in (y.floor() as i32).max(self.clip[1])..((y + h).ceil() as i32).min(self.clip[3]) {
            for px in
                (x.floor() as i32).max(self.clip[0])..((x + w).ceil() as i32).min(self.clip[2])
            {
                let u = px as f32 + 0.5 - cx;
                let v = py as f32 + 0.5 - cy;
                let a = u.abs() - w * 0.5 + radius;
                let b = v.abs() - h * 0.5 + radius;
                let dist = a.max(b).min(0.) + a.max(0.).hypot(b.max(0.)) - radius;
                if dist >= 0.5 {
                    continue;
                }
                let ix = (80. + u / scale).clamp(0., 159.) as usize;
                let iy = (45. + v / scale).clamp(0., 89.) as usize;
                unsafe { self.blend_px(px, py, image.0[iy * 160 + ix], 0.5 - dist) }
            }
        }
    }

    pub fn draw_logo(&mut self, logo: HICON, cx: f32, cy: f32, size: f32) {
        let x = (cx - size * 0.5).round() as i32;
        let y = (cy - size * 0.5).round() as i32;
        let side = size.round() as i32;
        unsafe {
            DrawIconEx(self.dc, x, y, logo, side, side, 0, null_mut(), DI_NORMAL);
        }
        self.flush();
    }

    fn path(&mut self, x: f32, y: f32, u: f32, rgb: u32, points: &[(f32, f32)]) {
        for pair in points.windows(2) {
            let (a, b) = pair[0];
            let (c, d) = pair[1];
            self.line(
                x + a * u,
                y + b * u,
                x + c * u,
                y + d * u,
                u.max(1.0),
                rgb,
                1.0,
            );
        }
    }

    pub fn draw_icon(&mut self, icon: Icon, cx: f32, cy: f32, s: f32, rgb: u32) {
        self.draw_icon_bg(icon, cx, cy, s, rgb, BG_CARD);
    }

    pub fn draw_icon_bg(&mut self, icon: Icon, cx: f32, cy: f32, s: f32, rgb: u32, bg: u32) {
        let u = s / 16.0;
        let t = (1.10 * u).max(1.0);
        match icon {
            Icon::Moon => {
                self.path(
                    cx,
                    cy,
                    u,
                    rgb,
                    &[
                        (-1., -6.),
                        (-2., -3.),
                        (-1., 1.),
                        (2., 3.),
                        (6., 3.),
                        (3., 6.),
                        (-1., 6.),
                        (-5., 3.),
                        (-6., -1.),
                        (-4., -5.),
                        (-1., -6.),
                    ],
                );
            }
            Icon::Leaf => {
                self.path(cx, cy, u, rgb, &[(-6., 6.), (1., -1.)]);
                self.path(
                    cx,
                    cy,
                    u,
                    rgb,
                    &[
                        (-4., 3.),
                        (-4., 0.),
                        (-2., -3.),
                        (5., -6.),
                        (5., -1.),
                        (3., 3.),
                        (0., 4.),
                        (-2., 4.),
                    ],
                );
            }
            Icon::Sun => {
                self.ring(cx, cy, 3.2 * u, t, rgb, 1.0);
                for i in 0..8 {
                    let (a, b) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    self.line(
                        cx + 5.2 * u * a,
                        cy + 5.2 * u * b,
                        cx + 6.5 * u * a,
                        cy + 6.5 * u * b,
                        t,
                        rgb,
                        1.,
                    );
                }
            }
            Icon::Expand => {
                for a in [-1., 1.] {
                    for b in [-1., 1.] {
                        self.path(
                            cx,
                            cy,
                            u,
                            rgb,
                            &[(2. * a, 6. * b), (6. * a, 6. * b), (6. * a, 2. * b)],
                        );
                    }
                }
            }
            Icon::Battery => {
                self.round_rect(
                    cx - 6.5 * u,
                    cy - 4. * u,
                    11.5 * u,
                    8. * u,
                    1.5 * u,
                    None,
                    1.,
                    Some(rgb),
                    t,
                );
                for dx in [-4., -1.5, 7.] {
                    self.line(
                        cx + dx * u,
                        cy - 1.3 * u,
                        cx + dx * u,
                        cy + 1.3 * u,
                        t,
                        rgb,
                        1.,
                    );
                }
            }
            Icon::Power => {
                self.ring(cx, cy, 5.7 * u, t, rgb, 1.);
                self.fill_rect(cx - 1.9 * u, cy - 7. * u, 3.8 * u, 4. * u, 0xF1F5FF, 1.);
                self.line(cx, cy - 6.5 * u, cx, cy, t, rgb, 1.);
            }
            Icon::Info => {
                self.ring(cx, cy, 6.4 * u, t, rgb, 1.);
                self.circle(cx, cy - 2.8 * u, 0.9 * u, rgb, 1.);
                self.line(cx, cy, cx, cy + 3.2 * u, t, rgb, 1.);
            }
            Icon::Scene => {
                self.path(
                    cx,
                    cy,
                    u,
                    rgb,
                    &[(-6., -3.), (0., -6.), (6., -3.), (0., 0.), (-6., -3.)],
                );
                for dy in [0., 3.] {
                    self.path(cx, cy, u, rgb, &[(-6., dy), (0., dy + 3.), (6., dy)]);
                }
            }
            Icon::Weather => {
                // Warm sun peeking behind top-right of cloud
                let sx = cx + 2.8 * u;
                let sy = cy - 2.6 * u;
                self.circle(sx, sy, 2.5 * u, 0xD98218, 0.92);
                // Cloud outline + soft fill: crisp rounded pill base + 2 overlapping puffs
                self.round_rect(
                    cx - 6.0 * u,
                    cy - 0.5 * u,
                    11.2 * u,
                    5.2 * u,
                    2.6 * u,
                    Some(bg),
                    1.0,
                    Some(rgb),
                    t * 0.95,
                );
                self.circle(cx - 2.6 * u, cy - 0.2 * u, 3.0 * u, bg, 1.0);
                self.circle(cx + 0.8 * u, cy - 1.4 * u, 3.6 * u, bg, 1.0);
                self.ring(cx - 2.6 * u, cy - 0.2 * u, 2.7 * u, t * 0.95, rgb, 1.0);
                self.ring(cx + 0.8 * u, cy - 1.4 * u, 3.3 * u, t * 0.95, rgb, 1.0);
                // Fill inner cloud bottom clean so rings merge into a single cloud silhouette
                self.round_rect(
                    cx - 4.8 * u,
                    cy + 0.2 * u,
                    8.8 * u,
                    3.6 * u,
                    1.8 * u,
                    Some(bg),
                    1.0,
                    None,
                    0.0,
                );
                self.circle(cx - 2.2 * u, cy + 0.2 * u, 2.3 * u, bg, 1.0);
                self.circle(cx + 0.8 * u, cy - 0.8 * u, 2.8 * u, bg, 1.0);
                self.line(
                    cx - 3.6 * u,
                    cy + 4.0 * u,
                    cx + 3.0 * u,
                    cy + 4.0 * u,
                    t * 0.95,
                    rgb,
                    1.0,
                );
            }
            Icon::Monitor => {
                self.round_rect(
                    cx - 6.2 * u,
                    cy - 5.0 * u,
                    12.4 * u,
                    8.6 * u,
                    1.8 * u,
                    None,
                    1.0,
                    Some(rgb),
                    t,
                );
                self.line(cx, cy + 3.6 * u, cx, cy + 5.8 * u, t, rgb, 1.0);
                self.line(
                    cx - 3.2 * u,
                    cy + 5.8 * u,
                    cx + 3.2 * u,
                    cy + 5.8 * u,
                    t,
                    rgb,
                    1.0,
                );
            }
            Icon::Gauge => {
                // Crisp open 240-degree speedometer arc + needle
                let r = 5.4 * u;
                let steps = 14;
                let start = 145.0f32.to_radians();
                let end = 395.0f32.to_radians();
                for i in 0..steps {
                    let a0 = start + (end - start) * (i as f32 / steps as f32);
                    let a1 = start + (end - start) * ((i + 1) as f32 / steps as f32);
                    self.line(
                        cx + r * a0.cos(),
                        cy + 1.1 * u + r * a0.sin(),
                        cx + r * a1.cos(),
                        cy + 1.1 * u + r * a1.sin(),
                        t,
                        rgb,
                        1.0,
                    );
                }
                self.line(cx, cy + 1.4 * u, cx + 3.3 * u, cy - 2.0 * u, t, rgb, 1.0);
                self.circle(cx, cy + 1.4 * u, 1.35 * u, rgb, 1.0);
            }
            Icon::Play => {
                self.line(
                    cx - 2.8 * u,
                    cy - 4.5 * u,
                    cx - 2.8 * u,
                    cy + 4.5 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(cx - 2.8 * u, cy - 4.5 * u, cx + 4.2 * u, cy, t, rgb, 1.0);
                self.line(cx - 2.8 * u, cy + 4.5 * u, cx + 4.2 * u, cy, t, rgb, 1.0);
            }
            Icon::Pause => {
                self.round_rect(
                    cx - 3.8 * u,
                    cy - 4.6 * u,
                    2.4 * u,
                    9.2 * u,
                    1.0 * u,
                    Some(rgb),
                    1.0,
                    None,
                    0.0,
                );
                self.round_rect(
                    cx + 1.4 * u,
                    cy - 4.6 * u,
                    2.4 * u,
                    9.2 * u,
                    1.0 * u,
                    Some(rgb),
                    1.0,
                    None,
                    0.0,
                );
            }
            Icon::Refresh => {
                self.ring(cx, cy, 4.4 * u, t, rgb, 1.0);
                self.line(
                    cx + 2.6 * u,
                    cy - 5.2 * u,
                    cx + 4.8 * u,
                    cy - 2.0 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx + 4.8 * u,
                    cy - 2.0 * u,
                    cx + 1.6 * u,
                    cy - 2.0 * u,
                    t,
                    rgb,
                    1.0,
                );
            }
            Icon::ChevronDown => {
                self.line(cx - 3.8 * u, cy - 1.6 * u, cx, cy + 2.2 * u, t, rgb, 1.0);
                self.line(cx, cy + 2.2 * u, cx + 3.8 * u, cy - 1.6 * u, t, rgb, 1.0);
            }
            Icon::Check => {
                self.line(
                    cx - 4.2 * u,
                    cy + 0.3 * u,
                    cx - 1.2 * u,
                    cy + 3.3 * u,
                    t * 1.15,
                    rgb,
                    1.0,
                );
                self.line(
                    cx - 1.2 * u,
                    cy + 3.3 * u,
                    cx + 4.6 * u,
                    cy - 3.0 * u,
                    t * 1.15,
                    rgb,
                    1.0,
                );
            }
            Icon::Search => {
                self.ring(cx - 1.2 * u, cy - 1.2 * u, 3.8 * u, t, rgb, 1.0);
                self.line(
                    cx + 1.6 * u,
                    cy + 1.6 * u,
                    cx + 5.0 * u,
                    cy + 5.0 * u,
                    t * 1.1,
                    rgb,
                    1.0,
                );
            }
            Icon::Upload => {
                self.line(cx, cy + 2.5 * u, cx, cy - 4.2 * u, t, rgb, 1.0);
                self.line(cx - 3.0 * u, cy - 1.4 * u, cx, cy - 4.4 * u, t, rgb, 1.0);
                self.line(cx + 3.0 * u, cy - 1.4 * u, cx, cy - 4.4 * u, t, rgb, 1.0);
                self.line(
                    cx - 5.2 * u,
                    cy + 2.0 * u,
                    cx - 5.2 * u,
                    cy + 5.0 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx - 5.2 * u,
                    cy + 5.0 * u,
                    cx + 5.2 * u,
                    cy + 5.0 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx + 5.2 * u,
                    cy + 5.0 * u,
                    cx + 5.2 * u,
                    cy + 2.0 * u,
                    t,
                    rgb,
                    1.0,
                );
            }
            Icon::Download => {
                self.line(cx, cy - 4.4 * u, cx, cy + 2.2 * u, t, rgb, 1.0);
                self.line(cx - 3.0 * u, cy - 0.6 * u, cx, cy + 2.4 * u, t, rgb, 1.0);
                self.line(cx + 3.0 * u, cy - 0.6 * u, cx, cy + 2.4 * u, t, rgb, 1.0);
                self.line(
                    cx - 5.2 * u,
                    cy + 2.0 * u,
                    cx - 5.2 * u,
                    cy + 5.0 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx - 5.2 * u,
                    cy + 5.0 * u,
                    cx + 5.2 * u,
                    cy + 5.0 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx + 5.2 * u,
                    cy + 5.0 * u,
                    cx + 5.2 * u,
                    cy + 2.0 * u,
                    t,
                    rgb,
                    1.0,
                );
            }
            Icon::Heart => {
                self.path(
                    cx,
                    cy,
                    u,
                    rgb,
                    &[
                        (0., 5.5),
                        (-5., 1.),
                        (-6., -1.),
                        (-5.5, -3.5),
                        (-4., -5.),
                        (-2., -5.),
                        (0., -3.5),
                        (2., -5.),
                        (4., -5.),
                        (5.5, -3.5),
                        (6., -1.),
                        (5., 1.),
                        (0., 5.5),
                    ],
                );
            }
            Icon::Shuffle => {
                for sign in [-1., 1.] {
                    self.path(
                        cx,
                        cy,
                        u,
                        rgb,
                        &[(4., sign * 1.4), (6., sign * 3.2), (4., sign * 5.)],
                    );
                }
                self.line(
                    cx - 5.0 * u,
                    cy - 3.2 * u,
                    cx - 1.5 * u,
                    cy - 3.2 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx - 1.5 * u,
                    cy - 3.2 * u,
                    cx + 2.2 * u,
                    cy + 3.2 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx + 2.2 * u,
                    cy + 3.2 * u,
                    cx + 5.2 * u,
                    cy + 3.2 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx - 5.0 * u,
                    cy + 3.2 * u,
                    cx - 1.5 * u,
                    cy + 3.2 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx - 1.5 * u,
                    cy + 3.2 * u,
                    cx + 2.2 * u,
                    cy - 3.2 * u,
                    t,
                    rgb,
                    1.0,
                );
                self.line(
                    cx + 2.2 * u,
                    cy - 3.2 * u,
                    cx + 5.2 * u,
                    cy - 3.2 * u,
                    t,
                    rgb,
                    1.0,
                );
            }
        }
    }

    pub fn draw_toggle(&mut self, rect: BoxF, on: bool, hovered: bool, progress: f32) {
        let r = rect.h * 0.5;
        let track = if on {
            if hovered { ACCENT_HOVER } else { ACCENT }
        } else if hovered {
            0x9AAEC2
        } else {
            0xBEC8DA
        };
        self.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            r,
            Some(track),
            1.0,
            None,
            0.0,
        );
        let pad = rect.h * 0.14;
        let kr = r - pad;
        let kx = rect.x + r + (rect.w - 2. * r) * progress;
        self.circle(kx, rect.y + r + 0.6, kr, 0x000000, 0.08);
        self.circle(kx, rect.y + r, kr, 0xFFFFFF, 1.0);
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

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Moon,
    Leaf,
    Sun,
    Expand,
    Battery,
    Power,
    Info,
    Scene,
    Weather,
    Monitor,
    Gauge,
    Play,
    Pause,
    Refresh,
    ChevronDown,
    Check,
    Search,
    Upload,
    Download,
    Heart,
    Shuffle,
}
