//! Draws the settings window with Direct2D, in the units of [`edge_core::panel`].

use std::mem::ManuallyDrop;

use edge_core::panel::{self, enabled, rect, value, Control, Panel, Rect, View, PAD, THUMB};
use edge_core::Edge;
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::{Matrix3x2, Vector2};

use super::theme::{self, Palette};

const REGULAR: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_NORMAL;
const BOLD: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_SEMI_BOLD;

/// Device-independent drawing objects; the target is rebuilt if the graphics device is lost.
pub struct Painter {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    round: ID2D1StrokeStyle,
    font: PCWSTR,
    target: Option<ID2D1HwndRenderTarget>,
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?;
            let font = find_font(&dwrite);
            Ok(Self { d2d, dwrite, round, font, target: None })
        }
    }

    /// Size in pixels; `scale` is pixels per unit.
    pub fn resize(&self, width: u32, height: u32, scale: f32) {
        if let Some(t) = &self.target {
            unsafe {
                let _ = t.Resize(&D2D_SIZE_U { width, height });
                t.SetDpi(96.0 * scale, 96.0 * scale);
            }
        }
    }

    pub fn paint(&mut self, hwnd: HWND, size: (u32, u32), scale: f32, view: &View, panel: &Panel) -> Result<()> {
        let target = match &self.target {
            Some(t) => t.clone(),
            None => {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    dpiX: 96.0 * scale,
                    dpiY: 96.0 * scale,
                    ..Default::default()
                };
                let window = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width: size.0, height: size.1 },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                };
                let t = unsafe { self.d2d.CreateHwndRenderTarget(&props, &window)? };
                self.target.insert(t).clone()
            }
        };
        let colors = theme::palette();
        unsafe {
            target.BeginDraw();
            let drawn = Frame { p: self, t: &target, c: colors, view, panel }.draw();
            let ended = target.EndDraw(None, None);
            if ended.is_err() {
                self.target = None; // device lost: start again on the next paint
            }
            drawn.and(ended)
        }
    }
}

/// Windows 11's interface font, or Windows 10's.
fn find_font(dwrite: &IDWriteFactory) -> PCWSTR {
    let modern = w!("Segoe UI Variable Text");
    let (mut fonts, mut index, mut found) = (None, 0, BOOL(0));
    unsafe {
        let _ = dwrite.GetSystemFontCollection(&mut fonts, false);
        if let Some(fonts) = fonts {
            let _ = fonts.FindFamilyName(modern, &mut index, &mut found);
        }
    }
    if found.as_bool() { modern } else { w!("Segoe UI") }
}

fn d2d(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
    D2D1_ROUNDED_RECT { rect: d2d(r), radiusX: radius, radiusY: radius }
}

fn grow(r: Rect, by: f32) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

fn fade(color: D2D1_COLOR_F, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: alpha, ..color }
}

/// One repaint.
struct Frame<'a> {
    p: &'a Painter,
    t: &'a ID2D1HwndRenderTarget,
    c: Palette,
    view: &'a View,
    panel: &'a Panel,
}

impl Frame<'_> {
    unsafe fn draw(&self) -> Result<()> {
        let c = &self.c;
        self.t.Clear(Some(&c.background));
        self.title()?;
        self.pad()?;
        self.text(self.caption(), Rect::new(16.0, 284.0, 408.0, 18.0), 13.0, REGULAR, Align::Center, c.muted)?;
        self.slider(Control::EdgeWidth, "Edge width", "How far in from each side a slide can start")?;
        self.slider(Control::SlideLength, "Slide length", "How far to slide to go from 0 to 100")?;
        self.switch()?;
        self.footer()?;
        self.focus_ring()
    }

    unsafe fn title(&self) -> Result<()> {
        // The app icon, on the same whole-pixel grid as the 20-pixel icon.
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(16.0 + x, 12.0 + y, w, h);
        self.fill(at(0.0, 0.0, 20.0, 20.0), 5.0, theme::PAD)?;
        self.outline(at(0.5, 0.5, 19.0, 19.0), 4.5, 1.0, fade(theme::rgb(0xFFFFFF), 0.24))?;
        self.fill(at(3.0, 9.0, 3.0, 8.0), 1.5, theme::BRIGHTNESS)?;
        self.fill(at(14.0, 3.0, 3.0, 8.0), 1.5, theme::VOLUME)?;
        self.text("Edge Slider", Rect::new(46.0, 13.0, 200.0, 18.0), 13.0, REGULAR, Align::Left, self.c.ink)?;

        let r = rect(Control::Close, self.view);
        if self.panel.hover == Some(Control::Close) {
            self.fill(r, 0.0, self.c.hover)?;
        }
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.line(x - 4.5, y - 4.5, x + 4.5, y + 4.5, 1.0, self.c.ink)?;
        self.line(x + 4.5, y - 4.5, x - 4.5, y + 4.5, 1.0, self.c.ink)
    }

    unsafe fn pad(&self) -> Result<()> {
        let c = &self.c;
        self.fill(PAD, 28.0, c.pad)?;
        if c.outlines {
            self.outline(grow(PAD, -0.5), 28.0, 1.0, c.on_pad)?;
        }
        if !self.view.touchpad {
            self.text("No touchpad found", Rect::new(48.0, 114.0, 344.0, 24.0), 18.0, BOLD, Align::Center, c.on_pad)?;
            for (i, line) in
                ["Edge Slider needs a Precision", "Touchpad. Check that yours is", "turned on in Windows Settings."]
                    .into_iter()
                    .enumerate()
            {
                let r = Rect::new(48.0, 146.0 + 20.0 * i as f32, 344.0, 20.0);
                self.text(line, r, 14.0, REGULAR, Align::Center, c.pad_muted)?;
            }
            return Ok(());
        }
        for edge in [Edge::Left, Edge::Right] {
            self.level(edge)?;
        }
        let r = rect(Control::Swap, self.view);
        let hover = self.panel.hover == Some(Control::Swap);
        self.fill(r, 22.0, if hover { c.pad_raised_hover } else { c.pad_raised })?;
        if c.outlines {
            self.outline(grow(r, -0.5), 22.0, 1.0, c.on_pad)?;
        }
        let (x, y) = (r.x + 13.0, r.y + 13.0);
        for [x1, y1, x2, y2] in [
            [2.5, 6.0, 15.5, 6.0],
            [12.5, 3.0, 15.5, 6.0],
            [12.5, 9.0, 15.5, 6.0],
            [2.5, 12.0, 15.5, 12.0],
            [5.5, 9.0, 2.5, 12.0],
            [5.5, 15.0, 2.5, 12.0],
        ] {
            self.line(x + x1, y + y1, x + x2, y + y2, 1.5, c.on_pad)?;
        }
        Ok(())
    }

    /// One edge: its bar, name and percentage.
    unsafe fn level(&self, edge: Edge) -> Result<()> {
        let c = &self.c;
        let level = self.view.level(edge);
        let bright = self.view.is_brightness(edge);
        let live = level.is_some() && !self.view.paused;
        let color = match (live, bright) {
            (false, _) => c.pad_off,
            (true, true) => c.brightness,
            (true, false) => c.volume,
        };

        let bar = rect(Control::Level(edge), self.view);
        self.fill(bar, bar.w, c.pad_raised)?;
        if let Some(level) = level.filter(|&l| l > 0) {
            let h = bar.h * level as f32 / 100.0;
            // Low levels are shorter than the bar's round end, so cut them to its shape.
            self.clip(rounded(bar, bar.w), || {
                self.fill(Rect::new(bar.x, bar.bottom() - h, bar.w, h), bar.w, color)
            })?;
        }
        if c.outlines {
            self.outline(grow(bar, -0.5), bar.w, 1.0, c.on_pad)?;
        }

        let name = if bright { "Brightness" } else { "Volume" };
        let gap = 16.0;
        let (text, size, number) = match level {
            Some(l) => (format!("{l}%"), 32.0, if live { c.on_pad } else { c.pad_muted }),
            None => ("Not available".into(), 18.0, c.pad_muted),
        };
        let (align, x, icon) = match edge {
            Edge::Left => (Align::Left, bar.right() + gap, bar.right() + gap),
            Edge::Right => {
                let end = bar.x - gap;
                (Align::Right, end - 180.0, end - self.width(name, 13.0, REGULAR)? - 26.0)
            }
        };
        if bright {
            self.sun(icon, 129.0, color)?;
        } else {
            self.speaker(icon, 129.0, color)?;
        }
        self.text(name, Rect::new(icon + 26.0, 129.0, 100.0, 18.0), 13.0, REGULAR, Align::Left, color)?;
        self.text(&text, Rect::new(x, 151.0, 180.0, 40.0), size, BOLD, align, number)
    }

    unsafe fn sun(&self, x: f32, y: f32, color: D2D1_COLOR_F) -> Result<()> {
        let (cx, cy) = (x + 9.0, y + 9.0);
        self.outline(Rect::new(cx - 3.0, cy - 3.0, 6.0, 6.0), 3.0, 1.5, color)?;
        for i in 0..8 {
            let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            self.line(cx + cos * 5.8, cy + sin * 5.8, cx + cos * 7.2, cy + sin * 7.2, 1.5, color)?;
        }
        Ok(())
    }

    unsafe fn speaker(&self, x: f32, y: f32, color: D2D1_COLOR_F) -> Result<()> {
        let at = |px: f32, py: f32| Vector2 { x: x + px, y: y + py };
        let path = self.p.d2d.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(at(2.5, 7.0), D2D1_FIGURE_BEGIN_HOLLOW);
        for (px, py) in [(2.5, 11.0), (5.2, 11.0), (9.0, 14.0), (9.0, 4.0), (5.2, 7.0)] {
            sink.AddLine(at(px, py));
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        // Sound waves: arcs from top to bottom, given by how far their curve reaches out.
        for (px, top, bottom, out) in [(11.8, 6.7, 11.3, 1.3), (13.9, 4.5, 13.5, 2.5)] {
            let quarter = (bottom - top) / 4.0;
            sink.BeginFigure(at(px, top), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: at(px + out, top + quarter),
                point2: at(px + out, bottom - quarter),
                point3: at(px, bottom),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        self.t.DrawGeometry(&path, &self.brush(color)?, 1.5, &self.p.round);
        Ok(())
    }

    fn caption(&self) -> &'static str {
        let v = self.view;
        if !v.touchpad {
            "Your settings are kept."
        } else if v.paused {
            "Paused. Your touchpad works as usual."
        } else if v.brightness.is_none() {
            "Windows can\u{2019}t change the brightness of this screen."
        } else if v.volume.is_none() {
            "Windows has no sound output to control."
        } else {
            "Slide one finger along an edge."
        }
    }

    unsafe fn slider(&self, control: Control, name: &str, hint: &str) -> Result<()> {
        let c = &self.c;
        let r = rect(control, self.view);
        let Some((now, min, max)) = value(control, self.view) else { return Ok(()) };
        let on = enabled(control, self.view);
        let shade = |color| if on { color } else { fade(color, 0.4) };
        let top = r.y - 26.0;
        self.text(name, Rect::new(r.x, top, 200.0, 20.0), 14.0, BOLD, Align::Left, c.ink)?;
        let percent = format!("{now}% of pad");
        self.text(&percent, Rect::new(r.right() - 150.0, top, 150.0, 20.0), 14.0, REGULAR, Align::Right, c.muted)?;
        self.text(hint, Rect::new(r.x, r.bottom() + 6.0, r.w, 18.0), 13.0, REGULAR, Align::Left, c.muted)?;

        let part = (now - min) as f32 / (max - min) as f32;
        let x = r.x + THUMB + part * (r.w - 2.0 * THUMB);
        let y = r.y + r.h / 2.0;
        self.fill(Rect::new(r.x, y - 2.0, r.w, 4.0), 2.0, shade(c.track))?;
        self.fill(Rect::new(r.x, y - 2.0, x - r.x, 4.0), 2.0, shade(c.ink))?;
        // Cover the line behind the thumb, so a faded thumb doesn't show it.
        self.fill(Rect::new(x - 11.0, y - 11.0, 22.0, 22.0), 11.0, c.background)?;
        self.outline(Rect::new(x - 10.5, y - 10.5, 21.0, 21.0), 10.5, 1.0, shade(c.ink))?;
        let held = self.panel.pressed == Some(control);
        let dot = if held { 5.0 } else { 6.0 };
        self.fill(Rect::new(x - dot, y - dot, 2.0 * dot, 2.0 * dot), dot, shade(c.ink))
    }

    unsafe fn switch(&self) -> Result<()> {
        let c = &self.c;
        let r = rect(Control::Autostart, self.view);
        self.text("Start with Windows", Rect::new(r.x, r.y + 10.0, 250.0, 20.0), 14.0, BOLD, Align::Left, c.ink)?;
        let s = self.switch_rect();
        let knob = |x: f32| Rect::new(x, s.y + 6.0, 12.0, 12.0);
        if self.view.autostart {
            self.fill(s, 12.0, c.ink)?;
            self.fill(knob(s.right() - 18.0), 6.0, c.on_ink)
        } else {
            self.outline(grow(s, -0.75), 12.0, 1.5, c.track)?;
            self.fill(knob(s.x + 6.0), 6.0, c.muted)
        }
    }

    fn switch_rect(&self) -> Rect {
        let r = rect(Control::Autostart, self.view);
        Rect::new(r.right() - 44.0, r.y + 8.0, 44.0, 24.0)
    }

    unsafe fn footer(&self) -> Result<()> {
        let c = &self.c;
        let r = rect(Control::Reset, self.view);
        let on = enabled(Control::Reset, self.view);
        if self.panel.hover == Some(Control::Reset) {
            self.fill(r, 12.0, c.hover)?;
        }
        let ink = if on { c.ink } else { fade(c.ink, 0.4) };
        self.text("Reset", Rect::new(24.0, r.y + 10.0, 60.0, 20.0), 14.0, REGULAR, Align::Left, ink)?;

        let r = rect(Control::Main, self.view);
        let hover = self.panel.hover == Some(Control::Main);
        self.fill(r, 12.0, if hover { fade(c.ink, 0.86) } else { c.ink })?;
        let label = match (self.view.touchpad, self.view.paused) {
            (false, _) => "Check again",
            (true, true) => "Resume",
            (true, false) => "Pause",
        };
        self.text(label, Rect::new(r.x, r.y + 10.0, r.w, 20.0), 14.0, BOLD, Align::Center, c.on_ink)
    }

    unsafe fn focus_ring(&self) -> Result<()> {
        let Some(control) = self.panel.focus_ring() else { return Ok(()) };
        let r = rect(control, self.view);
        let (r, radius, color) = match control {
            Control::Level(_) => (grow(r, 4.0), r.w, self.c.on_pad),
            Control::Swap => (grow(r, 4.0), 26.0, self.c.on_pad),
            Control::EdgeWidth | Control::SlideLength => (Rect::new(r.x - 5.0, r.y - 1.0, r.w + 10.0, 26.0), 13.0, self.c.ink),
            Control::Autostart => (grow(self.switch_rect(), 4.0), 16.0, self.c.ink),
            Control::Reset | Control::Main => (grow(r, 4.0), 16.0, self.c.ink),
            Control::Close => (grow(r, -4.0), 6.0, self.c.ink),
        };
        self.outline(r, radius, 2.0, color)
    }

    unsafe fn brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
        self.t.CreateSolidColorBrush(&color, None)
    }

    unsafe fn fill(&self, r: Rect, radius: f32, color: D2D1_COLOR_F) -> Result<()> {
        self.t.FillRoundedRectangle(&rounded(r, radius), &self.brush(color)?);
        Ok(())
    }

    unsafe fn outline(&self, r: Rect, radius: f32, width: f32, color: D2D1_COLOR_F) -> Result<()> {
        self.t.DrawRoundedRectangle(&rounded(r, radius), &self.brush(color)?, width, None);
        Ok(())
    }

    unsafe fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: D2D1_COLOR_F) -> Result<()> {
        let (a, b) = (Vector2 { x: x1, y: y1 }, Vector2 { x: x2, y: y2 });
        self.t.DrawLine(a, b, &self.brush(color)?, width, &self.p.round);
        Ok(())
    }

    unsafe fn clip(&self, shape: D2D1_ROUNDED_RECT, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        let mask: ID2D1Geometry = self.p.d2d.CreateRoundedRectangleGeometry(&shape)?.into();
        let mut layer = D2D1_LAYER_PARAMETERS {
            contentBounds: shape.rect,
            geometricMask: ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        self.t.PushLayer(&layer, None);
        let drawn = draw();
        self.t.PopLayer();
        ManuallyDrop::drop(&mut layer.geometricMask);
        drawn
    }

    unsafe fn format(&self, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
        let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
        let f = self.p.dwrite.CreateTextFormat(self.p.font, None, weight, style, stretch, size, w!("en-us"))?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }

    unsafe fn width(&self, text: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<f32> {
        let layout = self.p.dwrite.CreateTextLayout(&HSTRING::from(text), &self.format(size, weight)?, 400.0, 100.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m)?;
        Ok(m.width)
    }

    /// Text on one line, centred vertically in `r`.
    unsafe fn text(
        &self,
        text: &str,
        r: Rect,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: Align,
        color: D2D1_COLOR_F,
    ) -> Result<()> {
        let f = self.format(size, weight)?;
        f.SetTextAlignment(match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        })?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let (options, measuring) = (D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        self.t.DrawText(&HSTRING::from(text), &f, &d2d(r), &self.brush(color)?, options, measuring);
        Ok(())
    }
}

/// Window size in pixels at the given scale.
pub fn window_size(scale: f32) -> (i32, i32) {
    ((panel::WIDTH * scale).round() as i32, (panel::HEIGHT * scale).round() as i32)
}
