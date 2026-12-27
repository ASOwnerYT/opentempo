# OpenTempo

A lightweight, open-source, cross-platform desktop application (Windows, macOS, and Linux) for controlling Edifier audio devices over **USB** and **Bluetooth Low Energy (BLE)** — built in Rust with `egui`, `hidapi`, `btleplug`, and native system tray/menu bar integration.

> [!NOTE]
> **Made almost entirely with AI.** Nearly all of the code, tooling, reverse engineering and documentation is written
> by an AI (Google's Antigravity, through [Craft Anything](https://getartcraft.com/apps/craft-anything)), directed, tested and reviewed by a human. 

> [!WARNING]
> **This is an early alpha** and is currently only tested on macOS with an Edifier ES850NB. If you've tested this on another device or operating system, feel free to submit an issue.

## Features

- **USB HID & Bluetooth Low Energy (ConneX)**: Auto-detects Edifier audio devices over USB (`VID 0x2D99`, usage pages `0xFF14` / `0xFF00`) and Bluetooth LE (`4809*` GATT service), with support for Plaintext (`0x00`), XOR `0xA5` (`0x10`), Bitwise NOT (`0x30`), and XTEA (`0x31`) protocol framing.
- **Dynamic Device Capabilities**: Reads the device's `CM_D8` capability bitmap and shows only the features, Noise Control modes, Sound Scene modes, Equalizer presets, lighting controls, and power settings that your connected hardware actually supports.
- **Parametric Equalizer**: Real-time 20 Hz – 20 kHz digital biquad frequency response curve and per-band custom EQ tuning.
- **Native System Tray / Menu Bar**: Native macOS menu bar, Windows system tray, and Linux StatusNotifier icon with quick-switch submenus for Noise Control, Sound Scene Mode, and Equalizer.
- **App Preferences**: Persistent settings for Start on Login, Minimize to Tray, Connect USB on Startup, Connect Bluetooth on Startup, and Developer Mode (for live USB/BLE packet inspection and protocol info).

## Supported Devices

### Headphones & Dongles
- Edifier ES850NB
- Edifier Halo Space (untested)
- Edifier Halo Space Dongle (untested)
- Edifier Evo Space (untested)

### Soundbars & Speakers
- Edifier Halo Soundbar (untested)
- Edifier Halo Soundbar Max (untested)
- Edifier M30 Plus (untested)
- Edifier M30SW (untested)
- Edifier QS30 (untested)
- Edifier Halo 2.0 SE (untested)
- Edifier QR30 (untested)

### Other Edifier ConneX Bluetooth Devices
Other Edifier headphones, earbuds, and speakers that use the Edifier ConneX Bluetooth LE protocol (`4809*` GATT service) — such as the W820NB, W830NB, WH700NB, WH950NB, NeoBuds, STAX Spirit, S880DB MKII, and M60 series — may also work over Bluetooth (untested).

## Build & Run

Requires [Rust](https://rustup.rs/).

```bash
cargo build --release
cargo run
```

### CLI Options

- `opentempo --list-devices` — List connected Edifier USB HID devices and exit.
- `opentempo --scan-bluetooth` — Scan for nearby Edifier Bluetooth LE devices and exit.
- `opentempo --probe` / `--probe-ble` — Read-only capability & state diagnostic probe over USB or BLE.
- `opentempo --screenshot out.png` — Render the GUI in the background, save a PNG screenshot, and exit.

### Platform Notes

- **macOS**: `build.rs` embeds `Info.plist` with `NSBluetoothAlwaysUsageDescription` into the binary. Grant Bluetooth permission in *System Settings → Privacy & Security → Bluetooth* when prompted.
- **Linux**: To access Edifier USB HID devices without root, add `/etc/udev/rules.d/99-edifier-opentempo.rules`:
  ```udev
  SUBSYSTEM=="hidraw", ATTRS{idVendor}=="2d99", MODE="0666"
  ```
  Then reload with `sudo udevadm control --reload-rules && sudo udevadm trigger`.

## Licenses & Attributions

- OpenTempo is licensed under the [MIT License](LICENSE).
- UI and tray icons are from [Lucide](https://lucide.dev/) under the [ISC License](assets/icons/LICENSE-LUCIDE).
