# Tasks

## 1. Layer loading in `uipc-mapping`

- [ ] 1.1 Split `load_mappings` so the conversion from `RawMapping` to `DatarefMapping` runs on a list of raw mappings, with `load_mappings(path)`'s behaviour unchanged. Verify that the existing `uipc-mapping` tests and `compound_mappings` pass unchanged.
- [ ] 1.2 Add `regex` to `uipc-mapping`. Add `load_layer(path)` (`[aircraft]` table with `deny_unknown_fields`, required `match`, `name` defaulting to the file stem, regex compiled, a second mapping for one offset rejected as a load error) and `load_layers(dir)` (`*.toml` without `*.tests.toml`, sorted by file name, a skipped file reported as an error, a missing folder giving no layers). Verify with unit tests for:
  - a valid layer
  - the default name
  - an invalid regex
  - a missing `[aircraft]` table
  - an unknown key in `[aircraft]`
  - a duplicate offset
  - a skipped `.tests.toml`
  - a missing folder
  - file-name ordering
- [ ] 1.3 Add `relative_acf_path(system_path, acf_path)` and `select_layer(layers, path)` (first match, plus the other matches). Verify with unit tests for:
  - `C:\X-Plane 12\` + `C:\X-Plane 12/Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf` → `Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf`
  - a prefix that differs only in case
  - a path outside the X-Plane folder
  - no match
  - two matches
- [ ] 1.4 Add `DatarefMapping::dataref_paths()` and `command_paths()`, and `merge(default, layer, missing)` returning the merged mappings and the counts from the layer, from the default, and fallen back with the missing name. Verify with unit tests for:
  - a layer mapping that replaces the default
  - a missing dataref falling back
  - a missing command falling back
  - a layer-only offset that is kept even when its datarefs are missing
  - offsets only the default maps being kept in order
  - a static layer mapping that is always available
  - no layer

## 2. Plugin resolution

- [ ] 2.1 Move the user aircraft `.acf` path lookup out of `diagnostics.rs` into a shared helper used by both diagnostics and the loader. Verify that the diagnostics unit tests and clippy pass, and that the identity line in `uipc.log` is unchanged in the sim.
- [ ] 2.2 Change `find_load_and_resolve_mappings` to the flow in design.md:
  - load the default, then the layers
  - select a layer, warning when several match
  - merge with a silent `XPLMFindDataRef` / `XPLMFindCommand` availability check
  - log one fallback line per offset, and a summary line
  - then drop built-in and user-area offsets and resolve as today

  Verify with clippy and `cargo test`, and in the sim: loading the C172 logs "no layer matched" with its path, and a deliberately broken layer file logs an error while the defaults still load.

## 3. Zibo 737 layer

- [ ] 3.1 Create `xplane_uipc/aircraft/zibo-737.toml` with the `[aircraft]` table and `match` from design.md. Move `0x0D0C`, `0x281C`, `0x3102` (each without the Citation X command) and `0x3367` into it. Reduce the defaults for `0x0D0C`, `0x281C` and `0x3102` in `xplane_uipc/mappings.toml`, and remove `0x3367` from it. Update the comments in the `mappings.toml` header that use B738 datarefs as examples. Verify that both files load with no errors in a unit test, and that the Zibo regex matches `Aircraft/B737-800X/b738.acf` and `Aircraft/B737-800X_4_00/b738.acf` but not `Aircraft/Laminar Research/Boeing B737-800/b738.acf`.
- [ ] 3.2 Move the Zibo-specific cases from `xplane_uipc/mappings.tests.toml` into `xplane_uipc/aircraft/zibo-737.tests.toml`, and adjust the remaining default cases to the reduced mappings. Verify that both files pass the compound test once group 4 runs it per file. Until then, run the default file through the existing test.

## 4. Compound tests per file

- [ ] 4.1 Extend `shipped_compound_mappings` to run every shipped layer against its `<name>.tests.toml`. Failures name the file. A layer with load errors or an invalid regex fails, and so does a `.tests.toml` file without a layer. Update the header of `mappings.tests.toml` to describe layer case files. Verify with:
  - inline runner tests: a layer without cases fails naming the file and offset, and an orphaned test-case file fails
  - `cargo test -p uipc-mapping --test compound_mappings` passing on the shipped files

## 5. Shipping and docs

- [ ] 5.1 Make `cargo xtask dist` copy `xplane_uipc/aircraft/*.toml`, except `*.tests.toml`, to `dist/xplane-uipc/aircraft/`, and make `cargo xtask mappings` copy them to the X-Plane plugin folder. Verify that after `cargo xtask dist`, `dist/xplane-uipc/aircraft/zibo-737.toml` exists and no `.tests.toml` file is in `dist`.
- [ ] 5.2 Add a README section on aircraft layers. It covers:
  - the folder and the file format
  - matching on the relative `.acf` path, how to find it (the resolution log line, or the diagnostics identity line) and how to anchor a regex or make it case-insensitive
  - first match wins, and per-offset fallback
  - test-case files
  - that `deploy` overwrites shipped layer files

  It also points to the dataref dumps for writing a new layer. Verify that the README's example layer loads with `load_layer` in a doc-backed unit test, or by copying it into a test fixture.

## 6. Integration

- [ ] 6.1 Run the AGENTS.md gate: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`, `cargo xtask dist`. Verify that all of them pass.
- [ ] 6.2 Deploy and run in X-Plane: cold start in the Zibo, then switch to the Toliss A320, then the C172, then back to the Zibo. Verify:
  - The Zibo loads log the Zibo layer with no fallbacks.
  - The other aircraft log no `laminar/B738` or `737u` not-found warnings.
  - FSInterrogate (or SLC) reads the lights `0x0D0C` and doors `0x3367` on the Zibo as before.
  - Toggling the battery through `0x3102` still runs the B738 battery commands on the Zibo.
