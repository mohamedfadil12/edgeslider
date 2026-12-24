//! The settings window without its drawing: where each control is, and what the
//! mouse and keyboard do to it. Sizes are in device-independent pixels.

use crate::settings::{Settings, EDGE_WIDTH, SLIDE_LENGTH};
use crate::Edge;

pub const WIDTH: f32 = 440.0;
pub const HEIGHT: f32 = 648.0;
pub const TITLE_HEIGHT: f32 = 44.0;
pub const PAD: Rect = Rect::new(24.0, 48.0, 392.0, 224.0);
/// Space between the pad's border and a level bar.
const BAR_INSET: f32 = 12.0;
/// Radius of a slider's thumb; its centre stays this far inside the track.
pub const THUMB: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Level(Edge),
    Swap,
    EdgeWidth,
    SlideLength,
    Autostart,
    Reset,
    /// Pause, Resume or Check again.
    Main,
    Close,
}

/// Tab order.
const CONTROLS: [Control; 9] = [
    Control::Level(Edge::Left),
    Control::Level(Edge::Right),
    Control::Swap,
    Control::EdgeWidth,
    Control::SlideLength,
    Control::Autostart,
    Control::Reset,
    Control::Main,
    Control::Close,
];

/// What the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub settings: Settings,
    /// `None` when Windows can't read or change this level.
    pub brightness: Option<u8>,
    pub volume: Option<u8>,
    pub paused: bool,
    pub touchpad: bool,
    pub autostart: bool,
}

impl View {
    pub fn is_brightness(&self, edge: Edge) -> bool {
        edge == self.settings.brightness_edge
    }
    pub fn level(&self, edge: Edge) -> Option<u8> {
        if self.is_brightness(edge) { self.brightness } else { self.volume }
    }
}

/// What the user asked for; the app carries it out and updates the [`View`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    SetBrightness(u8),
    SetVolume(u8),
    SetSettings(Settings),
    SetAutostart(bool),
    SetPaused(bool),
    FindTouchpad,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Tab { back: bool },
    Activate,
    Escape,
    /// Arrows and Page Up / Page Down, in steps of the value.
    Step(i32),
    Min,
    Max,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Panel {
    pub hover: Option<Control>,
    pub pressed: Option<Control>,
    focus: Option<Control>,
    /// The focus ring only shows once the keyboard is used.
    keyboard: bool,
}

impl Panel {
    /// The control to draw a focus ring on.
    pub fn focus_ring(&self) -> Option<Control> {
        self.focus.filter(|_| self.keyboard)
    }

    pub fn mouse_down(&mut self, x: f32, y: f32, view: &View) -> Option<Intent> {
        let hit = hit(x, y, view);
        self.pressed = hit;
        self.hover = hit;
        self.keyboard = false;
        if hit.is_some() {
            self.focus = hit;
        }
        self.drag(x, y, view)
    }

    pub fn mouse_move(&mut self, x: f32, y: f32, view: &View) -> Option<Intent> {
        self.hover = hit(x, y, view);
        self.drag(x, y, view)
    }

    /// Buttons act on release, and only if the mouse is still on them.
    pub fn mouse_up(&mut self, x: f32, y: f32, view: &View) -> Option<Intent> {
        let pressed = self.pressed.take()?;
        (hit(x, y, view) == Some(pressed)).then(|| activate(pressed, view)).flatten()
    }

    /// The mouse left the window, or the press was taken away.
    pub fn mouse_leave(&mut self) {
        self.hover = None;
        self.pressed = None;
    }

    fn drag(&self, x: f32, y: f32, view: &View) -> Option<Intent> {
        let control = self.pressed.filter(|&c| enabled(c, view))?;
        let r = rect(control, view);
        let part = match control {
            Control::Level(_) => (r.bottom() - y) / r.h,
            Control::EdgeWidth | Control::SlideLength => (x - r.x - THUMB) / (r.w - 2.0 * THUMB),
            _ => return None,
        };
        let (_, min, max) = value(control, view)?;
        let target = min as f32 + part.clamp(0.0, 1.0) * (max - min) as f32;
        set(control, target.round() as i32, view)
    }

    pub fn key(&mut self, key: Key, view: &View) -> Option<Intent> {
        if key == Key::Escape {
            return Some(Intent::Close);
        }
        self.keyboard = true;
        if let Key::Tab { back } = key {
            self.focus = next(self.focus, back, view);
            return None;
        }
        let focus = self.focus.filter(|&c| enabled(c, view))?;
        if key == Key::Activate {
            return activate(focus, view);
        }
        let (now, min, max) = value(focus, view)?;
        let target = match key {
            Key::Step(n) => now as i32 + n,
            Key::Min => min as i32,
            _ => max as i32,
        };
        set(focus, target, view)
    }
}

fn next(from: Option<Control>, back: bool, view: &View) -> Option<Control> {
    let n = CONTROLS.len();
    let start = from.and_then(|f| CONTROLS.iter().position(|&c| c == f));
    (1..=n)
        .map(|step| match (start, back) {
            (Some(i), false) => (i + step) % n,
            (Some(i), true) => (i + n - step) % n,
            (None, false) => step - 1,
            (None, true) => n - step,
        })
        .map(|i| CONTROLS[i])
        .find(|&c| enabled(c, view))
}

/// Visible and usable.
pub fn enabled(control: Control, view: &View) -> bool {
    match control {
        Control::Level(edge) => view.touchpad && !view.paused && view.level(edge).is_some(),
        Control::Swap | Control::EdgeWidth | Control::SlideLength | Control::Reset => view.touchpad,
        Control::Autostart | Control::Main | Control::Close => true,
    }
}

pub fn hit(x: f32, y: f32, view: &View) -> Option<Control> {
    CONTROLS.into_iter().find(|&c| enabled(c, view) && rect(c, view).contains(x, y))
}

pub fn rect(control: Control, view: &View) -> Rect {
    match control {
        Control::Level(edge) => {
            // The bar grows with the edge zone it stands for.
            let w = (PAD.w * view.settings.edge_width as f32 / 100.0 - 5.0).round();
            let x = match edge {
                Edge::Left => PAD.x + BAR_INSET,
                Edge::Right => PAD.right() - BAR_INSET - w,
            };
            Rect::new(x, PAD.y + BAR_INSET, w, PAD.h - 2.0 * BAR_INSET)
        }
        Control::Swap => Rect::new(198.0, 212.0, 44.0, 44.0),
        Control::EdgeWidth => Rect::new(24.0, 348.0, 392.0, 24.0),
        Control::SlideLength => Rect::new(24.0, 438.0, 392.0, 24.0),
        Control::Autostart => Rect::new(24.0, 502.0, 392.0, 40.0),
        Control::Reset => Rect::new(12.0, 584.0, 64.0, 40.0),
        Control::Main => {
            let w = if view.touchpad { 112.0 } else { 128.0 };
            Rect::new(416.0 - w, 584.0, w, 40.0)
        }
        Control::Close => Rect::new(WIDTH - 46.0, 0.0, 46.0, TITLE_HEIGHT),
    }
}

/// Current, lowest and highest value of a slider or level.
pub fn value(control: Control, view: &View) -> Option<(u8, u8, u8)> {
    let s = &view.settings;
    match control {
        Control::Level(edge) => view.level(edge).map(|v| (v, 0, 100)),
        Control::EdgeWidth => Some((s.edge_width, *EDGE_WIDTH.start(), *EDGE_WIDTH.end())),
        Control::SlideLength => Some((s.slide_length, *SLIDE_LENGTH.start(), *SLIDE_LENGTH.end())),
        _ => None,
    }
}

fn set(control: Control, target: i32, view: &View) -> Option<Intent> {
    let (now, min, max) = value(control, view)?;
    let v = target.clamp(min as i32, max as i32) as u8;
    if v == now {
        return None;
    }
    let mut settings = view.settings;
    match control {
        Control::Level(edge) if view.is_brightness(edge) => return Some(Intent::SetBrightness(v)),
        Control::Level(_) => return Some(Intent::SetVolume(v)),
        Control::EdgeWidth => settings.edge_width = v,
        Control::SlideLength => settings.slide_length = v,
        _ => return None,
    }
    Some(Intent::SetSettings(settings))
}

fn activate(control: Control, view: &View) -> Option<Intent> {
    match control {
        Control::Swap => {
            let brightness_edge = match view.settings.brightness_edge {
                Edge::Left => Edge::Right,
                Edge::Right => Edge::Left,
            };
            Some(Intent::SetSettings(Settings { brightness_edge, ..view.settings }))
        }
        Control::Autostart => Some(Intent::SetAutostart(!view.autostart)),
        Control::Reset => Some(Intent::SetSettings(Settings::default())),
        Control::Main if !view.touchpad => Some(Intent::FindTouchpad),
        Control::Main => Some(Intent::SetPaused(!view.paused)),
        Control::Close => Some(Intent::Close),
        Control::Level(_) | Control::EdgeWidth | Control::SlideLength => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View {
            settings: Settings::default(),
            brightness: Some(46),
            volume: Some(64),
            paused: false,
            touchpad: true,
            autostart: false,
        }
    }

    fn centre(c: Control, v: &View) -> (f32, f32) {
        let r = rect(c, v);
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    fn click(c: Control, v: &View) -> Option<Intent> {
        let (x, y) = centre(c, v);
        let mut p = Panel::default();
        p.mouse_down(x, y, v);
        p.mouse_up(x, y, v)
    }

    #[test]
    fn dragging_a_level_bar_follows_the_mouse() {
        let v = view();
        let r = rect(Control::Level(Edge::Left), &v);
        let mut p = Panel::default();
        assert_eq!(p.mouse_down(r.x + 5.0, r.y + r.h * 0.25, &v), Some(Intent::SetBrightness(75)));
        // The mouse may leave the bar while the button is down.
        assert_eq!(p.mouse_move(200.0, 0.0, &v), Some(Intent::SetBrightness(100)));
        p.mouse_up(200.0, 0.0, &v);
        assert_eq!(p.mouse_move(r.x + 5.0, r.y + 5.0, &v), None);
    }

    #[test]
    fn bars_control_the_other_level_after_a_swap() {
        let mut v = view();
        assert_eq!(
            click(Control::Swap, &v),
            Some(Intent::SetSettings(Settings { brightness_edge: Edge::Right, ..v.settings }))
        );
        v.settings.brightness_edge = Edge::Right;
        let r = rect(Control::Level(Edge::Left), &v);
        assert_eq!(Panel::default().mouse_down(r.x + 1.0, r.y, &v), Some(Intent::SetVolume(100)));
    }

    #[test]
    fn slider_ends_reach_the_limits() {
        let v = view();
        let r = rect(Control::EdgeWidth, &v);
        for (x, want) in [(r.x, 4), (r.right() - 1.0, 16)] {
            let got = Panel::default().mouse_down(x, r.y + 12.0, &v);
            assert_eq!(got, Some(Intent::SetSettings(Settings { edge_width: want, ..v.settings })));
        }
    }

    #[test]
    fn a_button_released_elsewhere_does_nothing() {
        let v = view();
        let (x, y) = centre(Control::Main, &v);
        let mut p = Panel::default();
        p.mouse_down(x, y, &v);
        assert_eq!(p.mouse_up(5.0, 300.0, &v), None);
        assert_eq!(click(Control::Main, &v), Some(Intent::SetPaused(true)));
    }

    #[test]
    fn keyboard_reaches_every_enabled_control_and_changes_values() {
        let mut v = view();
        v.brightness = None;
        let mut p = Panel::default();
        let mut seen = vec![];
        for _ in 0..8 {
            p.key(Key::Tab { back: false }, &v);
            seen.push(p.focus_ring().unwrap());
        }
        assert_eq!(seen, CONTROLS[1..]); // the missing brightness is skipped
        p.key(Key::Tab { back: false }, &v);
        assert_eq!(p.key(Key::Step(1), &v), Some(Intent::SetVolume(65)));
        assert_eq!(p.key(Key::Max, &v), Some(Intent::SetVolume(100)));
        p.key(Key::Tab { back: true }, &v);
        assert_eq!(p.key(Key::Activate, &v), Some(Intent::Close));
    }

    #[test]
    fn values_do_not_pass_their_limits() {
        let mut v = view();
        v.volume = Some(100);
        let mut p = Panel::default();
        p.key(Key::Tab { back: false }, &v);
        p.key(Key::Tab { back: false }, &v);
        assert_eq!(p.key(Key::Step(10), &v), None);
    }

    #[test]
    fn without_a_touchpad_only_the_useful_controls_work() {
        let v = View { touchpad: false, ..view() };
        assert_eq!(click(Control::Swap, &v), None);
        assert_eq!(click(Control::Main, &v), Some(Intent::FindTouchpad));
        assert_eq!(click(Control::Autostart, &v), Some(Intent::SetAutostart(true)));
    }

    #[test]
    fn controls_never_overlap() {
        for width in EDGE_WIDTH {
            let mut v = view();
            v.settings.edge_width = width;
            for (i, &a) in CONTROLS.iter().enumerate() {
                for &b in &CONTROLS[i + 1..] {
                    let (a, b) = (rect(a, &v), rect(b, &v));
                    assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y);
                }
            }
        }
    }
}
