# Aurex

One app for all the RGB lighting in a computer, whatever the brand. Written in Rust with
[GPUI](https://www.gpui.rs). Windows first; Linux and macOS can follow.

![The Home page: a desk lit by the current profile, with effects, profiles and devices below it](docs/screenshots/home.png)

![Studio: effects stacked in layers, with the colors, speed and size of the selected one](docs/screenshots/studio.png)

Most devices in these pictures are samples that come with Aurex, not connected hardware.

## Install

Download `Aurex-<version>-setup.exe` from [Releases](https://github.com/whydnxx/aurex/releases/latest) and
run it. It needs no administrator rights. It isn't signed yet, so Windows may show "Windows protected your
PC": choose **More info**, then **Run anyway**.

Aurex collects no data: see [PRIVACY.md](PRIVACY.md).

## Build it yourself

```powershell
cargo build --release
.\target\release\aurex.exe
```

The result is a single program, `target\release\aurex.exe`, with every font, icon and picture inside.
Building needs Rust (edition 2024) and the Visual Studio C++ build tools.

| Option | |
| --- | --- |
| `--page studio` | Opens on a page: `home`, `devices`, `lighting`, `studio`, `layout`, `profiles`, `automation`, `settings` |
| `--panel` | Opens the small panel next to the clock |
| `--background` | Starts without a window |

Settings, profiles and packs live in `%APPDATA%\Aurex`. Set `AUREX_CONFIG_DIR` to use another folder.

## What it can drive

| Hardware | How |
| --- | --- |
| ASUS Aura motherboards and their 5 V headers (USB) | Directly |
| Anything that follows the HID LampArray standard (Windows Dynamic Lighting) | Directly |
| USB devices described by a [device pack](docs/packs.md) | Directly |
| Everything else OpenRGB knows | Through a running OpenRGB with its SDK server on |

Aurex only sends live colors. It never saves anything to a device, so restarting the computer
brings back what the device did before.

Of these, only the Aura driver has been run against real hardware (TUF GAMING B650M-E WIFI).
LampArray and OpenRGB follow their published protocols and are covered by tests, not by devices.

Lights on memory sticks need a driver of Aurex's own, which is [being written](driver/README.md). Until
it is signed, Aurex can only reach them through OpenRGB.

## Make a release

```powershell
powershell -ExecutionPolicy Bypass -File release.ps1
```

This tests everything and makes `target\dist\Aurex-<version>-setup.exe`. It installs for one user,
without administrator rights, and updates an older version in place. `--quiet` asks nothing.
Nothing is signed yet, so Windows warns about an unknown publisher.

To publish, raise `version` in `Cargo.toml`, commit, and push a tag with the same number, like `v0.1.0`.
GitHub then runs the script above and puts the setup on the Releases page.

The package for the Microsoft Store is made separately: see [packaging](packaging/README.md).

## How it is put together

- `crates/aurex-core`: effects, layers, profiles, rules and the engine that plays them. No UI, no hardware.
- `crates/aurex-drivers`: finds and drives hardware.
- `crates/aurex-app`: the window, the tray icon and what is specific to Windows (`src/system`).
- `crates/aurex-setup`: installs and removes Aurex on Windows.
- `driver`: a Windows driver for the lights of memory sticks, in the making. Aurex doesn't use it yet.

To support more hardware, from least to most work:

1. Write a [device pack](docs/packs.md), a JSON file. No Rust.
2. Implement `UsbDriver` in `aurex-drivers` for a USB device with a protocol of its own. `aura.rs` is an example.
3. Implement `Backend` for something that isn't USB.

A new platform needs its own version of `src/system/windows.rs`; `other.rs` shows what is expected.

## Tests

```powershell
cargo test
```

## Contributing

Bug reports, device packs and code are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).
Report security problems privately, as [SECURITY.md](SECURITY.md) describes.

## License

Copyright (C) 2026 WYCA

Aurex is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License, version 3](LICENSE), as published by the Free Software Foundation.
It is distributed in the hope that it will be useful, but without any warranty; without even the
implied warranty of merchantability or fitness for a particular purpose.

Whoever passes on a built Aurex also has to offer the source code it was built from.

### The work of others

- Libraries: each under its own license, all compatible with the GPL. Setup installs the texts as `third-party.txt`.
- Fonts: Barlow and Chakra Petch, SIL Open Font License (`assets/fonts`).
- Icons: [Lucide](https://lucide.dev), ISC and MIT (`assets/licenses`).
- Desk pictures (`assets/scene`): modeled and rendered for Aurex, without outside models or textures.
- Brand logos: drawings from [Simple Icons](https://simpleicons.org), CC0. The names and logos are trademarks
  of their owners, which the GPL gives no right to. They only show which device is which. None of these
  companies made or endorses Aurex.
