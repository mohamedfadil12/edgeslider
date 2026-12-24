//! Platform-independent gesture logic for edge-slider.
//!
//! The touchpad layer (the Day 1 touch logger on Windows) turns each HID report
//! into a [`Frame`] of normalized contacts and feeds it to [`EdgeSlider::feed`].
//! The slider decides whether a single finger is sliding along the left or right
//! edge and returns an [`Action`] with the change in percentage points.
//!
//! Coordinates are normalized to `0.0..=1.0`; `x = 0` is the left edge and
//! `y = 0` is the top of the pad, so moving a finger *up* raises the level.

pub mod controller;
pub mod panel;
pub mod settings;
pub mod touchpad;
pub use controller::{Changed, Controller, LevelControl, Settling};
pub use settings::Settings;

/// One finger on the pad, in normalized coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// Contact id from the HID report; stable while the finger stays down.
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// Every finger currently touching the pad. Lifted fingers are left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub contacts: Vec<Contact>,
}

impl Frame {
    pub fn new(contacts: Vec<Contact>) -> Self {
        Self { contacts }
    }
    pub fn empty() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
}

/// What a slide should change, as a signed delta in percentage points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Brightness(f32),
    Volume(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    /// Width of each edge zone, as a fraction of pad width.
    pub edge_width: f32,
    /// How far past the edge zone (fraction of pad width) a finger may drift before
    /// its slide ends, so a slightly crooked slide near the border isn't cut off.
    pub leave_margin: f32,
    /// Vertical travel (fraction of pad height) that changes the level by 100 points.
    pub full_scale: f32,
    /// Movement (fraction of pad) before a touch is classified as slide or cursor move.
    pub deadzone: f32,
    /// Which edge controls brightness; the other controls volume.
    pub brightness_edge: Edge,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            edge_width: 0.08,
            leave_margin: 0.04,
            full_scale: 0.8,
            deadzone: 0.02,
            brightness_edge: Edge::Left,
        }
    }
}

impl Config {
    /// Which edge zone a point is in, if any.
    pub fn edge_at(&self, x: f32) -> Option<Edge> {
        if x <= self.edge_width {
            Some(Edge::Left)
        } else if x >= 1.0 - self.edge_width {
            Some(Edge::Right)
        } else {
            None
        }
    }

    /// True once a finger that landed on `edge` has moved away from it.
    fn has_left(&self, edge: Edge, x: f32) -> bool {
        let from_edge = match edge {
            Edge::Left => x,
            Edge::Right => 1.0 - x,
        };
        from_edge > self.edge_width + self.leave_margin
    }

    fn action(&self, edge: Edge, delta: f32) -> Action {
        if edge == self.brightness_edge {
            Action::Brightness(delta)
        } else {
            Action::Volume(delta)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    /// No fingers down.
    Idle,
    /// One finger landed in an edge zone; not yet clear if it is a slide.
    Pending { id: u32, edge: Edge, x0: f32, y0: f32 },
    /// Sliding: every frame emits an action.
    Active { id: u32, edge: Edge, last_y: f32 },
    /// Normal touchpad use; ignore everything until all fingers lift.
    Ignored,
}

#[derive(Debug, Clone)]
pub struct EdgeSlider {
    cfg: Config,
    state: State,
}

impl EdgeSlider {
    pub fn new(cfg: Config) -> Self {
        Self { cfg, state: State::Idle }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Use new settings. A touch already on the pad is left alone until it lifts.
    pub fn set_config(&mut self, cfg: Config) {
        self.cfg = cfg;
        if self.state != State::Idle {
            self.state = State::Ignored;
        }
    }

    /// Forget the current touch, for when frames stop arriving (the app is paused).
    pub fn reset(&mut self) {
        self.state = State::Idle;
    }

    /// True while a slide is in progress: the app should hide cursor movement then.
    pub fn is_sliding(&self) -> bool {
        matches!(self.state, State::Active { .. })
    }

    /// True from the moment a finger lands in an edge zone until it is lifted or
    /// classified as cursor use: cursor movement should be held back meanwhile.
    pub fn claims_pointer(&self) -> bool {
        matches!(self.state, State::Pending { .. } | State::Active { .. })
    }

    /// Feed the next touch frame. Returns an action when the level should change.
    pub fn feed(&mut self, frame: &Frame) -> Option<Action> {
        let contacts = &frame.contacts;
        if contacts.is_empty() {
            self.state = State::Idle;
            return None;
        }
        // A second finger always means a normal gesture (scroll, zoom...): abort.
        if contacts.len() > 1 {
            self.state = State::Ignored;
            return None;
        }
        let c = contacts[0];

        match self.state {
            State::Idle => {
                self.state = match self.cfg.edge_at(c.x) {
                    Some(edge) => State::Pending { id: c.id, edge, x0: c.x, y0: c.y },
                    None => State::Ignored,
                };
                None
            }
            State::Pending { id, edge, x0, y0 } => {
                if c.id != id || self.cfg.has_left(edge, c.x) {
                    self.state = State::Ignored;
                    return None;
                }
                let dx = (c.x - x0).abs();
                let dy = (c.y - y0).abs();
                if dx.max(dy) < self.cfg.deadzone {
                    return None;
                }
                if dy > dx {
                    // Leave out the deadzone travel, or every slide would open with a
                    // jump of a few points and a 1% change would be impossible.
                    let start = y0 + self.cfg.deadzone.copysign(c.y - y0);
                    self.state = State::Active { id, edge, last_y: c.y };
                    self.emit(edge, start, c.y)
                } else {
                    // Mostly sideways: the user is moving the cursor from the edge.
                    self.state = State::Ignored;
                    None
                }
            }
            State::Active { id, edge, last_y } => {
                // Leaving the edge ends the slide until the finger lifts, even if it
                // comes back.
                if c.id != id || self.cfg.has_left(edge, c.x) {
                    self.state = State::Ignored;
                    return None;
                }
                self.state = State::Active { id, edge, last_y: c.y };
                self.emit(edge, last_y, c.y)
            }
            State::Ignored => None,
        }
    }

    fn emit(&self, edge: Edge, from_y: f32, to_y: f32) -> Option<Action> {
        let delta = (from_y - to_y) / self.cfg.full_scale * 100.0;
        if delta == 0.0 {
            None
        } else {
            Some(self.cfg.action(edge, delta))
        }
    }
}

/// A 0–100 level (volume or brightness) that collects fractional deltas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    value: f32,
}

impl Level {
    pub fn new(percent: f32) -> Self {
        Self { value: percent.clamp(0.0, 100.0) }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// Whole-number level, for APIs (like WMI brightness) that take a byte.
    pub fn rounded(&self) -> u8 {
        self.value.round() as u8
    }

    /// Apply a delta, clamped to 0–100. Returns true if the level changed.
    pub fn apply(&mut self, delta: f32) -> bool {
        let next = (self.value + delta).clamp(0.0, 100.0);
        let changed = next != self.value;
        self.value = next;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(id: u32, x: f32, y: f32) -> Frame {
        Frame::new(vec![Contact { id, x, y }])
    }

    fn slider() -> EdgeSlider {
        EdgeSlider::new(Config::default())
    }

    #[test]
    fn new_settings_leave_the_current_touch_alone() {
        let mut s = slider();
        s.feed(&one(1, 0.03, 0.8));
        assert!(s.feed(&one(1, 0.03, 0.7)).is_some());
        s.set_config(Config { brightness_edge: Edge::Right, ..Config::default() });
        assert_eq!(s.feed(&one(1, 0.03, 0.5)), None);
        s.feed(&Frame::empty());
        s.feed(&one(2, 0.03, 0.8));
        assert!(matches!(s.feed(&one(2, 0.03, 0.7)), Some(Action::Volume(_))));
    }

    #[test]
    fn edge_zones() {
        let cfg = Config::default();
        assert_eq!(cfg.edge_at(0.0), Some(Edge::Left));
        assert_eq!(cfg.edge_at(0.08), Some(Edge::Left));
        assert_eq!(cfg.edge_at(0.5), None);
        assert_eq!(cfg.edge_at(0.92), Some(Edge::Right));
        assert_eq!(cfg.edge_at(1.0), Some(Edge::Right));
    }

    #[test]
    fn left_slide_up_raises_brightness() {
        let mut s = slider();
        assert_eq!(s.feed(&one(1, 0.03, 0.8)), None);
        match s.feed(&one(1, 0.03, 0.4)) {
            Some(Action::Brightness(d)) => assert!((d - 47.5).abs() < 1e-3, "{d}"),
            other => panic!("unexpected {other:?}"),
        }
        assert!(s.is_sliding());
    }

    #[test]
    fn right_slide_down_lowers_volume() {
        let mut s = slider();
        s.feed(&one(7, 0.97, 0.2));
        match s.feed(&one(7, 0.97, 0.36)) {
            Some(Action::Volume(d)) => assert!((d + 17.5).abs() < 1e-3, "{d}"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn deltas_sum_to_travel_past_the_deadzone() {
        let mut s = slider();
        s.feed(&one(1, 0.02, 0.9));
        let mut total = 0.0;
        for i in 1..=10 {
            if let Some(Action::Brightness(d)) = s.feed(&one(1, 0.02, 0.9 - 0.04 * i as f32)) {
                total += d;
            }
        }
        assert!((total - 47.5).abs() < 1e-3, "{total}");
    }

    #[test]
    fn small_jitter_is_ignored() {
        let mut s = slider();
        s.feed(&one(1, 0.03, 0.5));
        assert_eq!(s.feed(&one(1, 0.035, 0.51)), None);
        assert!(matches!(s.state(), State::Pending { .. }));
    }

    #[test]
    fn slide_starts_without_a_jump() {
        for dir in [-1.0, 1.0] {
            let mut s = slider();
            s.feed(&one(1, 0.03, 0.5));
            // Just past the 0.02 deadzone: only the excess counts.
            match s.feed(&one(1, 0.03, 0.5 + dir * 0.021)) {
                Some(Action::Brightness(d)) => assert!(d.abs() < 0.2 && d * dir < 0.0, "{d}"),
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    #[test]
    fn touch_in_middle_is_ignored_until_lift() {
        let mut s = slider();
        s.feed(&one(1, 0.5, 0.5));
        // Finger wanders into the edge zone mid-gesture: still cursor use.
        assert_eq!(s.feed(&one(1, 0.02, 0.5)), None);
        assert_eq!(s.feed(&one(1, 0.02, 0.1)), None);
        assert_eq!(s.state(), State::Ignored);
        s.feed(&Frame::empty());
        assert_eq!(s.state(), State::Idle);
    }

    #[test]
    fn sideways_move_from_edge_is_cursor_use() {
        let mut s = slider();
        s.feed(&one(1, 0.03, 0.5));
        assert_eq!(s.feed(&one(1, 0.2, 0.52)), None);
        assert_eq!(s.state(), State::Ignored);
        assert_eq!(s.feed(&one(1, 0.2, 0.1)), None);
    }

    #[test]
    fn second_finger_aborts_slide() {
        let mut s = slider();
        s.feed(&one(1, 0.03, 0.8));
        s.feed(&one(1, 0.03, 0.6));
        let two = Frame::new(vec![
            Contact { id: 1, x: 0.03, y: 0.55 },
            Contact { id: 2, x: 0.5, y: 0.5 },
        ]);
        assert_eq!(s.feed(&two), None);
        assert_eq!(s.feed(&one(1, 0.03, 0.2)), None);
        assert!(!s.is_sliding());
    }

    #[test]
    fn changed_contact_id_aborts() {
        let mut s = slider();
        s.feed(&one(1, 0.03, 0.8));
        s.feed(&one(1, 0.03, 0.6));
        assert_eq!(s.feed(&one(2, 0.03, 0.4)), None);
        assert_eq!(s.state(), State::Ignored);
    }

    #[test]
    fn leaving_the_edge_ends_the_slide_until_lift() {
        for (edge_x, away_x) in [(0.03, 0.15), (0.97, 0.85)] {
            let mut s = slider();
            s.feed(&one(1, edge_x, 0.8));
            assert!(s.feed(&one(1, edge_x, 0.6)).is_some());
            assert_eq!(s.feed(&one(1, away_x, 0.5)), None);
            assert!(!s.claims_pointer(), "cursor is free again");
            // Coming back to the edge does not resume it.
            assert_eq!(s.feed(&one(1, edge_x, 0.4)), None);
            assert_eq!(s.feed(&one(1, edge_x, 0.2)), None);
            // A new touch does.
            s.feed(&Frame::empty());
            s.feed(&one(2, edge_x, 0.8));
            assert!(s.feed(&one(2, edge_x, 0.6)).is_some());
        }
    }

    #[test]
    fn small_drift_past_the_zone_keeps_sliding() {
        for (start_x, drift_x) in [(0.07, 0.11), (0.93, 0.89)] {
            let mut s = slider();
            s.feed(&one(1, start_x, 0.8));
            s.feed(&one(1, start_x, 0.6));
            assert!(s.feed(&one(1, drift_x, 0.5)).is_some());
        }
    }

    #[test]
    fn diagonal_move_off_the_edge_never_starts_a_slide() {
        let mut s = slider();
        s.feed(&one(1, 0.03, 0.8));
        assert_eq!(s.feed(&one(1, 0.2, 0.4)), None);
        assert_eq!(s.state(), State::Ignored);
    }

    #[test]
    fn lift_then_new_slide_works() {
        let mut s = slider();
        s.feed(&one(1, 0.5, 0.5));
        s.feed(&Frame::empty());
        s.feed(&one(2, 0.97, 0.5));
        assert!(matches!(s.feed(&one(2, 0.97, 0.3)), Some(Action::Volume(_))));
    }

    #[test]
    fn swapped_edges() {
        let mut s = EdgeSlider::new(Config { brightness_edge: Edge::Right, ..Config::default() });
        s.feed(&one(1, 0.97, 0.5));
        assert!(matches!(s.feed(&one(1, 0.97, 0.3)), Some(Action::Brightness(_))));
    }

    #[test]
    fn pointer_claimed_only_for_edge_touches() {
        let mut s = slider();
        assert!(!s.claims_pointer());
        s.feed(&one(1, 0.03, 0.5));
        assert!(s.claims_pointer(), "pending edge touch");
        s.feed(&one(1, 0.03, 0.3));
        assert!(s.claims_pointer(), "sliding");
        s.feed(&Frame::empty());
        assert!(!s.claims_pointer(), "lifted");
        s.feed(&one(1, 0.03, 0.5));
        s.feed(&one(1, 0.3, 0.5));
        assert!(!s.claims_pointer(), "sideways = cursor use");
        s.feed(&Frame::empty());
        s.feed(&one(1, 0.5, 0.5));
        assert!(!s.claims_pointer(), "mid-pad touch");
    }

    #[test]
    fn level_clamps_and_rounds() {
        let mut l = Level::new(95.0);
        assert!(l.apply(10.0));
        assert_eq!(l.value(), 100.0);
        assert!(!l.apply(5.0));
        l.apply(-49.6);
        assert_eq!(l.rounded(), 50);
        assert_eq!(Level::new(-3.0).value(), 0.0);
    }
}
