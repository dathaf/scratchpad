//! Rendering surface: Direct2D draws (in software) into a 32-bit memory bitmap with real
//! per-pixel alpha, which is then copied to the window. With the DWM frame extended over the
//! whole window, that alpha lets the backdrop (Acryl/Mica) show through wherever nothing is drawn.
//!
//! Deliberately no Direct3D: a hardware device loads the GPU vendor's driver into the process
//! (~100 MB with NVIDIA), far more than a text window is worth.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::core::*;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

pub type Color = D2D1_COLOR_F;

pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
}

pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    rgba(r, g, b, 255)
}

/// Gray with alpha, e.g. `gray(0x99, 0xFF)` = 60 % white.
pub fn gray(a: u8, v: u8) -> Color {
    rgba(v, v, v, a)
}

pub fn fade(c: Color, opacity: f32) -> Color {
    Color { a: c.a * opacity, ..c }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

pub fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub struct Gfx {
    pub factory: ID2D1Factory,
    pub dc: ID2D1RenderTarget,
    pub brush: ID2D1SolidColorBrush,
    /// Separate brush for links in the editor; the text layout keeps a reference to it.
    pub link_brush: ID2D1SolidColorBrush,
    /// Likewise for dimmed text (Markdown syntax characters, finished tasks).
    pub muted_brush: ID2D1SolidColorBrush,
    target: ID2D1DCRenderTarget,
    hwnd: HWND,
    memory_dc: HDC,
    bitmap: HBITMAP,
    /// The bitmap's pixels (premultiplied BGRA, top-down), read back for the glass refraction.
    bits: *mut u8,
    previous_bitmap: HGDIOBJ,
    width: i32,
    height: i32,
    dpi: f32,
}

/// The slow part of setting up Direct2D: creating the render target loads Windows' software
/// rasteriser (~10 ms). At startup this runs on a worker thread while the window is created.
pub struct Prepared {
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
}

// The factory is created multi-threaded, so its objects may be handed to and used on another thread.
unsafe impl Send for Prepared {}

impl Prepared {
    /// `factory`: reuse an existing Direct2D factory (second surface, e.g. the menu) instead of creating one.
    pub unsafe fn new(factory: Option<&ID2D1Factory>) -> Result<Self> {
        let factory: ID2D1Factory = match factory {
            Some(factory) => factory.clone(),
            None => D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?,
        };
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            ..Default::default()
        };
        let target = factory.CreateDCRenderTarget(&properties)?;
        Ok(Self { factory, target })
    }
}

impl Gfx {
    pub unsafe fn new(prepared: Prepared, hwnd: HWND, width: u32, height: u32, dpi: f32) -> Result<Self> {
        let Prepared { factory, target } = prepared;
        let dc: ID2D1RenderTarget = target.cast()?;
        // ClearType needs an opaque background; on a transparent surface only grayscale is correct.
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = dc.CreateSolidColorBrush(&rgb(0, 0, 0), None)?;
        let link_brush = dc.CreateSolidColorBrush(&rgb(0, 0, 0), None)?;
        let muted_brush = dc.CreateSolidColorBrush(&rgb(0, 0, 0), None)?;

        let mut gfx = Self {
            factory, dc, brush, link_brush, muted_brush, target, hwnd,
            memory_dc: CreateCompatibleDC(None),
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            previous_bitmap: HGDIOBJ::default(),
            width: 0,
            height: 0,
            dpi: 0.0,
        };
        gfx.resize(width, height, dpi)?;
        Ok(gfx)
    }

    pub unsafe fn resize(&mut self, width: u32, height: u32, dpi: f32) -> Result<()> {
        let (width, height) = (width.max(1) as i32, height.max(1) as i32);
        if width == self.width && height == self.height && dpi == self.dpi {
            return Ok(()); // e.g. restored from minimised: nothing to rebuild
        }
        self.dpi = dpi;
        if width != self.width || height != self.height {
            self.release_bitmap();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            self.bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            self.bits = bits as *mut u8;
            self.previous_bitmap = SelectObject(self.memory_dc, self.bitmap);
            self.width = width;
            self.height = height;
        }
        self.dc.SetDpi(dpi, dpi);
        self.target.BindDC(self.memory_dc, &RECT { left: 0, top: 0, right: width, bottom: height })
    }

    unsafe fn release_bitmap(&mut self) {
        if !self.bitmap.is_invalid() {
            SelectObject(self.memory_dc, self.previous_bitmap);
            let _ = DeleteObject(self.bitmap);
            self.bitmap = HBITMAP::default();
        }
    }

    /// Copies the finished frame, including its alpha channel, to the window.
    /// `area` (pixels) limits the copy to the part that was redrawn.
    pub unsafe fn present(&self, area: Option<RECT>) -> Result<()> {
        let r = area.unwrap_or(RECT { left: 0, top: 0, right: self.width, bottom: self.height });
        let window_dc = GetDC(self.hwnd);
        let result = BitBlt(window_dc, r.left, r.top, r.right - r.left, r.bottom - r.top, self.memory_dc, r.left, r.top, SRCCOPY);
        ReleaseDC(self.hwnd, window_dc);
        result
    }

    /// For a layered popup window: shows the frame at a screen position with per-pixel alpha.
    pub unsafe fn present_layered(&self, x: i32, y: i32) -> Result<()> {
        let screen_dc = GetDC(None);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let result = UpdateLayeredWindow(self.hwnd, screen_dc, Some(&POINT { x, y }), Some(&SIZE { cx: self.width, cy: self.height }),
            self.memory_dc, Some(&POINT { x: 0, y: 0 }), COLORREF(0), Some(&blend), ULW_ALPHA);
        ReleaseDC(None, screen_dc);
        result
    }

    /// Brush running through `stops` (position 0..1, colour) on the line from `from` to `to`.
    pub unsafe fn gradient(&self, from: (f32, f32), to: (f32, f32), stops: &[(f32, Color)]) -> Result<ID2D1LinearGradientBrush> {
        let stops: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|&(position, color)| D2D1_GRADIENT_STOP { position, color }).collect();
        let collection = self.dc.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: from.0, y: from.1 },
            endPoint: D2D_POINT_2F { x: to.0, y: to.1 },
        };
        self.dc.CreateLinearGradientBrush(&properties, None, &collection)
    }

    /// Brush fading vertically from `top` (at y0) to `bottom` (at y1); used for glass highlights.
    unsafe fn vertical_gradient(&self, y0: f32, y1: f32, top: Color, bottom: Color) -> Result<ID2D1LinearGradientBrush> {
        self.gradient((0.0, y0), (0.0, y1), &[(0.0, top), (1.0, bottom)])
    }

    pub unsafe fn stroke_round_brush(&self, r: D2D_RECT_F, radius: f32, brush: impl Param<ID2D1Brush>, width: f32) {
        self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, brush, width, None);
    }

    pub unsafe fn fill_ellipse_brush(&self, cx: f32, cy: f32, rx: f32, ry: f32, brush: impl Param<ID2D1Brush>) {
        self.dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry }, brush);
    }

    /// Starts a panel that is fading in or out: what is drawn until `end_fade` shows at
    /// `opacity`, scaled by `scale` around (cx, cy) and moved down by `dy`.
    pub unsafe fn begin_fade(&self, opacity: f32, scale: f32, cx: f32, cy: f32, dy: f32) -> Result<()> {
        let layer = self.dc.CreateLayer(None)?;
        let parameters = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        self.dc.PushLayer(&parameters, &layer);
        self.dc.SetTransform(&Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: cx * (1.0 - scale), M32: cy * (1.0 - scale) + dy });
        Ok(())
    }

    pub unsafe fn end_fade(&self) {
        self.dc.SetTransform(&Matrix3x2::identity());
        self.dc.PopLayer();
    }

    /// Fills the shapes as one (overlaps covered once) and outlines the merged shape.
    pub unsafe fn fill_union(&self, shapes: &[ID2D1Geometry], fill: Color, edge: Color) -> Result<()> {
        let Some(mut merged) = shapes.first().cloned() else { return Ok(()) };
        for shape in &shapes[1..] {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            merged.CombineWithGeometry(shape, D2D1_COMBINE_MODE_UNION, None, 0.25, &sink)?;
            sink.Close()?;
            merged = path.cast()?;
        }
        self.brush.SetColor(&fill);
        self.dc.FillGeometry(&merged, &self.brush, None);
        self.brush.SetColor(&edge);
        self.dc.DrawGeometry(&merged, &self.brush, 1.0, None);
        Ok(())
    }

    /// Bends what has been drawn so far under the rim of a rounded glass panel outwards, as the
    /// edge of a lens does. Call it outside any clip: it ends the frame drawn so far, reads it
    /// back from memory and puts the bent rim back in. `bezel` and `strength` are in DIPs.
    pub unsafe fn refract(&self, r: D2D_RECT_F, radius: f32, bezel: f32, strength: f32) -> Result<()> {
        let s = self.dpi / 96.0;
        let (x0, y0) = ((r.left * s).floor().max(0.0) as i32, (r.top * s).floor().max(0.0) as i32);
        let (x1, y1) = ((r.right * s).ceil().min(self.width as f32) as i32, (r.bottom * s).ceil().min(self.height as f32) as i32);
        if x1 - x0 < 4 || y1 - y0 < 4 || self.bits.is_null() {
            return Ok(());
        }
        self.dc.EndDraw(None, None)?;
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let stride = self.width as usize * 4;
        let frame = std::slice::from_raw_parts(self.bits, stride * self.height as usize);
        let source = |x: usize, y: usize| &frame[y * stride + x * 4..][..4];
        let mut patch = vec![0u8; w * h * 4];
        let (bezel, strength, radius) = (bezel * s, strength * s, radius * s);
        let (cx, cy) = ((r.left + r.right) * s / 2.0, (r.top + r.bottom) * s / 2.0);
        let (half_w, half_h) = ((r.right - r.left) * s / 2.0, (r.bottom - r.top) * s / 2.0);
        let (max_x, max_y) = (self.width as usize - 1, self.height as usize - 1);
        for py in 0..h {
            for px in 0..w {
                let (fx, fy) = (x0 as usize + px, y0 as usize + py);
                let (x, y) = (fx as f32 + 0.5, fy as f32 + 0.5);
                // Signed distance to the rounded rectangle (negative inside) and its outward normal.
                let (qx, qy) = ((x - cx).abs() - (half_w - radius), (y - cy).abs() - (half_h - radius));
                let (ox, oy) = (qx.max(0.0), qy.max(0.0));
                let corner = (ox * ox + oy * oy).sqrt();
                let depth = radius - corner - qx.max(qy).min(0.0);
                let out = &mut patch[(py * w + px) * 4..][..4];
                if depth <= 0.0 || depth >= bezel {
                    out.copy_from_slice(source(fx, fy));
                    continue;
                }
                let (mut nx, mut ny) = if corner > 0.0 { (ox / corner, oy / corner) } else if qx > qy { (1.0, 0.0) } else { (0.0, 1.0) };
                if x < cx { nx = -nx; }
                if y < cy { ny = -ny; }
                let t = 1.0 - depth / bezel;
                let shift = strength * t * t;
                let sx = (x + nx * shift - 0.5).clamp(0.0, max_x as f32);
                let sy = (y + ny * shift - 0.5).clamp(0.0, max_y as f32);
                let (ix, iy) = (sx as usize, sy as usize);
                let (wx, wy) = (sx - ix as f32, sy - iy as f32);
                let (a, b) = (source(ix, iy), source((ix + 1).min(max_x), iy));
                let (c, d) = (source(ix, (iy + 1).min(max_y)), source((ix + 1).min(max_x), (iy + 1).min(max_y)));
                for k in 0..4 {
                    let top = a[k] as f32 + (b[k] as f32 - a[k] as f32) * wx;
                    let bottom = c[k] as f32 + (d[k] as f32 - c[k] as f32) * wx;
                    out[k] = (top + (bottom - top) * wy).round() as u8;
                }
            }
        }
        self.put_patch(x0, y0, x1, y1, &patch)
    }

    /// Frosted glass: blurs what has been drawn so far inside the rounded rectangle, so text
    /// behind a panel turns into soft colour instead of shining through. `blur` is the
    /// standard deviation in DIPs (as in a CSS `blur()`), `saturation` lifts the colours as
    /// CSS `saturate()` does (1 = unchanged), `amount` 0..1 blends it all in.
    /// Like `refract`, call it outside any clip or layer.
    pub unsafe fn frost(&self, r: D2D_RECT_F, radius: f32, blur: f32, saturation: f32, amount: f32) -> Result<()> {
        let s = self.dpi / 96.0;
        let (x0, y0) = ((r.left * s).floor().max(0.0) as i32, (r.top * s).floor().max(0.0) as i32);
        let (x1, y1) = ((r.right * s).ceil().min(self.width as f32) as i32, (r.bottom * s).ceil().min(self.height as f32) as i32);
        // Three box passes of radius r spread like a Gaussian with variance r(r + 1).
        let sigma = blur * s;
        let box_radius = (((1.0 + 4.0 * sigma * sigma).sqrt() - 1.0) / 2.0).round() as usize;
        if x1 - x0 < 4 || y1 - y0 < 4 || self.bits.is_null() || box_radius == 0 || amount <= 0.0 {
            return Ok(());
        }
        self.dc.EndDraw(None, None)?;
        // Blur a margin around the panel too, so its edge takes in what lies just outside.
        let margin = 3 * box_radius as i32;
        let (bx0, by0) = ((x0 - margin).max(0), (y0 - margin).max(0));
        let (bx1, by1) = ((x1 + margin).min(self.width), (y1 + margin).min(self.height));
        let (bw, bh) = ((bx1 - bx0) as usize, (by1 - by0) as usize);
        let stride = self.width as usize * 4;
        let frame = std::slice::from_raw_parts(self.bits, stride * self.height as usize);
        // A blur this soft looks the same on a coarser grid: blur cells of `step`×`step` pixels.
        let step = (box_radius / 4).clamp(2, 8);
        let (sw, sh) = (bw.div_ceil(step), bh.div_ceil(step));
        let mut small = vec![0u8; sw * sh * 4];
        let mut sums = vec![0u32; sw * 4];
        for y in 0..sh {
            sums.fill(0);
            let first_row = y * step;
            let row_count = step.min(bh - first_row);
            for row in first_row..first_row + row_count {
                let line = &frame[(by0 as usize + row) * stride + bx0 as usize * 4..][..bw * 4];
                for (x, pixel) in line.chunks_exact(4).enumerate() {
                    let cell = &mut sums[(x / step) * 4..][..4];
                    for k in 0..4 { cell[k] += pixel[k] as u32; }
                }
            }
            for x in 0..sw {
                let count = (row_count * step.min(bw - x * step)) as u32;
                for k in 0..4 {
                    small[(y * sw + x) * 4 + k] = ((sums[x * 4 + k] + count / 2) / count) as u8;
                }
            }
        }
        for _ in 0..3 {
            box_blur(&mut small, sw, sh, box_radius.div_ceil(step));
        }
        if saturation != 1.0 {
            saturate(&mut small, saturation);
        }
        // Where each full-resolution pixel samples the coarse picture: the two neighbouring
        // cells and the weight of the second, per column and per row.
        let lookup = |offset: usize, count: usize, size: usize| -> Vec<(usize, usize, f32)> {
            (offset..offset + count).map(|i| {
                let at = ((i as f32 + 0.5) / step as f32 - 0.5).clamp(0.0, (size - 1) as f32);
                let first = at as usize;
                (first, (first + 1).min(size - 1), at - first as f32)
            }).collect()
        };
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let columns = lookup((x0 - bx0) as usize, w, sw);
        let rows = lookup((y0 - by0) as usize, h, sh);
        let mut patch = vec![0u8; w * h * 4];
        let radius = radius * s;
        let (cx, cy) = ((r.left + r.right) * s / 2.0, (r.top + r.bottom) * s / 2.0);
        let (half_w, half_h) = ((r.right - r.left) * s / 2.0, (r.bottom - r.top) * s / 2.0);
        for (py, &(iy, jy, wy)) in rows.iter().enumerate() {
            let fy = y0 as usize + py;
            let qy = (fy as f32 + 0.5 - cy).abs() - (half_h - radius);
            let (upper, lower) = (&small[iy * sw * 4..][..sw * 4], &small[jy * sw * 4..][..sw * 4]);
            let original_row = &frame[fy * stride + x0 as usize * 4..][..w * 4];
            for (px, &(ix, jx, wx)) in columns.iter().enumerate() {
                let qx = (px as f32 + x0 as f32 + 0.5 - cx).abs() - (half_w - radius);
                // Antialiased coverage of the rounded shape; only the rim needs working out.
                let coverage = if qx <= 0.0 && qy <= 0.0 {
                    amount
                } else {
                    let corner = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                    (radius - corner - qx.max(qy).min(0.0)).clamp(0.0, 1.0) * amount
                };
                let out = &mut patch[(py * w + px) * 4..][..4];
                let original = &original_row[px * 4..][..4];
                if coverage <= 0.0 {
                    out.copy_from_slice(original);
                    continue;
                }
                for k in 0..4 {
                    let top = upper[ix * 4 + k] as f32 + (upper[jx * 4 + k] as f32 - upper[ix * 4 + k] as f32) * wx;
                    let bottom = lower[ix * 4 + k] as f32 + (lower[jx * 4 + k] as f32 - lower[ix * 4 + k] as f32) * wx;
                    let soft = top + (bottom - top) * wy;
                    out[k] = (original[k] as f32 + (soft - original[k] as f32) * coverage + 0.5) as u8;
                }
            }
        }
        self.put_patch(x0, y0, x1, y1, &patch)
    }

    /// Restarts drawing after `refract`/`frost` and replaces the pixels (x0, y0)–(x1, y1) with `patch`.
    unsafe fn put_patch(&self, x0: i32, y0: i32, x1: i32, y1: i32, patch: &[u8]) -> Result<()> {
        let s = self.dpi / 96.0;
        let (w, h) = (x1 - x0, y1 - y0);
        self.dc.BeginDraw();
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: self.dpi,
            dpiY: self.dpi,
        };
        let bitmap = self.dc.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(patch.as_ptr() as *const c_void), w as u32 * 4, &properties)?;
        let place = D2D_RECT_F { left: x0 as f32 / s, top: y0 as f32 / s, right: x1 as f32 / s, bottom: y1 as f32 / s };
        // Replace, not blend: clear the area, then put the bent pixels in.
        self.dc.PushAxisAlignedClip(&place, D2D1_ANTIALIAS_MODE_ALIASED);
        self.dc.Clear(None);
        self.dc.DrawBitmap(&bitmap, Some(&place), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        self.dc.PopAxisAlignedClip();
        Ok(())
    }

    /// A one-pixel-wide strip of white that fades out downwards, to be stretched over an area.
    /// Much cheaper per frame than filling the same area with a gradient brush.
    pub unsafe fn fade_strip(&self, top_alpha: f32) -> Result<ID2D1Bitmap> {
        const ROWS: usize = 64;
        let mut pixels = [0u8; ROWS * 4];
        for (row, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let t = row as f32 / (ROWS - 1) as f32;
            // Premultiplied white: all four channels equal the alpha.
            let alpha = (top_alpha * (1.0 - t).powf(1.4) * 255.0).round() as u8;
            pixel.fill(alpha);
        }
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        self.dc.CreateBitmap(D2D_SIZE_U { width: 1, height: ROWS as u32 }, Some(pixels.as_ptr() as *const c_void), 4, &properties)
    }

    /// A bitmap from premultiplied BGRA pixels at the surface's resolution.
    pub unsafe fn bitmap(&self, w: usize, h: usize, pixels: &[u8]) -> Result<ID2D1Bitmap> {
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: self.dpi,
            dpiY: self.dpi,
        };
        self.dc.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(pixels.as_ptr() as *const c_void), w as u32 * 4, &properties)
    }

    pub fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    pub unsafe fn draw_stretched(&self, bitmap: &ID2D1Bitmap, r: D2D_RECT_F) {
        self.dc.DrawBitmap(bitmap, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }

    pub unsafe fn fill_round_gradient(&self, r: D2D_RECT_F, radius: f32, top: Color, bottom: Color) {
        if let Ok(brush) = self.vertical_gradient(r.top, r.bottom, top, bottom) {
            self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &brush);
        }
    }

    pub unsafe fn fill_rect(&self, r: D2D_RECT_F, c: Color) {
        self.brush.SetColor(&c);
        self.dc.FillRectangle(&r, &self.brush);
    }

    pub unsafe fn fill_round(&self, r: D2D_RECT_F, radius: f32, c: Color) {
        self.brush.SetColor(&c);
        self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &self.brush);
    }

    pub unsafe fn stroke_round(&self, r: D2D_RECT_F, radius: f32, c: Color, width: f32) {
        self.brush.SetColor(&c);
        self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &self.brush, width, None);
    }

    pub unsafe fn fill_circle(&self, cx: f32, cy: f32, radius: f32, c: Color) {
        self.brush.SetColor(&c);
        self.dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: radius, radiusY: radius }, &self.brush);
    }

    pub unsafe fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color, width: f32) {
        self.brush.SetColor(&c);
        self.dc.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &self.brush, width, None);
    }

    /// Single- or multi-line text, vertically centred in `r`.
    pub unsafe fn text(&self, s: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, c: Color, align: DWRITE_TEXT_ALIGNMENT) {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let _ = format.SetTextAlignment(align);
        let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        self.brush.SetColor(&c);
        self.dc.DrawText(&wide, format, &r, &self.brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
    }
}

/// Pushes premultiplied BGRA colours away from their grey (Rec. 709 luma) by `factor`.
fn saturate(pixels: &mut [u8], factor: f32) {
    for pixel in pixels.chunks_exact_mut(4) {
        let (b, g, r, a) = (pixel[0] as f32, pixel[1] as f32, pixel[2] as f32, pixel[3] as f32);
        let luma = 0.0722 * b + 0.7152 * g + 0.2126 * r;
        for (k, c) in [b, g, r].into_iter().enumerate() {
            pixel[k] = (luma + (c - luma) * factor).clamp(0.0, a).round() as u8;
        }
    }
}

/// A soft drop shadow for a rounded panel, as CSS `box-shadow: 0 <offset> <blur> black` draws
/// it: premultiplied pixels for the panel's size grown by `pad` on every side, `alpha` at most,
/// and clear under the panel itself so translucent glass is not darkened from below.
/// All lengths in pixels.
pub fn shadow_pixels(w: f32, h: f32, radius: f32, offset: f32, blur: f32, alpha: f32, pad: usize) -> (usize, usize, Vec<u8>) {
    let (pw, ph) = (w.ceil() as usize + 2 * pad, h.ceil() as usize + 2 * pad);
    let mut pixels = vec![0u8; pw * ph * 4];
    // Signed distance to the rounded rectangle centred at (cx, cy); negative inside.
    let distance = |x: f32, y: f32, cy: f32| {
        let (qx, qy) = ((x - pw as f32 / 2.0).abs() - (w / 2.0 - radius), (y - cy).abs() - (h / 2.0 - radius));
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
    };
    let sigma = (blur / 2.0).max(0.5);
    for py in 0..ph {
        for px in 0..pw {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let outside = distance(x, y, ph as f32 / 2.0).clamp(0.0, 1.0);
            if outside <= 0.0 {
                continue;
            }
            // Logistic stand-in for the Gaussian's cumulative curve.
            let shade = 1.0 / (1.0 + (1.702 * distance(x, y, ph as f32 / 2.0 + offset) / sigma).exp());
            pixels[(py * pw + px) * 4 + 3] = (alpha * shade * outside * 255.0).round() as u8;
        }
    }
    (pw, ph, pixels)
}

/// One horizontal and one vertical box-blur pass of `radius` pixels over a BGRA image,
/// with running sums so the cost does not grow with the radius. Edges repeat the last pixel.
fn box_blur(pixels: &mut [u8], w: usize, h: usize, radius: usize) {
    let window = (2 * radius + 1) as u32;
    let mut line: Vec<[u8; 4]> = Vec::new();
    let mut pass = |pixels: &mut [u8], count: usize, length: usize, step: usize, line_step: usize| {
        for i in 0..count {
            let base = i * line_step;
            line.clear();
            line.extend((0..length).map(|j| {
                let at = base + j * step;
                [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
            }));
            let last = length - 1;
            let mut sum = [0u32; 4];
            for j in 0..=2 * radius {
                let p = line[j.saturating_sub(radius).min(last)];
                for k in 0..4 { sum[k] += p[k] as u32; }
            }
            for j in 0..length {
                let at = base + j * step;
                for k in 0..4 {
                    pixels[at + k] = ((sum[k] + window / 2) / window) as u8;
                }
                let (leaving, entering) = (line[j.saturating_sub(radius)], line[(j + radius + 1).min(last)]);
                for k in 0..4 { sum[k] = sum[k] + entering[k] as u32 - leaving[k] as u32; }
            }
        }
    };
    pass(pixels, h, w, 4, w * 4);
    pass(pixels, w, h, w * 4, 4);
}

impl Drop for Gfx {
    fn drop(&mut self) {
        unsafe {
            self.release_bitmap();
            let _ = DeleteDC(self.memory_dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{box_blur, saturate, shadow_pixels};

    #[test]
    fn shadow_is_clear_under_the_panel_and_falls_below_it() {
        let (pw, ph, pixels) = shadow_pixels(40.0, 20.0, 6.0, 8.0, 20.0, 0.5, 20);
        let alpha = |x: usize, y: usize| pixels[(y * pw + x) * 4 + 3];
        assert_eq!((pw, ph), (80, 60));
        assert_eq!(alpha(40, 30), 0);
        // Below the panel the shadow is darker than the same distance above it.
        assert!(alpha(40, 52) > alpha(40, 7));
        assert!(alpha(40, 52) <= 128);
    }

    #[test]
    fn saturate_leaves_grey_alone_and_keeps_colour_inside_alpha() {
        let mut pixels = [100, 100, 100, 200, 20, 60, 180, 200];
        saturate(&mut pixels, 1.4);
        assert_eq!(&pixels[..4], &[100, 100, 100, 200]);
        assert!(pixels[6] > 180 && pixels[6] <= 200 && pixels[4] < 20);
    }

    #[test]
    fn box_blur_keeps_flat_areas_and_spreads_a_dot() {
        let mut flat = vec![77u8; 9 * 5 * 4];
        box_blur(&mut flat, 9, 5, 2);
        assert!(flat.iter().all(|&v| v == 77));

        let (w, h) = (11, 11);
        let mut dot = vec![0u8; w * h * 4];
        dot[(5 * w + 5) * 4..][..4].fill(250);
        box_blur(&mut dot, w, h, 1);
        // 250 spread evenly over a 3×3 square.
        assert_eq!(dot[(5 * w + 5) * 4], 28);
        assert_eq!(dot[(4 * w + 6) * 4 + 3], 28);
        assert_eq!(dot[(5 * w + 7) * 4], 0);
    }
}
