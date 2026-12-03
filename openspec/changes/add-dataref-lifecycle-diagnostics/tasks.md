# Tasks

## 1. Configuration

- [x] 1.1 Add `[log_levels] dataref_lifecycle` to the config structs and apply it on load and reload with `parse_level_setting`, into a new runtime level in `xplane_uipc` (reset to `info` when `config.toml` fails to parse, as the other levels are). Verify with config tests for a valid value, a missing value and an invalid value
- [x] 1.2 Add a `[diagnostics]` table (`dump_on_aircraft_load`, default false; `dump_scope`, default `plugins`, invalid → warning + `plugins`; `dump_schedule_secs`, default `[0, 1, 2, 5, 10, 20, 30]`) and normalise the schedule (drop negative and non-finite values with a warning, drop duplicates, sort). Verify with config tests for defaults, an invalid scope and `[5, -1, 2]` → `[2, 5]` plus a warning
- [x] 1.3 Document `[diagnostics]` and `dataref_lifecycle` with comments in `xplane_uipc/config.toml` and in the README's logging/diagnostics section. Verify that the shipped `config.toml` still parses (config test, or `cargo xtask dist` followed by loading it in the sim)

## 2. Pure diagnostics logic (`xplane_uipc/src/diagnostics.rs`)

- [x] 2.1 Add the module with `include!()` of the bindings, `RefRecord` and `Snapshot` types, and add `chrono` to `xplane_uipc/Cargo.toml`. Verify with `cargo clippy --workspace --all-targets -- -D warnings`
- [x] 2.2 Implement value formatting (scalar; array length + first 8; byte length + first 64 escaped) and TSV escaping (`\t`, `\n`, `\\`, `\xNN`). Verify with unit tests for each type, including embedded tabs and newlines and non-printable bytes
- [x] 2.3 Implement the snapshot diff (new since previous by index, good→orphaned, orphaned→good, per-owner counts, empty baseline on first dump). Verify with unit tests for first dump, growth, orphaning and un-orphaning
- [x] 2.4 Implement `Schedule` (start instant plus ascending pending delays; `due(now)` pops at most one; replaced on a new load). Verify with unit tests using injected instants: default schedule order, a late tick reports the actual delay, overdue delays come out one per call, replacement cancels pending ones
- [x] 2.5 Implement the TSV writer (header row, rows in registration order, scope filter by sim owner, falling back to all when the sim owner is unknown) and the file name builder (`<timestamp>_<acf-stem>_<label>.tsv`, capture timestamp format). Verify with unit tests over in-memory records and a writer to a `Vec<u8>`

## 3. SDK layer

- [x] 3.1 Enumerate datarefs (`XPLMCountDataRefs`, `XPLMGetDataRefsByIndex`, `XPLMGetDataRefInfo`, `XPLMIsDataRefGood`, `XPLMGetDataRefTypes`) into `RefRecord`s, read values by type per the design, and build the plugin `id → name` map from `XPLMCountPlugins` / `XPLMGetNthPlugin` / `XPLMGetPluginInfo`. Verify with clippy, and by a manual dump in the sim producing rows with names, owners and values
- [x] 3.2 Look up the sim owner from `sim/time/total_running_time_sec` at startup and log it. Verify that the startup log line shows the owner ID
- [ ] 3.3 Implement `dump(label)`: create `Resources/plugins/xplane-uipc/dataref-dumps/` if needed, write the file, keep the previous snapshot in `DiagState`, log the summary line with the duration, and log an error without panicking on I/O failure. Verify that a dump into a read-only directory logs an error and the sim keeps running
- [x] 3.4 Read aircraft identity (`XPLMGetNthAircraftModel(0)`, `acf_ui_name`, `acf_ICAO`, `acf_descrip`, `acf_author`, with `-` for unreadable fields). Verify that the identity line appears for the Zibo and the Toliss

## 4. Plugin wiring

- [x] 4.1 In `XPluginStart`, check `XPLMHasFeature("XPLM_WANTS_DATAREF_NOTIFICATIONS")` and enable it, or warn once if it isn't offered. Verify that no warning appears in `uipc.log` on X-Plane 12
- [x] 4.2 In `XPluginReceiveMessage`, log lifecycle lines for user-plane `PLANE_LOADED`, `PLANE_UNLOADED` and `LIVERY_LOADED`, and for `DATAREFS_ADDED` (previous and new count, elapsed time); log the identity line on user-plane `PLANE_LOADED`; when `dump_on_aircraft_load` is set, take the `msg` dump and start a new schedule. Keep the existing `DATAREF_RESOLUTION_REQUIRED` behaviour. Verify that loading an aircraft logs the lines in order and that an AI plane load logs none of them
- [x] 4.3 In `flight_loop_callback`, before the resolution check, take at most one due scheduled dump per tick. Verify with `dump_on_aircraft_load = true` that `msg`, `T+0s` … `T+30s` files appear, and that reloading an aircraft mid-schedule restarts it
- [x] 4.4 Add the "Dump Aircraft Datarefs" menu item, calling `dump("manual")`. Verify that selecting it writes one `manual` file and a summary line, with scheduled dumps disabled

## 5. Integration and test run

- [x] 5.1 Run the AGENTS.md gate: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`, `cargo xtask dist`. Verify that all of them pass
- [x] 5.2 Deploy and run the aircraft test script in one session with `dump_on_aircraft_load = true`: cold start with the Zibo, then switch to the Toliss A320, X-Crafts E175, the built-in MD, back to the Toliss and back to the Zibo. Verify that each load produces identity, lifecycle and dump output, and keep the logs and dumps for the layered-mappings design
- [x] 5.3 Write up the findings (registration timing per aircraft, `DATAREFS_ADDED` on re-registration, orphaned types, values and owners, the sim owner ID, dump durations) as notes for the follow-up layered-mappings change. Verify that the notes answer each question in proposal.md
