//! Turns raw Windows Precision Touchpad values into [`Frame`]s.
//!
//! The Windows side reads each HID report with the HidP_* API and hands over a
//! [`Report`]: the contact count plus one [`RawContact`] per contact slot. This
//! module does the parts that do not need Windows, so they can be tested:
//!
//! * scaling device units to `0..1` with each axis' logical range;
//! * **hybrid mode**: a pad with fewer slots per report than fingers sends one
//!   frame across several reports. The first carries the total contact count,
//!   the following ones carry a count of 0;
//! * dropping unused slots and lifted fingers.

use crate::{Contact, Frame};

/// Logical range of one axis, from the HID value caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis {
    pub min: i32,
    pub max: i32,
}

impl Axis {
    pub fn new(min: i32, max: i32) -> Self {
        Self { min, max }
    }

    /// Scale a device value to `0..=1`, clamped.
    pub fn normalize(&self, value: i32) -> f32 {
        let span = (self.max - self.min) as f32;
        if span <= 0.0 {
            return 0.0;
        }
        ((value - self.min) as f32 / span).clamp(0.0, 1.0)
    }
}

/// One contact slot of a HID report, in device units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawContact {
    pub id: u32,
    /// Tip switch: the finger is touching the surface.
    pub tip: bool,
    pub x: i32,
    pub y: i32,
}

/// One HID input report from the touchpad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Contacts in the whole frame; 0 in hybrid-mode continuation reports.
    pub contact_count: u32,
    /// Every contact slot in the report; slots past the frame's count are padding.
    pub slots: Vec<RawContact>,
}

/// Collects reports into frames.
#[derive(Debug, Clone)]
pub struct FrameAssembler {
    x: Axis,
    y: Axis,
    expected: u32,
    pending: Vec<RawContact>,
}

impl FrameAssembler {
    pub fn new(x: Axis, y: Axis) -> Self {
        Self { x, y, expected: 0, pending: Vec::new() }
    }

    /// Add a report. Returns the frame once all of its contacts have arrived.
    pub fn push(&mut self, report: &Report) -> Option<Frame> {
        if report.contact_count > 0 {
            // A new frame starts; any unfinished one was lost.
            self.expected = report.contact_count;
            self.pending.clear();
        } else if self.expected == 0 {
            // Continuation without a start: nothing to attach it to.
            return None;
        }

        let missing = (self.expected as usize).saturating_sub(self.pending.len());
        self.pending.extend(report.slots.iter().take(missing));

        if self.pending.len() < self.expected as usize {
            return None;
        }
        self.expected = 0;
        let contacts = self
            .pending
            .drain(..)
            .filter(|c| c.tip)
            .map(|c| Contact { id: c.id, x: self.x.normalize(c.x), y: self.y.normalize(c.y) })
            .collect();
        Some(Frame::new(contacts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axes() -> FrameAssembler {
        FrameAssembler::new(Axis::new(0, 1000), Axis::new(0, 500))
    }

    fn slot(id: u32, tip: bool, x: i32, y: i32) -> RawContact {
        RawContact { id, tip, x, y }
    }

    #[test]
    fn normalizes_and_clamps() {
        let a = Axis::new(-100, 100);
        assert_eq!(a.normalize(-100), 0.0);
        assert_eq!(a.normalize(0), 0.5);
        assert_eq!(a.normalize(100), 1.0);
        assert_eq!(a.normalize(500), 1.0);
        assert_eq!(Axis::new(5, 5).normalize(5), 0.0);
    }

    #[test]
    fn single_report_frame() {
        let mut a = axes();
        let f = a
            .push(&Report { contact_count: 1, slots: vec![slot(3, true, 250, 100)] })
            .unwrap();
        assert_eq!(f.contacts, vec![Contact { id: 3, x: 0.25, y: 0.2 }]);
    }

    #[test]
    fn padding_slots_are_dropped() {
        // Parallel mode: 5 slots per report, only 2 fingers down.
        let mut a = axes();
        let mut slots = vec![slot(1, true, 0, 0), slot(2, true, 1000, 500)];
        slots.extend(std::iter::repeat_n(slot(0, false, 0, 0), 3));
        let f = a.push(&Report { contact_count: 2, slots }).unwrap();
        assert_eq!(f.contacts.len(), 2);
    }

    #[test]
    fn hybrid_frame_spans_reports() {
        // 2 slots per report, 3 fingers: two reports make one frame.
        let mut a = axes();
        let first = Report { contact_count: 3, slots: vec![slot(1, true, 0, 0), slot(2, true, 0, 0)] };
        assert_eq!(a.push(&first), None);
        let rest = Report { contact_count: 0, slots: vec![slot(3, true, 0, 0), slot(0, false, 0, 0)] };
        let f = a.push(&rest).unwrap();
        assert_eq!(f.contacts.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 2, 3]);
    }

    #[test]
    fn lifted_finger_gives_empty_frame() {
        let mut a = axes();
        let f = a.push(&Report { contact_count: 1, slots: vec![slot(1, false, 10, 10)] }).unwrap();
        assert!(f.contacts.is_empty());
    }

    #[test]
    fn stray_continuation_is_ignored() {
        let mut a = axes();
        assert_eq!(a.push(&Report { contact_count: 0, slots: vec![slot(1, true, 0, 0)] }), None);
    }

    #[test]
    fn new_frame_replaces_unfinished_one() {
        let mut a = axes();
        a.push(&Report { contact_count: 3, slots: vec![slot(1, true, 0, 0)] });
        let f = a.push(&Report { contact_count: 1, slots: vec![slot(9, true, 0, 0)] }).unwrap();
        assert_eq!(f.contacts.iter().map(|c| c.id).collect::<Vec<_>>(), vec![9]);
    }
}
