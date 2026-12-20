# Edge Slider

Windows tray app: slide one finger up or down the touchpad's **left edge** to change
screen brightness and the **right edge** to change volume.

## Layout

| Path | What it is |
|---|---|
| `crates/edge-core` | Platform-independent gesture logic and controller. Tested on any OS. |
| `crates/edge-app` | Windows binary `edge-slider.exe`: tray icon, Raw Input, Core Audio volume, WMI brightness. |

## Build

On Windows (MSVC toolchain):

```
cargo test -p edge-core
cargo build --release -p edge-app          # target\release\edge-slider.exe
```

From Linux (cross-compile, as done in the cloud session):

```
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64   # linker set in .cargo/config.toml
cargo build --release -p edge-app --target x86_64-pc-windows-gnu
```

Debug builds open a console and print each change (`brightness 55%`); release builds run silently in the tray.

## How a slide is recognised (`edge-core`)

* A finger must **land** in an edge zone (8% of pad width each side). Touches that start
  mid-pad are normal cursor use until all fingers lift, even if they wander to an edge.
* After 2% of travel the touch is classified: mostly vertical → slide, mostly sideways → cursor.
* A second finger, or a different contact id, cancels the slide.
* 80% of pad height = 100 points of change; finger up = level up.
* The controller reads the real system level at the start of each slide and only calls the
  system when the whole-number value changes. Brightness writes go through a worker thread
  that drops stale values, so slow WMI calls never stall input.

All of this is configurable in `edge_core::Config`.

## Status

- [x] Day 1: touch logger (separate project, on the Windows PC; 16 tests)
- [x] Workspace, Windows cross-compile build
- [x] Gesture state machine + controller (18 tests)
- [x] Volume (Core Audio), brightness (WMI), tray icon with Pause / Quit (compiles; **untested on Windows**)
- [ ] **Port the Day 1 HID parser** into `crates/edge-app/src/win/input.rs::parse_report`. Until then the app runs but never sees touches.
- [ ] Test on the laptop: brightness via WMI, volume, tray menu
- [ ] Stop the cursor moving during a slide (e.g. a `WH_MOUSE_LL` hook that swallows moves while `EdgeSlider::is_sliding()`)
- [ ] On-screen level indicator, settings (zone width, swap edges), start with Windows
