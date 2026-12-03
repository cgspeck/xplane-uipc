## Why

We plan to split `mappings.toml` into layers per aircraft, picked by matching the aircraft name. To design that, we need to know how aircraft plugins (Toliss A320, X-Crafts E175, Zibo 737) register datarefs over time. The SDK docs don't say whether an aircraft's datarefs exist when `XPLM_MSG_PLANE_LOADED` arrives. The [Deferred Initialization](https://developer.x-plane.com/article/deferredinitialization/) tech note implies that datarefs driving animated objects are registered before flight loops start, but it says nothing about other datarefs. They do say that datarefs are never destroyed during a sim run, only orphaned (still found, reading 0, not writable). That means "dataref not found" isn't a reliable test across aircraft switches, and the current plugin may serve 0 from an orphaned dataref. We need data from the sim before deciding on warmup and fallback rules. The same tools will be needed every time a new aircraft layer is written, to find its name fields and dataref prefixes.

## What Changes

- Log the user aircraft's identity on every user-plane load: `.acf` file name and path, `acf_ui_name`, `acf_ICAO`, `acf_descrip`, `acf_author`.
- Enable `XPLM_WANTS_DATAREF_NOTIFICATIONS`. Log dataref lifecycle events (user plane loaded, unloaded and livery loaded; datarefs added) with sim elapsed time and the total dataref count, at a new `[log_levels] dataref_lifecycle` level.
- Add a dataref dump: a TSV file listing datarefs with type, writability, whether the handle is good or orphaned, owning plugin, and current value. Write a one-line summary of each dump to `uipc.log`, with counts per owner, changes since the previous dump, and how long the dump took.
- Add a "Dump Aircraft Datarefs" menu item that writes a dump immediately.
- Add an opt-in `[diagnostics]` table to `config.toml`. When `dump_on_aircraft_load = true`, dumps are written when the user-plane-loaded message arrives, on the first flight loop tick after it, and at each delay in `dump_schedule_secs`. `dump_scope` selects plugin-owned datarefs only, or all datarefs.

Reading or acting on the results (layered mappings, warmup, orphan-aware resolution) is out of scope. It will be a later change, informed by the dumps.

## Capabilities

### New Capabilities
- `dataref-diagnostics`: Aircraft identity logging, dataref lifecycle event logging, and on-demand and scheduled dataref dumps.

### Modified Capabilities

None. Mapping resolution and the existing log levels behave as before.

## Impact

- **`xplane_uipc/src/lib.rs`**: Enable the notification feature in `XPluginStart`. Handle `PLANE_UNLOADED`, `LIVERY_LOADED` and `DATAREFS_ADDED` in `XPluginReceiveMessage`. Parse `[diagnostics]` and `[log_levels] dataref_lifecycle`. Drive scheduled dumps from the flight loop.
- **New `xplane_uipc/src/diagnostics.rs`**: Aircraft identity, dataref enumeration (`XPLMCountDataRefs`, `XPLMGetDataRefsByIndex`, `XPLMGetDataRefInfo`, `XPLMIsDataRefGood`, `XPLMGetPluginInfo`), value formatting, the TSV writer, the dump schedule and the summary diff.
- **`xplane_uipc/src/menu.rs`**: "Dump Aircraft Datarefs" menu item.
- **`xplane_uipc/config.toml`**, **README**: Document `[diagnostics]` and `dataref_lifecycle`.
- New output directory `Resources/plugins/xplane-uipc/dataref-dumps/`, next to `capture/`.
- `xplane_uipc` gains a `chrono` dependency for dump timestamps. `ipc_host` already uses it, so nothing new enters the workspace. The SDK headers define the XPLM400 APIs, but bindgen only generates allowlisted items. **`xplane_uipc/build.rs`** and **`xplane_sdk.h`** therefore add them, `XPLMPlanes.h` and the new message constants to the allowlist.
