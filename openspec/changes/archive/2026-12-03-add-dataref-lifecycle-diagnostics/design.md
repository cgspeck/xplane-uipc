# Design

## Context

See proposal.md for why. What exists today:

- `XPluginReceiveMessage` (`xplane_uipc/src/lib.rs`) handles only `XPLM_MSG_PLANE_LOADED` for the user plane. It sets `DATAREF_RESOLUTION_REQUIRED`, and the next flight-loop tick re-resolves mappings.
- `build.rs` defines `XPLM400` through `XPLM420`, so the headers declare `XPLMCountDataRefs`, `XPLMGetDataRefsByIndex`, `XPLMGetDataRefInfo`, `XPLMIsDataRefGood`, `XPLMHasFeature` and `XPLM_MSG_DATAREFS_ADDED`. Bindgen only generates allowlisted items, though, so these functions, the plugin and aircraft functions (`XPLMGetNthAircraftModel` from `XPLMPlanes.h`, which the wrapper headers must now include), `XPLMDataRefInfo_t` and the new message constants all need adding to the allowlist.
- Per-feature log levels (`[log_levels] key_write`, `lua_request`) are parsed by `parse_config_and_apply` and re-applied on reload.
- Captures go to `Resources/plugins/xplane-uipc/capture/`, using timestamps formatted with `chrono` in `ipc_host`.
- Every SDK call has to happen on X-Plane's main thread: plugin entry points, message handler, flight loop and menu handler.

What the documentation says about timing:

- The [XPLMDataAccess](https://developer.x-plane.com/sdk/XPLMDataAccess/) and [XPLMPlugin](https://developer.x-plane.com/sdk/XPLMPlugin/) pages online match the vendored 4.3.0 headers. They say plugin load order isn't guaranteed, that datarefs are orphaned rather than destroyed, and that `DATAREFS_ADDED` fires when new datarefs are registered. They don't say when `PLANE_LOADED` arrives relative to the aircraft's plugins starting.
- The [Deferred Initialization](https://developer.x-plane.com/article/deferredinitialization/) tech note tells aircraft-package plugins to register datarefs that drive animated objects in `XPluginStart`. Objects look up those datarefs while loading, and flight loops only run once all loading has finished. It also warns that a dataref can be found while its provider is disabled but may not be readable.
- The XPPython3 docs, which are third-party, describe the old aircraft's plugins being disabled and stopped before the new aircraft's plugins start and enable. That's when orphaning happens.

**Expected result:** datarefs behind cockpit animation should already be `good` in the `T+0s` dump. Anything that appears later is a non-animation or lazily created dataref, and those are the ones that would need a warmup period in the layered-mappings change.

## Goals / Non-Goals

**Goals:**
- Keep the SDK calls in a thin layer. Snapshot diffing, schedule handling, value formatting and TSV escaping go in plain functions that can be unit-tested without X-Plane.
- Cost nothing when off. The only work done when diagnostics are disabled is lifecycle log lines and the identity line.

**Non-Goals:**
- Changing mapping resolution. Orphan-aware resolution belongs to the layered-mappings change.
- A UI for browsing dumps. The TSV files are read with a spreadsheet, `grep` or `diff`.
- Dumping AI aircraft or reacting to their loads.

## Decisions

### A `diagnostics` module in `xplane_uipc`

The new code goes in `xplane_uipc/src/diagnostics.rs`, which `include!()`s the bindings like the other modules. It has two layers:

- `sdk` functions: enumerate datarefs, read records and values, build the plugin ID to name map, read aircraft identity.
- Pure functions over plain data: `Snapshot` diffing, `Schedule`, value formatting, TSV row writing.

Alternative considered: a new portable crate, so the pure part could also be tested on Linux. It isn't worth a crate for this. The pure functions are tested with `cargo test` on Windows, like the other `xplane_uipc` tests.

### Snapshots keyed by registration index

Datarefs are never destroyed during a sim run, so the registration index (the position from `XPLMGetDataRefsByIndex`) is stable for the whole session. A snapshot is a `Vec<RefRecord { index, name, types, writable, good, owner }>`. The previous snapshot's `(index → good)` is kept in a main-thread global `DiagState`, behind a `Mutex` like the other globals. The diff counts indexes beyond the previous length as new, and compares `good` for indexes present in both. The first dump diffs against an empty baseline.

The previous snapshot is kept whatever the scope. A dump with `plugins` scope still enumerates every dataref and filters only when writing rows, so the diff is always taken over the whole set and switching scope doesn't distort the counts.

### How X-Plane's own datarefs are recognised

The headers don't say which owner ID X-Plane's own datarefs report. When the plugin starts, it looks up a dataref that ships with the sim (`sim/time/total_running_time_sec`) and records its `owner` as the sim owner. In `plugins` scope, any dataref with that owner is left out. The owner ID found is logged at startup, which also answers the question for later.

Alternative considered: hard-coding `XPLM_NO_PLUGIN_ID`. That would be a guess, and if it's wrong, `plugins` scope would silently list nothing or everything.

### Owner names from a plugin list built per dump

At the start of each dump, `XPLMCountPlugins` and `XPLMGetNthPlugin` are enumerated, and `XPLMGetPluginInfo` is called on each to build `id → name`. Owner IDs not in the map, such as an unloaded plugin that owns orphaned datarefs, get `-`. This avoids calling `XPLMGetPluginInfo` with an ID that may be stale.

### Lifecycle logging level

This follows the `lua_request` pattern: an atomic level in `xplane_uipc`, set from `[log_levels] dataref_lifecycle` in `parse_config_and_apply` with the same parse and fallback helper (`parse_level_setting`), and a small `lifecycle_log!` helper that logs at the selected level. Unlike `lua_request`, the level lives in `xplane_uipc` rather than `ipc_host`, because the events arrive in the plugin entry points.

`XPLMHasFeature("XPLM_WANTS_DATAREF_NOTIFICATIONS")` is checked in `XPluginStart`. If it's present, the feature is enabled. If not, a warning is logged once.

### Scheduling in real time, from the flight loop

On a user-plane `PLANE_LOADED`, when `dump_on_aircraft_load` is true, the message handler takes the `msg` dump inline and stores a `Schedule { loaded_at: Instant, first_tick: Option<Instant>, pending: VecDeque<f64> }` in `DiagState`, replacing any existing one. The first flight-loop tick after the message records `first_tick`, and delays count from there. On each tick, the flight-loop callback checks whether the first pending delay has passed. If it has, the callback takes one dump and pops that delay. If several delays are overdue, it writes them on consecutive ticks, so no tick does more than one dump. The check runs before the `DATAREF_RESOLUTION_REQUIRED` handling, so the `T+0s` dump shows what the resolver is about to see.

The schedule uses real time (`Instant`), not sim time. Sim time stops while the sim is paused and during loading, and the question is how long, in wall-clock time, plugins take to register. The summary records the measured time since the first tick and since the message.

The first version counted delays from the message. The test run showed that loading takes 17–92 s between the message and the first tick, so every delay shorter than that fell due at once and the dumps ran back to back (see findings.md). Counting from the first tick makes `T+<n>s` mean n seconds after the aircraft finished loading, and the time since the message is still in the summary.

The `[diagnostics]` config is read into a global when the config loads, and copied into the schedule when the plane loads. That gives the "next aircraft load" behaviour in the spec without extra state.

### Values

Values are read according to `XPLMGetDataRefTypes`, in this order:
1. `Double`: `XPLMGetDatad`
2. `Float`: `XPLMGetDataf`
3. `Int`: `XPLMGetDatai`
4. `FloatArray` / `IntArray`: length via `Get*v(null)`, then the first 8 elements
5. `Data`: length via `XPLMGetDatab(null)`, then the first 64 bytes

The value's text is escaped (`\t`, `\n`, `\\`, non-printable bytes as `\xNN`) before it goes into the TSV.

### Dump trigger plumbing

The menu handler runs on the main thread, so "Dump Aircraft Datarefs" calls the dump function directly. No IPC command is needed. File names come from `chrono::Local::now()` in the capture format, the user plane's `.acf` file stem (read once per dump) and the label.

## Risks / Trade-offs

- **A dump is slow on the main thread.** `XPLMIsDataRefGood` is documented as slow, and a modern aircraft brings the total into the tens of thousands of datarefs. → Mitigation: dumps are opt-in or manual, at most one per tick, and each summary records how long it took. If dumps cause visible stutter, a later change can spread one dump across ticks.
- **Reading a value calls another plugin's accessor**, which may misbehave if called early in its lifecycle. → Mitigation: the reads are the same as DataRefTool's, and scheduled dumps are off by default. The `msg` dump is the riskiest, since it runs inside message handling. If it proves troublesome, it can be removed from the defaults.
- **Dump files pile up.** `all` scope at around 20k rows, 8 dumps per load and several loads per session gives tens of MB. → Accepted for an opt-in diagnostic. The summary line names each file, so old ones are easy to delete.
- **The sim owner lookup can fail** if the reference dataref is missing or reports an unexpected owner. → In that case `plugins` scope logs a warning and behaves like `all`, so a dump is never silently empty.

## Migration Plan

None. Everything new is additive. Scheduled dumps are off by default, and lifecycle lines can be silenced with `dataref_lifecycle = "off"`. To roll back, disable the setting or revert the change.

## Open Questions

- Which owner ID X-Plane's own datarefs report. The startup lookup handles it either way, and the first run logs the answer.
- Whether orphaned datarefs still report their original owner ID. The dumps will show this. Nothing in this change depends on the answer.
- Whether the expected result holds: animation datarefs are `good` by `T+0s`, and only non-animation or lazy datarefs appear later. The `msg` dump shows whether any of them exist even before the first tick. The answer feeds the warmup design of the layered-mappings change, not this one.
