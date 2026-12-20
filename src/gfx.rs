// Copyright © 2026 鹤仙人
use std::collections::HashMap;
use std::ptr::null_mut;

use windows_sys::Win32::Graphics::GdiPlus::*;

pub fn init_gdiplus() -> usize {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token: usize = 0;
    unsafe {
        GdiplusStartup(&mut token, &input, null_mut());
    }
    token
}

pub fn shutdown_gdiplus(token: usize) {
    if token != 0 {
        unsafe {
            GdiplusShutdown(token);
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Copy, Clone, Debug)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

pub struct Painter {
    image: *mut GpBitmap,
    g: *mut GpGraphics,
    fonts: HashMap<(i32, bool), (*mut GpFontFamily, *mut GpFont)>,
}

impl Painter {
    pub fn new(bits: *mut u8, width: i32, height: i32, scale: f32) -> Self {
        let mut image: *mut GpBitmap = null_mut();
        let mut g: *mut GpGraphics = null_mut();
        unsafe {
            GdipCreateBitmapFromScan0(
                width,
                height,
                width * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                bits as *const u8,
                &mut image,
            );
            if !image.is_null() {
                GdipGetImageGraphicsContext(image as *mut GpImage, &mut g);
            }
            if !g.is_null() {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias8x8);
                GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
                GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
                GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
                if (scale - 1.0).abs() > 0.001 {
                    GdipScaleWorldTransform(g, scale, scale, MatrixOrderAppend);
                }
            }
        }
        Self {
            image,
            g,
            fonts: HashMap::new(),
        }
    }

    fn font(&mut self, size: f32, bold: bool) -> *mut GpFont {
        let key = ((size * 10.0).round() as i32, bold);
        if let Some((_, font)) = self.fonts.get(&key) {
            return *font;
        }
        let names = ["Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"];
        let mut family: *mut GpFontFamily = null_mut();
        for name in names {
            let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                GdipCreateFontFamilyFromName(w.as_ptr(), null_mut(), &mut family);
            }
            if !family.is_null() {
                break;
            }
        }
        if family.is_null() {
            return null_mut();
        }
        let mut font: *mut GpFont = null_mut();
        unsafe {
            GdipCreateFont(
                family,
                size,
                if bold { 1 } else { 0 },
                UnitPixel,
                &mut font,
            );
        }
        if font.is_null() {
            unsafe {
                GdipDeleteFontFamily(family);
            }
            return null_mut();
        }
        self.fonts.insert(key, (family, font));
        font
    }

    fn format(&self, align: HAlign, valign: VAlign) -> (*mut GpStringFormat, bool) {
        let mut fmt: *mut GpStringFormat = null_mut();
        unsafe {
            GdipCreateStringFormat(0, 0, &mut fmt);
            if fmt.is_null() {
                return (fmt, false);
            }
            GdipSetStringFormatFlags(fmt, StringFormatFlagsNoWrap as i32);
            GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
            GdipSetStringFormatAlign(
                fmt,
                match align {
                    HAlign::Left => StringAlignmentNear,
                    HAlign::Center => StringAlignmentCenter,
                    HAlign::Right => StringAlignmentFar,
                },
            );
            GdipSetStringFormatLineAlign(
                fmt,
                match valign {
                    VAlign::Top => StringAlignmentNear,
                    VAlign::Middle => StringAlignmentCenter,
                    VAlign::Bottom => StringAlignmentFar,
                },
            );
        }
        (fmt, true)
    }

    pub fn fill_bg_gradient(&self, w: f32, h: f32, c1: u32, c2: u32) {
        if self.g.is_null() {
            return;
        }
        unsafe {
            let mut brush: *mut GpLineGradient = null_mut();
            let rect = RectF {
                X: 0.0,
                Y: 0.0,
                Width: w,
                Height: h,
            };
            if GdipCreateLineBrushFromRect(
                &rect,
                c1,
                c2,
                LinearGradientModeForwardDiagonal,
                WrapModeTile,
                &mut brush,
            ) == 0
            {
                GdipFillRectangle(
                    self.g,
                    brush as *mut GpBrush,
                    0.0,
                    0.0,
                    w,
                    h,
                );
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    pub fn radial_glow(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        if self.g.is_null() {
            return;
        }
        unsafe {
            let mut path: *mut GpPath = null_mut();
            if GdipCreatePath(FillModeWinding, &mut path) != 0 || path.is_null() {
                return;
            }
            GdipAddPathEllipse(path, cx - radius, cy - radius, radius * 2.0, radius * 2.0);
            let mut brush: *mut GpPathGradient = null_mut();
            if GdipCreatePathGradientFromPath(path, &mut brush) == 0 && !brush.is_null() {
                let center = color;
                let surround = color & 0x00FF_FFFF;
                let mut count = 1;
                GdipSetPathGradientCenterColor(brush, center);
                GdipSetPathGradientSurroundColorsWithCount(brush, &surround, &mut count);
                GdipFillPath(self.g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    fn round_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
        let mut path: *mut GpPath = null_mut();
        unsafe {
            if GdipCreatePath(FillModeWinding, &mut path) != 0 || path.is_null() {
                return null_mut();
            }
            let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
            if r <= 0.01 {
                GdipAddPathRectangle(path, x, y, w, h);
                return path;
            }
            let d = r * 2.0;
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathLine(path, x + r, y, x + w - r, y);
            GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathLine(path, x + w, y + r, x + w, y + h - r);
            GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathLine(path, x + w - r, y + h, x + r, y + h);
            GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
            GdipAddPathLine(path, x, y + h - r, x, y + r);
            GdipClosePathFigure(path);
        }
        path
    }

    pub fn fill_round(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        if self.g.is_null() || w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            let path = Self::round_path(x, y, w, h, r);
            if path.is_null() {
                return;
            }
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    pub fn fill_round_gradient(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        c1: u32,
        c2: u32,
        diagonal: bool,
    ) {
        if self.g.is_null() || w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            let path = Self::round_path(x, y, w, h, r);
            if path.is_null() {
                return;
            }
            let rect = RectF {
                X: x,
                Y: y,
                Width: w,
                Height: h,
            };
            let mut brush: *mut GpLineGradient = null_mut();
            let mode = if diagonal {
                LinearGradientModeForwardDiagonal
            } else {
                LinearGradientModeHorizontal
            };
            if GdipCreateLineBrushFromRect(&rect, c1, c2, mode, WrapModeTile, &mut brush) == 0
                && !brush.is_null()
            {
                GdipFillPath(self.g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    pub fn stroke_round(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: u32,
        width: f32,
    ) {
        if self.g.is_null() || w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            let path = Self::round_path(x, y, w, h, r);
            if path.is_null() {
                return;
            }
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipDrawPath(self.g, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        self.fill_round(cx - radius, cy - radius, radius * 2.0, radius * 2.0, radius, color);
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, radius: f32, color: u32, width: f32) {
        self.stroke_round(
            cx - radius,
            cy - radius,
            radius * 2.0,
            radius * 2.0,
            radius,
            color,
            width,
        );
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        if self.g.is_null() {
            return;
        }
        unsafe {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipDrawLine(self.g, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }

    pub fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        bold: bool,
        color: u32,
        align: HAlign,
        valign: VAlign,
    ) {
        if self.g.is_null() || text.is_empty() {
            return;
        }
        let font = self.font(size, bold);
        if font.is_null() {
            return;
        }
        let (fmt, ok) = self.format(align, valign);
        if !ok || fmt.is_null() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let rect = RectF {
            X: x,
            Y: y,
            Width: w.max(1.0),
            Height: h.max(1.0),
        };
        unsafe {
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                GdipDrawString(
                    self.g,
                    wide.as_ptr(),
                    -1,
                    font,
                    &rect,
                    fmt,
                    brush as *mut GpBrush,
                );
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeleteStringFormat(fmt);
        }
    }

    pub fn measure_text_width(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        if self.g.is_null() || text.is_empty() {
            return 0.0;
        }
        let font = self.font(size, bold);
        if font.is_null() {
            return 0.0;
        }
        let (fmt, ok) = self.format(HAlign::Left, VAlign::Top);
        if !ok || fmt.is_null() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let layout = RectF {
            X: 0.0,
            Y: 0.0,
            Width: 4096.0,
            Height: 512.0,
        };
        let mut bounds = RectF {
            X: 0.0,
            Y: 0.0,
            Width: 0.0,
            Height: 0.0,
        };
        unsafe {
            GdipMeasureString(
                self.g,
                wide.as_ptr(),
                -1,
                font,
                &layout,
                fmt,
                &mut bounds,
                null_mut(),
                null_mut(),
            );
            GdipDeleteStringFormat(fmt);
        }
        bounds.Width
    }

    pub fn wrap_lines(
        &mut self,
        text: &str,
        size: f32,
        bold: bool,
        max_width: f32,
        max_lines: usize,
    ) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        for ch in text.chars() {
            if ch == '\n' {
                lines.push(std::mem::take(&mut current));
                continue;
            }
            let mut candidate = current.clone();
            candidate.push(ch);
            if !current.is_empty() && self.measure_text_width(&candidate, size, bold) > max_width {
                lines.push(current);
                current = String::new();
                current.push(ch);
                if lines.len() >= max_lines {
                    break;
                }
            } else {
                current = candidate;
            }
        }
        if lines.len() < max_lines && !current.is_empty() {
            lines.push(current);
        }
        lines
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        for (_, (family, font)) in self.fonts.drain() {
            unsafe {
                if !font.is_null() {
                    GdipDeleteFont(font);
                }
                if !family.is_null() {
                    GdipDeleteFontFamily(family);
                }
            }
        }
        if !self.g.is_null() {
            unsafe {
                GdipDeleteGraphics(self.g);
            }
        }
        if !self.image.is_null() {
            unsafe {
                GdipDisposeImage(self.image as *mut GpImage);
            }
        }
    }
}
