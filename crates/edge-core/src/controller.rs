//! Turns slider actions into calls on the system's volume and brightness.

use std::time::{Duration, Instant};

use crate::{Action, EdgeSlider, Frame, Level};

/// A system setting on a 0–100 scale (master volume, display brightness).
pub trait LevelControl {
    fn get(&mut self) -> Result<f32, String>;
    fn set(&mut self, percent: u8) -> Result<(), String>;
}

/// A level this computer may not have, such as brightness without a built-in screen.
impl<C: LevelControl> LevelControl for Option<C> {
    fn get(&mut self) -> Result<f32, String> {
        self.as_mut().ok_or("not available")?.get()
    }
    fn set(&mut self, percent: u8) -> Result<(), String> {
        self.as_mut().ok_or("not available")?.set(percent)
    }
}

/// Trusts the level it set for a while instead of the one the system reports.
///
/// Right after quick changes Windows can report an older brightness, so a second
/// slide started at once would jump back to it.
pub struct Settling<C> {
    inner: C,
    hold: Duration,
    last: Option<(u8, Instant)>,
}

impl<C> Settling<C> {
    pub fn new(inner: C, hold: Duration) -> Self {
        Self { inner, hold, last: None }
    }
}

impl<C: LevelControl> LevelControl for Settling<C> {
    fn get(&mut self) -> Result<f32, String> {
        match self.last {
            Some((percent, at)) if at.elapsed() < self.hold => Ok(percent as f32),
            _ => self.inner.get(),
        }
    }

    fn set(&mut self, percent: u8) -> Result<(), String> {
        self.inner.set(percent)?;
        self.last = Some((percent, Instant::now()));
        Ok(())
    }
}

/// Which control changed and its new level, for an on-screen indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    Brightness(u8),
    Volume(u8),
}

pub struct Controller<B: LevelControl, V: LevelControl> {
    pub slider: EdgeSlider,
    pub brightness: B,
    pub volume: V,
    /// Level of the current slide, read from the system on its first action.
    current: Option<Level>,
    /// Last whole number sent to the system during this slide.
    last_sent: Option<u8>,
}

impl<B: LevelControl, V: LevelControl> Controller<B, V> {
    pub fn new(slider: EdgeSlider, brightness: B, volume: V) -> Self {
        Self { slider, brightness, volume, current: None, last_sent: None }
    }

    pub fn feed(&mut self, frame: &Frame) -> Result<Option<Changed>, String> {
        let action = self.slider.feed(frame);
        if !self.slider.is_sliding() {
            // Slide ended (or never started): re-read the system next time, since
            // keys, the OS flyout or another app may change the level meanwhile.
            self.current = None;
            self.last_sent = None;
        }
        let Some(action) = action else { return Ok(None) };

        let (delta, is_brightness) = match action {
            Action::Brightness(d) => (d, true),
            Action::Volume(d) => (d, false),
        };
        let control: &mut dyn LevelControl =
            if is_brightness { &mut self.brightness } else { &mut self.volume };

        let level = match self.current.as_mut() {
            Some(l) => l,
            None => {
                let start = control.get()?;
                self.last_sent = Some(Level::new(start).rounded());
                self.current.insert(Level::new(start))
            }
        };
        level.apply(delta);
        let target = level.rounded();
        if self.last_sent == Some(target) {
            return Ok(None);
        }
        control.set(target)?;
        self.last_sent = Some(target);
        Ok(Some(if is_brightness { Changed::Brightness(target) } else { Changed::Volume(target) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Contact};

    #[derive(Default)]
    struct Fake {
        value: f32,
        gets: u32,
        sets: Vec<u8>,
    }
    impl LevelControl for Fake {
        fn get(&mut self) -> Result<f32, String> {
            self.gets += 1;
            Ok(self.value)
        }
        fn set(&mut self, p: u8) -> Result<(), String> {
            self.value = p as f32;
            self.sets.push(p);
            Ok(())
        }
    }

    fn at(x: f32, y: f32) -> Frame {
        Frame::new(vec![Contact { id: 1, x, y }])
    }

    fn ctl(b: f32, v: f32) -> Controller<Fake, Fake> {
        Controller::new(
            EdgeSlider::new(Config::default()),
            Fake { value: b, ..Fake::default() },
            Fake { value: v, ..Fake::default() },
        )
    }

    #[test]
    fn slide_starts_from_system_level() {
        let mut c = ctl(40.0, 10.0);
        c.feed(&at(0.03, 0.8)).unwrap();
        // 0.08 of travel past the 0.02 deadzone, at full_scale 0.8 = +10 points.
        assert_eq!(c.feed(&at(0.03, 0.70)).unwrap(), Some(Changed::Brightness(50)));
        assert_eq!(c.brightness.sets, vec![50]);
        assert!(c.volume.sets.is_empty());
    }

    #[test]
    fn reads_system_once_per_slide() {
        let mut c = ctl(50.0, 50.0);
        c.feed(&at(0.97, 0.8)).unwrap();
        for i in 1..=5 {
            c.feed(&at(0.97, 0.8 - 0.05 * i as f32)).unwrap();
        }
        assert_eq!(c.volume.gets, 1);
        c.feed(&Frame::empty()).unwrap();
        c.feed(&at(0.97, 0.8)).unwrap();
        c.feed(&at(0.97, 0.7)).unwrap();
        assert_eq!(c.volume.gets, 2);
    }

    #[test]
    fn tiny_moves_do_not_resend_same_value() {
        let mut c = ctl(50.0, 50.0);
        c.feed(&at(0.03, 0.8)).unwrap();
        c.feed(&at(0.03, 0.74)).unwrap(); // +5 -> 55
        c.feed(&at(0.03, 0.7399)).unwrap(); // +0.0125: still 55
        c.feed(&at(0.03, 0.7398)).unwrap();
        assert_eq!(c.brightness.sets, vec![55]);
    }

    #[test]
    fn clamps_at_top() {
        let mut c = ctl(95.0, 0.0);
        c.feed(&at(0.03, 0.9)).unwrap();
        c.feed(&at(0.03, 0.5)).unwrap();
        c.feed(&at(0.03, 0.1)).unwrap();
        assert_eq!(c.brightness.sets, vec![100]);
    }

    #[test]
    fn settling_ignores_an_outdated_reading() {
        let mut s = Settling::new(Fake { value: 40.0, ..Fake::default() }, Duration::from_secs(60));
        assert_eq!(s.get(), Ok(40.0));
        s.set(60).unwrap();
        s.inner.value = 50.0; // the system falls back to an older level
        assert_eq!(s.get(), Ok(60.0));
        s.hold = Duration::ZERO; // settled: changes made elsewhere count again
        assert_eq!(s.get(), Ok(50.0));
    }

    #[test]
    fn errors_are_reported() {
        struct Broken;
        impl LevelControl for Broken {
            fn get(&mut self) -> Result<f32, String> {
                Err("no WMI brightness on external monitor".into())
            }
            fn set(&mut self, _: u8) -> Result<(), String> {
                unreachable!()
            }
        }
        let mut c = Controller::new(EdgeSlider::new(Config::default()), Broken, Fake::default());
        c.feed(&at(0.03, 0.8)).unwrap();
        assert!(c.feed(&at(0.03, 0.6)).is_err());
    }
}
