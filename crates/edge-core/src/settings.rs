//! The user's choices, and their text form for the settings file.

use std::ops::RangeInclusive;

use crate::{Config, Edge};

/// Allowed values, in percent of the pad.
pub const EDGE_WIDTH: RangeInclusive<u8> = 4..=16;
pub const SLIDE_LENGTH: RangeInclusive<u8> = 40..=100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Which edge controls brightness; the other controls volume.
    pub brightness_edge: Edge,
    /// Width of each edge zone, in percent of pad width.
    pub edge_width: u8,
    /// Travel for a change from 0 to 100, in percent of pad height.
    pub slide_length: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self { brightness_edge: Edge::Left, edge_width: 8, slide_length: 80 }
    }
}

impl Settings {
    pub fn config(&self) -> Config {
        Config {
            edge_width: self.edge_width as f32 / 100.0,
            full_scale: self.slide_length as f32 / 100.0,
            brightness_edge: self.brightness_edge,
            ..Config::default()
        }
    }

    /// Reads `key = value` lines. A missing or damaged line keeps its default, so a
    /// broken file never stops the app.
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            let number = |range: RangeInclusive<u8>| {
                value.parse::<u8>().ok().map(|n| n.clamp(*range.start(), *range.end()))
            };
            match key.trim() {
                "brightness_edge" => match value {
                    "left" => s.brightness_edge = Edge::Left,
                    "right" => s.brightness_edge = Edge::Right,
                    _ => {}
                },
                "edge_width" => s.edge_width = number(EDGE_WIDTH).unwrap_or(s.edge_width),
                "slide_length" => s.slide_length = number(SLIDE_LENGTH).unwrap_or(s.slide_length),
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let edge = match self.brightness_edge {
            Edge::Left => "left",
            Edge::Right => "right",
        };
        format!(
            "brightness_edge = {edge}\nedge_width = {}\nslide_length = {}\n",
            self.edge_width, self.slide_length
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_gesture_defaults() {
        assert_eq!(Settings::default().config(), Config::default());
    }

    #[test]
    fn text_round_trips() {
        let s = Settings { brightness_edge: Edge::Right, edge_width: 12, slide_length: 55 };
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn damaged_lines_keep_defaults_and_numbers_are_clamped() {
        let s = Settings::parse("nonsense\nbrightness_edge = up\nedge_width = 90\nslide_length = x\r\n");
        assert_eq!(s, Settings { edge_width: 16, ..Settings::default() });
    }
}
