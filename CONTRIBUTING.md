# Contributing to Aurex

Bug reports, device packs and code are all welcome. For a large change, open an issue first so that
nobody builds something that doesn't fit.

## Get started

You need Windows, a current stable Rust and the Visual Studio C++ build tools.

```powershell
cargo run -p aurex-app
cargo test --workspace --locked
```

A running Aurex locks its own program file. Close it before you build, or add `--target-dir target/next`.

To try things without touching your own settings, use another folder:

```powershell
$env:AUREX_CONFIG_DIR = "$PWD\target\config"
```

The [README](README.md#how-it-is-put-together) explains which crate does what.

## Add a device

Start with a [device pack](docs/packs.md): a JSON file, no Rust. Write Rust only when a pack can't
describe the protocol. In the pull request, name the exact model you tested on.

## Rules for code that talks to hardware

- Send live colors only. Never send a command that saves to a device: it wears out the memory and the
  change stays after Aurex is gone.
- Never send bytes to a device that wasn't recognised first.
- Say plainly when something was never run on real hardware.
- Don't load the driver in `driver/` on a computer you care about. It is unsigned and has never been loaded.

## Pull requests

- Keep each one about a single thing, and add a test when behavior changes.
- Match the code around your change. Don't reformat whole files: the code isn't formatted with plain `cargo fmt`.
- Text in the app, the code and the documents is in English.
- Only add code, pictures or fonts whose license allows use under GPL v3, and name their source.

Contributions are accepted under the project's license, [GPL-3.0-only](LICENSE).
