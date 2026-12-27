use nullshell::scene::{Bounds, Scene, Shape};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Gdi::*,
        },
    },
    core::{Result, w},
};

/// All COM interfaces live on the UI thread until target loss or WM_DESTROY.
pub struct Renderer {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    write: IDWriteFactory,
    fonts: Vec<(f32, bool, IDWriteTextFormat)>,
    pixels: D2D_SIZE_U,
}

impl Renderer {
    pub fn create(hwnd: HWND, pixels: D2D_SIZE_U) -> Result<Self> {
        // SAFETY: live application HWND, initialized STA, structs are input
        // only. windows-rs owns each returned interface and releases on drop.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES::default(),
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: pixels,
                    ..Default::default()
                },
            )?;
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                target,
                brush,
                write,
                fonts: vec![],
                pixels,
            })
        }
    }

    fn font(&mut self, size: f32, center: bool) -> Result<IDWriteTextFormat> {
        if let Some((_, _, font)) = self
            .fonts
            .iter()
            .find(|(s, c, _)| *s == size && *c == center)
        {
            return Ok(font.clone());
        }
        // SAFETY: static NUL-terminated strings. DirectWrite uses its system
        // collection, and formats are cached for the small fixed set of sizes.
        unsafe {
            let font = self.write.CreateTextFormat(
                w!("Segoe UI"),
                None,
                if size >= 20. {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("ru-RU"),
            )?;
            font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if center {
                font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            self.fonts.push((size, center, font.clone()));
            Ok(font)
        }
    }

    pub fn paint(&mut self, scene: &Scene, pixels: D2D_SIZE_U, scale: f32) -> Result<()> {
        // SAFETY: rendering is serialized by WM_PAINT. Resize occurs outside
        // the draw pair. Even format creation errors still reach EndDraw.
        unsafe {
            if self.pixels.width != pixels.width || self.pixels.height != pixels.height {
                self.target.Resize(&pixels)?;
                self.pixels = pixels;
            }
            self.target.SetDpi(96. * scale, 96. * scale);
            self.target.BeginDraw();
            let result = scene.shapes.iter().try_for_each(|shape| -> Result<()> {
                match shape {
                    Shape::Box {
                        area,
                        radius,
                        color,
                    } => {
                        self.brush.SetColor(&rgba(*color));
                        self.target.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: rect(*area),
                                radiusX: *radius,
                                radiusY: *radius,
                            },
                            &self.brush,
                        );
                    }
                    Shape::Label {
                        area,
                        text,
                        size,
                        color,
                        center,
                    } => {
                        let font = self.font(*size, *center)?;
                        self.brush.SetColor(&rgba(*color));
                        self.target.DrawText(
                            &text.encode_utf16().collect::<Vec<_>>(),
                            &font,
                            &rect(*area),
                            &self.brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                Ok(())
            });
            self.target.EndDraw(None, None)?;
            result
        }
    }
}

fn rgba(color: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (color >> 16) as f32 / 255.,
        g: ((color >> 8) & 255) as f32 / 255.,
        b: (color & 255) as f32 / 255.,
        a: 1.,
    }
}
fn rect(a: Bounds) -> D2D_RECT_F {
    D2D_RECT_F {
        left: a.x,
        top: a.y,
        right: a.x + a.w,
        bottom: a.y + a.h,
    }
}
fn bgr(color: u32) -> COLORREF {
    COLORREF(color.swap_bytes() >> 8)
}

pub fn fallback(dc: HDC, scene: &Scene, scale: f32) {
    let px = |v: f32| (v * scale).round() as i32;
    let bounds = |a: Bounds| RECT {
        left: px(a.x),
        top: px(a.y),
        right: px(a.x + a.w),
        bottom: px(a.y + a.h),
    };
    // SAFETY: HDC borrowed from BeginPaint. Stock objects are borrowed;
    // every owned font is deselected before deletion and the DC is restored.
    unsafe {
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SelectObject(dc, GetStockObject(NULL_PEN));
        SetBkMode(dc, TRANSPARENT);
        for shape in &scene.shapes {
            match shape {
                Shape::Box {
                    area,
                    color,
                    radius,
                } => {
                    let r = bounds(*area);
                    SetDCBrushColor(dc, bgr(*color));
                    let d = px(radius * 2.).max(1);
                    let _ = RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, d, d);
                }
                Shape::Label {
                    area,
                    text,
                    size,
                    color,
                    center,
                } => {
                    let font = CreateFontW(
                        -px(*size),
                        0,
                        0,
                        0,
                        if *size >= 20. { 600 } else { 400 },
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        0,
                        w!("Segoe UI"),
                    );
                    let old = SelectObject(dc, font.into());
                    SetTextColor(dc, bgr(*color));
                    let align = if *center { DT_CENTER } else { DT_LEFT };
                    DrawTextW(
                        dc,
                        &mut text.encode_utf16().collect::<Vec<_>>(),
                        &mut bounds(*area),
                        align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    );
                    if !old.is_invalid() {
                        SelectObject(dc, old);
                    }
                    if !font.is_invalid() {
                        let _ = DeleteObject(font.into());
                    }
                }
            }
        }
        let _ = RestoreDC(dc, saved);
    }
}
