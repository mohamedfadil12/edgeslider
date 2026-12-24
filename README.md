# Edge Slider

Windows tray app: slide one finger up or down the touchpad's **left edge** to change
screen brightness and the **right edge** to change volume.

## Layout

| Path | What it is |
|---|---|
| `crates/edge-core` | Platform-independent gesture logic and controller. Tested on any OS. |
| `crates/edge-app` | Windows binary `edge-slider.exe`: tray icon, settings window, Raw Input, Core Audio volume, WMI brightness. |

## Build

On Windows (MSVC toolchain):

```
cargo test -p edge-core
cargo build --release -p edge-app          # target\release\edge-slider.exe
```

From Linux (cross-compile, as done in the cloud session):

```
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64   # linker (set in .cargo/config.toml) and resource compiler
cargo build --release -p edge-app --target x86_64-pc-windows-gnu
```

Debug builds open a console and print each change (`brightness 55%`); release builds run silently in the tray.

## How a slide is recognised (`edge-core`)

* A finger must **land** in an edge zone (8% of pad width each side). Touches that start
  mid-pad are normal cursor use until all fingers lift, even if they wander to an edge.
* After 2% of travel the touch is classified: mostly vertical → slide, mostly sideways → cursor.
  That first 2% does not change the level, so a slide starts smoothly from the current one.
* Moving away from the edge (more than 4% of pad width past the zone) ends the slide. It stays
  ended until the finger lifts, even if it returns to the edge.
* A second finger, or a different contact id, cancels the slide.
* 80% of pad height = 100 points of change; finger up = level up.
* The controller reads the real system level at the start of each slide and only calls the
  system when the whole-number value changes. Brightness writes go through a worker thread
  that drops stale values, so slow WMI calls never stall input. The last value is sent again
  after 400 ms without a change, because Windows can settle on the one before it. For 1.5 s
  after a change, a new slide starts from the level Edge Slider set, not the one Windows reports.

All of this is configurable in `edge_core::Config`; the settings window changes the sides, the
zone width and the slide length.

## Touchpad input

`edge-app/src/win/input.rs` reads the Precision Touchpad through Raw Input. On first contact
it reads the device's HID descriptor (HidP_* API) to find each contact slot's link collection,
the X/Y ranges and the contact-count field. Each report is then decoded into an
`edge_core::touchpad::Report`, and `FrameAssembler` turns reports into frames, including
hybrid-mode pads that split one frame across several reports.

While a finger is on an edge (landed there, not yet ruled out as cursor use) a low-level
mouse hook swallows cursor moves. It only does so while touch reports keep arriving
(250 ms timeout), so a missed "finger lifted" report cannot freeze the cursor.

## Level pop-up

`edge-app/src/win/osd.rs` opens Windows' own volume / brightness pop-up during a slide.
Windows has no public API for this, so it uses the shell's undocumented `IFlyoutDisplay`
interface with the Windows 11 flyout numbers. If a Windows update breaks it, slides still
work and the debug build prints `show ... pop-up:` with the error.

## Tray icon and settings window

The tray icon is solid while Edge Slider is on and an outline while it is paused, in white or
black to suit the taskbar. A click opens the settings; a right-click opens the menu. Starting
the app opens the settings too, and a second start only brings up the settings of the first.

* `edge-core/src/panel.rs`: where each control is and what the mouse and keyboard do. No
  drawing and no Windows calls, so it is tested on any OS.
* `edge-app/src/win/settings_window.rs` passes Windows messages to the panel, and `paint.rs`
  draws it with Direct2D. `theme.rs` holds the colours: light, dark and high contrast.
* Colour only ever means brightness (amber `#FFB020`) or volume (blue `#4C8DFF`).
* Settings are in `%APPDATA%\Edge Slider\settings.txt`. "Start with Windows" adds the exe to the
  user's `Run` registry key, so turn it on again after moving the exe.
* Screen readers can't read the window yet: it draws its own controls and has no UI Automation.

Icons are in `edge-app/assets` and go into the exe through `app.rc`.

## Testing on the laptop

1. Run `edge-slider-debug.exe`: it opens a console.
2. Touch the pad. Expect `touchpad: N contact slots, x Axis {..}, y Axis {..}`.
   Seeing nothing, or `not a precision touchpad`, means the HID layout is different from what
   the parser expects: compare with the Day 1 logger's output.
3. Slide up/down on the left edge (expect `brightness NN%`) and the right edge (`volume NN%`).
4. Check the cursor stays still during a slide, and moves normally from the middle of the pad.
5. Right-click the tray icon: Pause stops everything, Quit exits.
6. Open the settings and slide: the bars follow the finger. Swap the sides and slide again.

## Status

- [x] Day 1: touch logger (separate project, on the Windows PC; 16 tests)
- [x] Workspace, Windows cross-compile build
- [x] Gesture state machine + controller
- [x] Volume (Core Audio), brightness (WMI), tray icon with Pause / Quit
- [x] Precision Touchpad HID parser (written fresh; the Day 1 logger's parser can replace or cross-check it)
- [x] Cursor held still during a slide (`WH_MOUSE_LL` hook)
- [x] First test on the laptop
- [x] Windows' own level pop-up during a slide
- [x] App icon, settings window, start with Windows

42 tests in `edge-core`: `cargo test -p edge-core`.

## License

[MIT](LICENSE)
