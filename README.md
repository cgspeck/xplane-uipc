# XPlane UIPC

FSUIPC-like interface for X-Plane. Uses shared memory (IPC) to expose X-Plane datarefs as FSUIPC-compatible offsets, driven by a TOML mapping file.

Goals:

1. management of offsets in a config file;
2. stability -- should not crash when changing aircraft or liveries;
3. should work with Self Loading Cargo + ZiboMod 737

Non-goals:

1. supporting in-process access;
2. supporting WideFS UDP protocol;
3. full and complete support for FSUIPC protocol e.g. all offsets, write/triggering X-Plane actions

## X-Plane dependencies

Check the `mapping.toml`.

* [ZIBO mod B737-800x](https://forums.x-plane.org/forums/topic/138974-b737-800x-zibo-mod-info-installation-download-links/)
* [FlyWithLUA NG+](https://forums.x-plane.org/files/file/82888-flywithlua-ng-next-generation-plus-edition-for-x-plane-12-win-lin-mac/) to run accompanying script to inject dates and utc offsets
* [BetterPushback](https://forums.x-plane.org/files/file/90556-better-pushback-for-x-plane-1112/)

## Installation

1. copy `lua\Xplane_Uipc_Helper_Set_Date_Datarefs.lua` to `C:\X-Plane 12\Resources\plugins\FlyWithLua\Scripts`
2. extract plugin zip to `C:\X-Plane 12\Resources\plugins`

## Logs and Debugging

Logs are in:

* `C:\X-Plane 12\Log.txt` (plugin load & startup, menu actions)
* `C:\X-Plane 12\uipc.log` (requested missing offsets, read offsets that don't exist, trace logging etc)

You can modify the trace logging level in `C:\X-Plane 12\Resources\plugins\xplane-uipc\config.toml`. Setting it to `debug` or `trace` will generate a large `uipc.log` file very quickly.

Some client requests are logged at their own level, set in the `[log_levels]` table of the same file (`off`, `error`, `warn`, `info`, `debug` or `trace`; `info` by default). `log_level` still applies on top, so a `debug` level here only shows up when `log_level` is `debug` or `trace`.

| Setting | Logs |
|---|---|
| `key_write` | Application keys that clients such as FSInterrogate write to offset `0x8001` when they connect. |
| `lua_request` | Requests for FSUIPC to run a macro or Lua control, written to `0x0D70` (with a parameter at `0x0D6C`). The plugin can't run these; the log shows what a client asked for. Each distinct request and parameter is logged once, and again after **Clear Trace Log**. |
| `dataref_lifecycle` | User aircraft loads, unloads and livery changes, and datarefs being registered, with the sim's elapsed time and the number of registered datarefs. |

The older `[settings] key_write_log_level` still works, but `[log_levels] key_write` takes precedence when both are set.

You can also start/stop capture UIPC messages by clicking  "X-Plane UIPC" ->  "Start Capture" / "Stop Capture". Binary dumps of the shared memory IPC messages will be written to `C:\X-Plane 12\Resources\plugins\xplane-uipc\capture`.

### Aircraft and dataref diagnostics

Every time the user aircraft loads, `uipc.log` gets a line with its `.acf` file name and path, UI name, ICAO, description and author. Use these to work out what identifies an aircraft.

"X-Plane UIPC" -> "Dump Aircraft Datarefs" writes a dataref dump to `C:\X-Plane 12\Resources\plugins\xplane-uipc\dataref-dumps`. It's a tab-separated file with one row per dataref: registration index, name, types, whether it's writable, whether it's good (`0` means orphaned: its plugin has gone, and it reads 0), owner plugin ID and name, and current value. A summary line in `uipc.log` counts datarefs per owner and what changed since the previous dump.

To see how an aircraft's plugins register datarefs while it loads, set `dump_on_aircraft_load = true` in the `[diagnostics]` table of `config.toml`. A dump is then written when the aircraft-loaded message arrives (`msg`), and again after each delay in `dump_schedule_secs`, counted from the first frame after loading (`T+0s`). `dump_scope = "all"` adds X-Plane's own datarefs. Dumps take a moment on the main thread, so leave this off when you're not investigating.

## List of supported Offsets

See:

* [SLC-OFFSETS.md](docs\OFFSETS.md)
* [mappings.toml](xplane_uipc\mappings.toml)

## Extending mappings.toml / adding your own offsets

See [SLC-OFFSETS.md](docs\SLC-OFFSETS.md) for links and references.

Make your changes to `C:\X-Plane 12\Resources\plugins\xplane-uipc\mappings.toml` (or to an [aircraft layer](#aircraft-layers)), then click "X-Plane UIPC" ->  "Reload Mappings".

### Mapping tests

Expression mappings that combine several datarefs or handle writes, such as the lights bitmask `0x0D0C`, need test cases in [`xplane_uipc/mappings.tests.toml`](xplane_uipc/mappings.tests.toml). Each case gives dataref values and the expected offset value, or a client write and the expected dataref writes and command runs. The test fails if a compound mapping, or any part of one, has no case. The file's header describes the format.

```shell
cargo test -p uipc-mapping --test compound_mappings
```

### Aircraft layers

Mappings that only work in one aircraft go in an aircraft layer rather than in `mappings.toml`. A layer is a TOML file in the `aircraft` folder next to `mappings.toml` (`C:\X-Plane 12\Resources\plugins\xplane-uipc\aircraft`). Its `[aircraft]` table says which aircraft it's for, and its `[[mapping]]` entries use the same format as `mappings.toml`:

```toml
[aircraft]
name  = "My Aircraft"                     # optional: defaults to the file name
match = '(?i)/My Aircraft/my_plane\.acf$'  # regex on the .acf path

[[mapping]]
offset      = 0x0D0C
fsuipc_type = "u16"
datarefs    = {
    Nav  = "sim/cockpit2/switches/navigation_lights_on",
    Logo = "myaddon/lights/logo_switch",
}
expr        = "$Nav 1 * $Logo 256 * +"
```

`match` is a [regex](https://docs.rs/regex/latest/regex/#syntax) matched against the user aircraft's `.acf` path relative to the X-Plane folder, with `/` separators, such as `Aircraft/B737-800X/b738.acf`. It matches anywhere in the path unless you anchor it: `$` ties it to the end and `^` to the start. `(?i)` makes it case-insensitive. To find the path, load the aircraft and look in `uipc.log`: the mappings line says `Aircraft 'Aircraft/...': ...`, and the diagnostics identity line shows the full path.

When the user aircraft loads, and on "Reload Mappings", the plugin tries the layers in file-name order and uses the first one that matches. If others match too, the log warns and names them. Each offset in that layer replaces the `mappings.toml` mapping for the same offset, and offsets the layer doesn't map keep the `mappings.toml` mapping. If a dataref or command that a layer mapping names isn't found, that offset falls back to the `mappings.toml` mapping, and the log says which name was missing. An offset only the layer maps is used anyway. A layer that doesn't load is skipped with an error in the log, and the other mappings still load.

[`aircraft/zibo-737.toml`](xplane_uipc/aircraft/zibo-737.toml) is the shipped example. To write a new layer, take dataref dumps in the aircraft (see [Aircraft and dataref diagnostics](#aircraft-and-dataref-diagnostics)) to see which datarefs its plugins provide and when.

Compound layer mappings need test cases in `aircraft/<name>.tests.toml`, in the same format as `mappings.tests.toml`. These stay in the source tree and aren't shipped.

`cargo xtask deploy` and `cargo xtask mappings` overwrite the shipped layer files in the X-Plane folder, so keep your own changes in a file with a different name.

### Built-in offsets

Some offsets are generated by the plugin itself and need no entry in `mappings.toml`. They are read-only, and a mapping for the same offset is ignored with a warning in the log.

| Offset   | Type  | Description |
|----------|-------|-------------|
| `0x337E` | `u16` | Activity counter. It goes up by one on every update cycle (`update_rate_hz`) and wraps at `0xFFFF`. Reloading mappings doesn't reset it. |

### User area

FSUIPC sets aside the 64 bytes at `0x66C0`–`0x66FF` for general use. Clients store their own data there and read it back. The plugin keeps whatever is written there, byte for byte, and returns it on read, shared by all clients. Writes that run past `0x66FF` are cut off at the end of the area, and reads past it return zeros.

The area is all zeros when the plugin starts. "Reload Mappings" and "Reset Warnings" don't clear it. A `mappings.toml` entry inside the area is ignored, with a warning in the log.

## Project Structure

| Crate | Type | Purpose |
| ------- | ------ | --------- |
| `xplane_uipc/` | X-Plane plugin (`cdylib`)| Loads as a plugin into X-Plane, reads `mappings.toml`, evaluates dataref expressions, and writes results to shared memory |
| `ipc_host/` | Library (`cdylib` + `rlib`) | Windows IPC/shared-memory mechanism; communication layer between plugin and FSUIPC clients |
| `uipc-expr/` | Library | RPN-style expression parser and evaluator for offset value formulas |
| `uipc-mapping/` | Library | Loads and validates `mappings.toml` into offset definitions |
| `uipc-debug/` | Binary (TUI) | Offline and live debug tool for evaluating mappings against static data or a running IPC host |
| `expr-calculator/` | Binary (REPL) | Standalone REPL for interactively testing RPN expressions |
| `fsuipc-test-client/` | .NET Console App | Reads FSUIPC offsets from any compatible host (interactive TUI or batch JSON mode) |
| `xtask/` | Build tool | Build system tasks -- `dist`, `deploy` |

## Development

### Linux (cross-compile checks)

Most development can be done on Linux. The `Makefile` drives formatting, linting, cross-compilation, and testing in one command:

```shell
make          # runs: fmt, clippy, check, test (everything that can run on Linux)
make test     # run tests only (portable crates)
make check    # type-check Windows crates via cross-compilation
make clippy   # lint all crates (portable natively, Windows via cross-compilation)
make fmt      # check formatting
```

`make clippy` and `make check` cross-compile the Windows-only crates (`xplane_uipc`, `ipc_host`, `uipc-debug`) using `--target x86_64-pc-windows-msvc`. This verifies Rust type-checking and borrow-checking without needing a Windows linker. Tests for these crates can only run on Windows.

**Prerequisites:**

```shell
rustup target add x86_64-pc-windows-msvc

# Arch Linux
sudo pacman -S mingw-w64-headers    # provides windows.h for bindgen

# Debian/Ubuntu
sudo apt install mingw-w64-x86-64-dev
```

### Windows (full build + deploy)

Full builds, linking, and plugin deployment require Windows with LLVM installed (`winget install LLVM.LLVM`).

```shell
cargo xtask dist      # release build + package to dist/xplane-uipc/
cargo xtask deploy    # dist + copy to C:\X-Plane 12\Resources\plugins\xplane-uipc
cargo test            # run all tests including ipc_host
```

## Tools

### RPN Expression REPL (`expr-calculator`)

A standalone REPL for interactively testing the RPN expression language used in `mappings.toml`.

```shell
cargo run -p expr-calculator
```

Supports tab completion, basic arithmetic, logical operators, and functions (`abs`, `round`).

### Mapping Debugger (`uipc-debug`)

TUI tool for testing offset mappings against static state data or a live IPC host.

```shell
# Offline mode -- evaluate mappings against a static CSV
cargo run -p uipc-debug -- -m xplane_uipc/mappings.toml -s uipc-debug/state.csv --no-ipc

# Live mode -- start IPC host for FSUIPC client testing
cargo run -p uipc-debug -- -m xplane_uipc/mappings.toml -s uipc-debug/state.csv
```

See `uipc-debug/README.md` for full keybindings and options.

### FSUIPC Test Client (`fsuipc-test-client`)

Moved to [a dedicated repository](https://github.com/cgspeck/fsuipc-test-client).

## License

GNU LGPLv3.

FSUIPC is a trademark of Pete Dowson. This plugin is an independent implementation and is not affiliated with or endorsed by the FSUIPC project.

X-Plane SDK License [viewable here](./vendor/x-plane-sdk/4.3.0/SDK/license.txt).