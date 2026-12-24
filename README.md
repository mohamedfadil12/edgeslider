<div align="center">

<img src="crates/edge-app/assets/edge-slider.svg" width="112" alt="Edge Slider logo: a touchpad with an amber bar on its left edge and a blue bar on its right">

# Edge Slider

**Slide a finger along the edge of your touchpad to change brightness and volume.**

[Download](https://github.com/mohamedfadil12/edgeslider/releases/latest) ·
[How it works](docs/how-it-works.md) ·
[License](LICENSE)

</div>

<p align="center">
  <img src="docs/images/settings-light.png" width="360" alt="Edge Slider settings in light mode, with live brightness and volume bars, edge width, slide length and Start with Windows">
  &nbsp;&nbsp;
  <img src="docs/images/settings-dark.png" width="360" alt="The same settings window in dark mode">
</p>

Edge Slider is a small Windows tray app. The **left edge** of the touchpad controls screen
brightness and the **right edge** controls volume. The rest of the pad works as usual.

## Features

- **Follows your finger.** Slide up to raise the level and down to lower it, starting from the current one.
- **Uses Windows' own pop-up.** The usual volume and brightness indicators appear as you slide.
- **Holds the cursor still.** The pointer doesn't move during a slide.
- **Avoids accidental changes.** A slide has to start at an edge, and it ends when your finger leaves the edge.
- **Adjusts to you.** Swap the sides, or change the edge width and the slide length.
- **Matches Windows.** The settings window follows light mode, dark mode and high contrast.
- **One file.** Nothing to install, and no administrator rights needed.

## Requirements

- Windows 11, 64-bit. Windows 10 is untested.
- A Precision Touchpad. To check, open **Settings > Bluetooth & devices > Touchpad** and look for
  "Your PC has a precision touchpad". The wording varies between Windows versions.
- Brightness control needs a built-in screen. Volume works without one.

## Install

1. Download `edge-slider.exe` from the [latest release](https://github.com/mohamedfadil12/edgeslider/releases/latest).
2. Move it to a folder where it can stay, then run it. The settings window opens and an icon appears next to the clock.
3. To have it ready after every sign-in, turn on **Start with Windows**.

The app isn't code-signed, so Windows may show "Windows protected your PC" the first time. If you
downloaded it from this repository, choose **More info**, then **Run anyway**.

To uninstall, turn off **Start with Windows**, right-click the tray icon, choose **Quit**, and
delete the file. Your settings are in `%APPDATA%\Edge Slider`, which you can delete too.

## Use

| To do this | Do this |
|---|---|
| Change brightness | Slide one finger up or down the left edge |
| Change volume | Slide one finger up or down the right edge |
| Open the settings | Click the tray icon |
| Pause, resume or quit | Right-click the tray icon |

The tray icon is solid while Edge Slider is on and an outline while it is paused.

## Settings

| Setting | What it does | Range | Default |
|---|---|---|---|
| Swap button | Switches which edge controls brightness and which controls volume | | Brightness on the left |
| Edge width | How far in from each side a slide can start | 4 to 16% of the pad | 8% |
| Slide length | How far to slide to go from 0 to 100 | 40 to 100% of the pad | 80% |
| Start with Windows | Starts Edge Slider in the tray when you sign in | | Off |

You can also drag the two level bars in the window. **Reset** restores the sides, the edge width
and the slide length.

## Troubleshooting

- **The edges do the opposite of what you expect.** Click the swap button in the settings.
- **Each slide changes two things at once.** Some laptops have edge gestures of their own, such as
  the smart gestures in MyASUS. Turn those off.
- **It stopped starting with Windows.** This happens after you move the file. Turn
  **Start with Windows** on again.
- **Something else is wrong.** Run `edge-slider-debug.exe` from the release. It opens a console
  that shows what the touchpad reports and any errors.

## Known limits

- Screen readers can't read the settings window yet.
- Windows has no public way to open its volume and brightness pop-ups, so Edge Slider uses an
  undocumented one. If a Windows update breaks it, slides still work without the pop-up.

## Build from source

You need [Rust](https://rustup.rs). On Windows, with the MSVC toolchain:

```sh
cargo test -p edge-core
cargo build --release -p edge-app
```

The app is then at `target\release\edge-slider.exe`.

To cross-compile from Debian or Ubuntu:

```sh
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64
cargo build --release -p edge-app --target x86_64-pc-windows-gnu
```

| Path | What it is |
|---|---|
| `crates/edge-core` | Gesture, settings and window logic. No Windows calls, so its tests run on any system. |
| `crates/edge-app` | The Windows app: touchpad input, volume, brightness, tray icon and drawing. |

GitHub Actions tests and builds every pull request and every change to `main`.
[How it works](docs/how-it-works.md) covers the gesture rules and the Windows parts.

## License

Edge Slider is released under the [MIT License](LICENSE). Copyright (c) 2026 Mohamed Fadil.
