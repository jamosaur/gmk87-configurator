<p align="center"><img src="docs/img/banner.png" alt="GMK87 configurator" width="800"></p>

A desktop app for setting up the ZUOYA GMK87 keyboard: its screen, lighting, keys and macros.
It runs on Linux, Windows and macOS and talks to the keyboard over its USB cable.

![The clock tab, with its built-in faces](docs/img/screens/clock-presets.png)

## What it does

- **Clock** – 50 built-in clock faces, colour themes, and an editor for drawing your own
- **Startup and images** – turn a GIF into the startup animation or the two image slots
- **Lighting** – backlight effects, colours and the indicator light, with a live preview
- **Keys and macros** – remap any key or the knob, and write the 16 macros
- **Time sync** – set the keyboard's clock from the computer
- **Firmware** – flash the vendor's V0104, V0111 or V0112 build
- **Defaults** – put back the clock, animation and images the keyboard came with

## Download

Get the latest build from the [releases page](https://github.com/jamosaur/gmk87-configurator/releases).
Guides are on the [website](https://jamosaur.github.io/gmk87-configurator/).

## Build from source

Needs [Rust](https://rustup.rs). On Linux, also the `libxkbcommon` development package.

```sh
cargo run --release
```

## Notes

- The keyboard must be plugged in by cable and in wired mode. Bluetooth and 2.4 GHz are not supported.
- This is an unofficial project and is not affiliated with ZUOYA. Erasing and flashing carry
  some risk: the app asks before each one and says what it will do.
