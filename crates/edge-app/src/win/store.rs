//! The settings file: `%APPDATA%\Edge Slider\settings.txt`.

use std::path::PathBuf;
use std::{fs, io};

use edge_core::Settings;

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Edge Slider").join("settings.txt"))
}

pub fn load() -> Settings {
    path().and_then(|p| fs::read_to_string(p).ok()).map(|t| Settings::parse(&t)).unwrap_or_default()
}

pub fn save(settings: &Settings) -> io::Result<()> {
    let path = path().ok_or_else(|| io::Error::other("APPDATA is not set"))?;
    fs::create_dir_all(path.parent().expect("has a folder"))?;
    fs::write(path, settings.to_text())
}
