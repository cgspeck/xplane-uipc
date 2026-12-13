## Why

Every offset for every aircraft lives in one `mappings.toml`. Expressions already mix sim datarefs with Zibo 737 (`laminar/B738/...`, `737u/...`) and Citation X (`laminar/CitX/...`) datarefs, relying on an unavailable dataref reading 0. Adding the Toliss A320, X-Crafts E175 and MD-82 that way would make each of those expressions longer and harder to test.

The diagnostics change answered the timing questions this needed (`openspec/changes/archive/2026-12-03-add-dataref-lifecycle-diagnostics/findings.md`):

- Every aircraft's datarefs exist by the first flight-loop tick after it loads, which is when mappings are already resolved.
- `XPLMFindDataRef` returns NULL for orphaned datarefs.

So per-aircraft layers can be chosen and checked at resolution time, with no warmup period.

## What Changes

- **Aircraft layers:** a `Resources/plugins/xplane-uipc/aircraft/` folder of mapping files.
  - Each file has an `[aircraft]` table with a `name` and a `match` regex, and `[[mapping]]` entries in the same format as `mappings.toml`.
  - Files ending in `.tests.toml` are ignored.
- **Matching:** when mappings are resolved, the user aircraft's `.acf` path is matched against each layer's regex, in file-name order.
  - The path is relative to the X-Plane folder, with `/` separators, e.g. `Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf`.
  - The first layer that matches is used. If others also match, a warning names them.
  - `mappings.toml` stays the default layer.
- **Per-offset fallback:** a layer mapping replaces the default mapping for its offset, but only if every dataref and command it names is found.
  - If any isn't found, the default mapping for that offset is used, and the fallback is logged.
  - If the default has no mapping for the offset, the layer mapping is used as it is.
  - Offsets the layer doesn't map come from the default.
- **Re-selection:** the layer is chosen again on every user-aircraft load and on "Reload Mappings".
  - A layer file with invalid TOML or a missing or invalid `match` logs an error, and that file is skipped.
  - A second mapping for the same offset in one layer is a load error for that mapping.
  - Errors in a layer never stop the default mappings from loading.
- **Logging:** the resolution log names the chosen layer and the path it matched. It also counts the offsets taken from the layer, from the default, and those that fell back.
- **Zibo 737 layer:** a new `aircraft/zibo-737.toml` takes over the Zibo-only parts of the current mappings: the lights bitmask `0x0D0C`, the battery offsets `0x281C` and `0x3102`, and the doors `0x3367`.
  - The default versions of those offsets keep only sim datarefs (and the Citation X parts, which stay for now).
  - **BREAKING** for anyone who edited `mappings.toml` to change those Zibo offsets: their edits must move to the layer file.
- **Tests:** compound-mapping cases cover each shipped layer through a sibling `aircraft/<name>.tests.toml`, under the same coverage rules as `mappings.toml`.
- **Shipping:** `cargo xtask dist`, `deploy` and `mappings` ship the `aircraft/` folder, leaving out `*.tests.toml`.

Layers for the Toliss A320, X-Crafts E175 and MD-82 are not part of this change. Each one will be its own change, written from that aircraft's dataref dumps.

## Capabilities

### New Capabilities

- `aircraft-mapping-layers`: per-aircraft mapping files, how one is matched to the loaded aircraft, and how its mappings are merged with the defaults offset by offset, with fallback when a layer mapping's datarefs or commands aren't found.

### Modified Capabilities

- `mapping-loader`: the shared loader also loads the aircraft layers, picks one for the user aircraft, and runs on every user-aircraft load as well as at startup and on "Reload Mappings". A bad layer file is skipped without affecting the defaults.
- `compound-mapping-tests`: the test also checks the compound mappings in each shipped aircraft layer, against that layer's own test-case file.

## Impact

- **`uipc-mapping`:**
  - Layer file parsing (`[aircraft]` plus `[[mapping]]`) and loading the `aircraft/` folder.
  - Matching a layer by regex on the `.acf` path.
  - A per-offset merge that takes an availability check from the caller, so it can be tested without X-Plane.
  - Gains a `regex` dependency, which is already in the workspace lock file through other crates.
- **`xplane_uipc`:**
  - `find_load_and_resolve_mappings` (`lib.rs`) loads and merges the layers, using the user aircraft's `.acf` path and dataref and command lookups.
  - The `.acf` path helper moves out of `diagnostics.rs` so both can use it.
- **Mapping files:**
  - `xplane_uipc/mappings.toml` loses its Zibo-only dataref and command terms.
  - New files: `xplane_uipc/aircraft/zibo-737.toml` and `xplane_uipc/aircraft/zibo-737.tests.toml`.
  - `xplane_uipc/mappings.tests.toml` cases for the moved offsets are updated.
- **Tests:** `uipc-mapping/tests/compound_mappings.rs` runs over every shipped layer.
- **`xtask`:** copies `xplane_uipc/aircraft/*.toml`, except `*.tests.toml`, into `dist` and the X-Plane plugin folder.
- **README:** a section on aircraft layers, and how to find an aircraft's `.acf` path and datarefs with the diagnostics.
- **Unchanged:** `uipc-debug` still loads a single mapping file. Layer support there can follow later.
