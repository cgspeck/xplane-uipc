# Design

## Context

See proposal.md for why. What exists today:

- **`uipc-mapping`:**
  - `load_mappings(path)` reads one file into `MappingConfig { mappings, load_errors }`.
  - Each `RawMapping` becomes a `DatarefMapping`, or a load error naming its offset.
  - Duplicate offsets aren't detected.
- **`xplane_uipc`:**
  - `find_load_and_resolve_mappings` (`lib.rs`) loads `mappings.toml`, drops built-in and user-area offsets, and builds a `ResolvedMapping` for each mapping. Building one calls `XPLMFindDataRef` and `XPLMFindCommand`, and logs `dataref not found` / `command not found`.
  - The function runs at enable, from "Reload Mappings" and on the first tick after a user-aircraft `PLANE_LOADED` (`DATAREF_RESOLUTION_REQUIRED`).
  - If the file can't be loaded, it returns an error before replacing anything.
- **`diagnostics.rs`** reads the user aircraft's `.acf` file name and path with `XPLMGetNthAircraftModel(0)`. The path comes back with mixed separators, e.g. `C:\X-Plane 12/Aircraft/B737-800X/b738.acf`.
- **`uipc-mapping/tests/compound_mappings.rs`** loads `xplane_uipc/mappings.toml` and `mappings.tests.toml`, and runs `run(mappings, cases)`: each case first, then the coverage rules.
- **`xtask`** copies `mappings.toml` and `config.toml` into `dist`. `deploy` copies `dist` into the X-Plane plugin folder, and `mappings` copies `mappings.toml` there.

Findings that shape the design (`openspec/changes/archive/2026-12-03-add-dataref-lifecycle-diagnostics/findings.md`):

- Aircraft datarefs all exist on the first tick after `PLANE_LOADED`.
- `XPLMFindDataRef` returns NULL for orphaned datarefs.
- `acf_ICAO` is unreliable for telling aircraft apart.

## Goals / Non-Goals

**Goals:**
- Keep layer parsing, matching and merging in `uipc-mapping`, as plain functions that `cargo test` covers on Linux and Windows. The plugin supplies only the `.acf` path and an availability check.
- Leave how a resolved mapping reads and writes unchanged. Layers only decide which `DatarefMapping` each offset gets.
- Keep the Zibo's behaviour identical after its mappings move to a layer.

**Non-Goals:**
- Merging inside a mapping, such as adding one dataref to a default expression. A layer mapping replaces the whole default mapping for its offset.
- Checking overlaps between offsets that start at different addresses. That isn't checked today either.
- Layer support in `uipc-debug`.
- Layers for the Toliss, E175 and MD-82.

## Decisions

### Layer parsing shares the mapping parser

`load_mappings` is split so the per-entry conversion from `RawMapping` to `DatarefMapping`, with all its validation, runs on a list of raw mappings. Both of these call it:

- `load_mappings(path)`, which is unchanged for callers.
- A new `load_layer(path)`. It parses a `LayerFile { aircraft: AircraftTable, mapping: Vec<RawMapping> }`, where `AircraftTable { name: Option<String>, r#match: String }` uses `deny_unknown_fields`.

`load_layer` compiles `match` with the `regex` crate and rejects a second mapping for an offset already seen in that file. It returns an `AircraftLayer { name, file, regex, mappings, load_errors }`. `load_layers(dir)` reads `*.toml` files that don't end in `.tests.toml`, sorted by file name. It returns the layers that loaded, plus one error string for each file it skipped. A missing directory gives an empty list.

Alternative considered: a separate layer parser. That would duplicate the validation rules, and they would drift apart.

### Matching on the relative, normalised `.acf` path

`relative_acf_path(system_path, acf_path)`:

1. Turns `\` into `/` in both paths.
2. Strips the system-path prefix, ignoring ASCII case, since Windows paths are case-insensitive.
3. Returns the rest, e.g. `Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf`.

If the prefix doesn't match, it returns the whole normalised path. The regex is applied with `is_match`, so it isn't anchored unless the author anchors it.

`select_layer(layers, path)` returns the first layer that matches and the names of any others that also match.

The `.acf` path helper moves from `diagnostics.rs` to a small shared function in `xplane_uipc` (e.g. `aircraft::user_acf_path()`). Diagnostics and the loader both call it.

### Per-offset merge with an availability check passed in

```
merge(default: Vec<DatarefMapping>,
      layer: Option<&AircraftLayer>,
      missing: impl Fn(&DatarefMapping) -> Option<String>) -> Merged
```

`missing` returns the first dataref or command name that isn't found, or `None` if the mapping is available. For each layer mapping in file order:

- If it's available, it replaces every default mapping with the same `offset`. Duplicates in the default are all replaced, to match "one mapping per offset" in the layer.
- If it isn't available and the default maps that offset, the default mappings stay, and the fallback is recorded as `(offset, missing name)`.
- If it isn't available and the default doesn't map that offset, the layer mapping is used anyway.

Default mappings for offsets the layer doesn't mention stay in their original order. `Merged` carries the mappings and the counts from the layer, from the default, and fallen back.

`DatarefMapping` gains two helpers: `dataref_paths()` (the `dataref`, or every `datarefs` path, without its index) and `command_paths()` (the `write_commands` keys). The plugin's `missing` check uses them with silent `XPLMFindDataRef` and `XPLMFindCommand` calls. The `dataref not found` warnings still come from `ResolvedMapping::new` for the mappings that are chosen. So a layer mapping that fell back logs one info line, not a warning.

Alternative considered: resolving both mappings and keeping whichever has no null handles. That would log warnings for a mapping that isn't used. It would also need X-Plane to test, which this design avoids.

Alternative considered: treating only `datarefs` as required, not commands. The Zibo battery mappings read sim datarefs, and only their commands are Zibo-specific. Without counting commands, a layer like that would never fall back on the wrong aircraft.

### Resolution flow in the plugin

`find_load_and_resolve_mappings` becomes:

1. Load `mappings.toml`. On error, return it as today, so the old mappings stay.
2. Run `load_layers(aircraft_dir)` and log each skipped file and mapping load error at error level.
3. Get `relative_acf_path` and run `select_layer`. Warn if more than one layer matched.
4. Run `merge` with the XPLM-backed `missing` check, and log one fallback line per offset.
5. Log the summary line: path, layer name and file (or "no layer matched"), and the three counts.
6. Drop built-in and user-area offsets and build `ResolvedMapping`s, as today.

Nothing else changes about when it runs. The first tick after `PLANE_LOADED` already sees every aircraft dataref, so there's no warmup timer.

### Compound tests run per file

`shipped_compound_mappings` loads `mappings.toml` with `mappings.tests.toml`. It then loads each `xplane_uipc/aircraft/<name>.toml` with `load_layer` and its `<name>.tests.toml` (an empty case list if that file is missing). It also loads any orphaned `.tests.toml` as a failure. It calls the existing `run` for each pair and prefixes every failure with the file. All the failures are collected before the single assert, so one run lists every problem.

A layer with load errors, or a regex that doesn't compile, adds a failure instead of panicking.

### Shipping the folder

`dist` copies `xplane_uipc/aircraft/*.toml`, except `*.tests.toml`, into `dist/xplane-uipc/aircraft/`. `deploy` already copies `dist`. `cargo xtask mappings` also copies the layer files.

### Zibo layer contents

`xplane_uipc/aircraft/zibo-737.toml`:

- **Table:** `[aircraft] name = "Zibo 737"`, `match = '(?i)B737-800X[^/]*/b738\.acf$'`. This matches the Zibo's default install folder and versioned variants such as `B737-800X_4_00`, but not the Laminar 737 in `Laminar Research/Boeing B737-800/`.
- **`0x0D0C`, `0x281C` and `0x3102`:** today's mappings, minus the Citation X command `laminar/CitX/electrical/cmd_battery_left_toggle`.
- **`0x3367`:** today's mapping, unchanged.

`mappings.toml` keeps:

- **`0x0D0C`:** with `Nav`, `Bcn`, `Land`, `Taxi` and `Strb`. The expression becomes `$Nav 1 * $Bcn 2 * + $Land 4 * + $Taxi 8 * + $Strb 16 * +`, which is what today's expression gives when the Zibo datarefs read 0. The `write_exprs` stay, and there are no `write_commands`.
- **`0x281C` and `0x3102`:** without the two `laminar/B738/switch/battery_*` commands.
- **`0x3367`:** removed.

The `mappings.tests.toml` cases that set Zibo names or expect Zibo commands move to `aircraft/zibo-737.tests.toml`. The default offsets keep the cases that still apply.

## Risks / Trade-offs

- **[A user's Zibo is in a folder the regex doesn't match]** → The Zibo-only behaviour (wing and logo lights, doors, battery commands) silently stops. Mitigation:
  - The resolution log names the path and says no layer matched.
  - The README explains how to find the path, in that log line or the diagnostics identity line, and how to edit `match`.
  - The regex accepts versioned folder names.
- **[`cargo xtask deploy` overwrites user-edited layer files]** → This is the same as `mappings.toml` today. The README notes it.
- **[A layer offset overlaps a default mapping at a different start offset]** (e.g. the layer maps `0x0D0D` as a `u8`, inside the default's `u16` at `0x0D0C`) → Both are served, and the later write to the value table wins. This is documented, not checked, as it is in `mappings.toml` today.
- **[An availability check passes, but the dataref goes away later in the same aircraft session]** → Not seen in the findings. The handle reads 0 until the next resolution, which is the same as today.
- **[First match by file name is easy to get wrong]** → A warning names every layer that matched, and the summary line names the one used.

## Migration Plan

1. Ship the loader together with `aircraft/zibo-737.toml` and the reduced `mappings.toml` in one release. `cargo xtask deploy` installs both.
2. Anyone with local edits to the moved offsets in their deployed `mappings.toml` re-applies them in `aircraft/zibo-737.toml`. The README and release notes call this out.
3. Rollback: delete `aircraft/zibo-737.toml` and restore the previous `mappings.toml`, or install the previous release. Without layer files, the plugin behaves like today's single-file loader.
