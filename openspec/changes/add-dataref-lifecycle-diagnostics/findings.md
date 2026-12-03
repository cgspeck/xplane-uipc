# Findings from the test run (2026-12-03)

These notes are for the layered-mappings change. They come from two X-Plane 12 sessions run with this change deployed. The logs and dumps are in `dataref-dumps/` (`uipc-first-run.log`, `uipc-second-run.log` and 90 TSV files, plugins scope).

- **Run 1:** cold start in the Zibo, a manual dump, then a config reload with `dump_on_aircraft_load = true` and a switch to the MD-82.
- **Run 2:** cold start in the Zibo, then Toliss A320, X-Crafts E175, MD-82, Toliss, Zibo, PA-18, C172 and MD-82. The schedule was extended to `[0, 1, 2, 5, 10, 20, 30, 60, 90]`, and the PA-18 and C172 were swapped out before 30 seconds.

## Answers to the proposal's questions

### When do an aircraft's datarefs exist?

**Not at `PLANE_LOADED`, but all of them by the first flight-loop tick.** This held on every load in both runs, for all six aircraft types.

- At `PLANE_LOADED` the new aircraft's plugins have registered nothing. The `msg` dump has none of its datarefs, and the previous aircraft's are already orphaned.
- They're registered before `LIVERY_LOADED`. The total in the livery-loaded line already matches what the first tick sees, apart from 35 more datarefs on the Zibo cold start.
- The `T+0s` dump (first tick) already has every one of them `good`. That includes the 3185 Toliss and 5055 Zibo datarefs that came back on the second load of each.
- Later dumps only picked up datarefs from non-aircraft plugins, such as LiveTraffic's `libxplanemp/contrail/lifetime` at `T+5s`, or sim-owned ones. Nothing owned by an aircraft appeared after `T+0s`, up to 44–72 s after the first tick.

**Time from `PLANE_LOADED` to the first tick:**

| Aircraft | Time |
|---|---|
| Zibo, cold start | 92 s |
| Zibo, second load | 46 s |
| Toliss | 31–33 s |
| E175 | 25 s |
| PA-18 | 20 s |
| C172 | 18 s |
| MD-82 | 17–18 s |

The existing resolution point, the first tick after `PLANE_LOADED`, already sees every aircraft dataref. A warmup period isn't needed for these aircraft.

**Datarefs each aircraft registers, from the `msg` → `T+0s` diff:**

| Aircraft | Count | Owners | Main prefixes |
|---|---|---|---|
| Zibo 737 | 5055 | XLua 1.3.0r1 (2650), ZIBOmod_plugin (2405) | `laminar/B738`, `laminar/b738`, `ToGate/B738`, `zibomod/`, `737u/` |
| Toliss A320 | 3185 | AirbusFBW - XP11 (1743), A319/A321 (SASL) (1164), librain (278) | `ckpt/`, `AirbusFBW/`, `toliss_airbus/` |
| X-Crafts E175 | 161 | SASL (93), ERJ Functions (68) | `XCrafts/`, `xcraft/`, `xcrafts/` |
| MD-82 | 94 | XLua 1.1.0r1 | `laminar/md82`, `laminar/gpws` |
| PA-18 | 17 | XLua 1.1.0r1 | `laminar/pa18`, `laminar/PA18` |
| C172 | 10 | XLua 1.1.0r1 | `laminar/c172`, `laminar/C172` |

Each aircraft brings its own XLua instance: the Zibo's is 1.3.0r1, and the Laminar aircraft use 1.1.0r1. The same prefix appears in different cases, so prefix matching has to be case-sensitive and exact.

### What do orphaned datarefs look like?

When the user plane unloads, all of its datarefs are orphaned immediately, before the next aircraft's `PLANE_LOADED`. An orphaned dataref:

- **Reports owner `-1` (`XPLM_NO_PLUGIN_ID`).** It doesn't keep its original owner.
- **Keeps its types and its `writable` flag.** For example, `laminar/B738/toggle_switch/wing_light` is `float`, writable 1, good 0.
- **Reads 0.** Arrays and byte data read `len=0`.
- **Gets the same index back when it's re-registered.** The Zibo and Toliss second loads both show their whole set going orphaned → good.

**`XPLMFindDataRef` returns NULL for an orphaned dataref.** This is the most important result for the layered-mappings design, and the opposite of what the proposal assumed. After switching away from the Zibo, every Zibo dataref in `mappings.toml` was logged as `dataref not found`, even though the dumps list them as orphaned at the same index. These were `737u/doors/*` (XLua) and `laminar/B738/toggle_switch/{logo_light,taxi_light_brightness_pos,wing_light}` (ZIBOmod_plugin). When the Zibo came back, they resolved again.

The SDK headers only promise that a handle you already hold stays usable, reading 0, once it's orphaned. They don't say what `XPLMFindDataRef` returns for one. So, at resolution time, "not found" covers both "never registered this session" and "provider unloaded". It's a reliable fallback signal, and `XPLMIsDataRefGood` isn't needed. A handle kept from an earlier aircraft, on the other hand, silently reads 0. The plugin must keep re-resolving on every user-plane load, which it already does.

### Does `DATAREFS_ADDED` fire on re-registration?

**No.** It fires only when the total count grows. Nothing was logged on the second Toliss, Zibo or MD-82 loads, although their datarefs became good again.

It's also late. It arrives 0.7–13 s after the first tick, as one batch per aircraft load. For example, the Zibo's 8581 → 13752 came 6.7 s after `T+0s`. It isn't usable as a "datarefs ready" trigger. The first tick after `PLANE_LOADED` is earlier and covers re-registration too.

### What owner ID do X-Plane's own datarefs have?

`0`, found from `sim/time/total_running_time_sec`. That's distinct from the `-1` that orphaned datarefs report. 6778 datarefs were registered when this plugin started, and 8581 once the sim had finished starting.

### How long does a dump take?

3–17 ms for up to 17,220 datarefs, values included, with most around 10–12 ms. `XPLMIsDataRefGood` and the value reads cost nothing noticeable at this size. A full dump at plugins scope is about 0.5 MB. The 90 dumps in run 2 came to 44 MB.

## Aircraft identity

| Aircraft | `.acf` file | Path folder | `acf_ui_name` | `acf_ICAO` |
|---|---|---|---|---|
| Zibo | `b738.acf` | `Aircraft/B737-800X/` | Boeing 737-800X | B738 |
| Toliss A320 | `a320_StdDef.acf` | `Aircraft/ToLissA320_V1p3p3/` | ToLiSs A320 Std Def | **A20N** |
| X-Crafts E175 | `E175.acf` | `Aircraft/Free Embraer E175 v3.1.0/` | X-Crafts Free E175 | **E170** |
| MD-82 | `MD80.acf` | `Aircraft/Laminar Research/McDonnell Douglas MD-82/` | McDonnell Douglas MD-82 | MD82 |
| PA-18 | `PA-18-150.acf` | `Aircraft/Laminar Research/Piper PA-18 Super Cub/` | Piper PA-18 Super Cub | PA18 |
| C172 | `Cessna_172SP.acf` | `Aircraft/Laminar Research/Cessna 172 SP/` | Cessna Skyhawk | C172 |

`acf_ICAO` doesn't reliably identify an aircraft: the E175 reports `E170`, and the Toliss A320 ceo reports `A20N`. The `.acf` file name, the path and `acf_ui_name` all do.

## What this means for the layered-mappings change

1. **Resolve at the first flight-loop tick after a user-plane `PLANE_LOADED`**, as now. Every aircraft dataref exists by then, so no warmup timer is needed for these six aircraft. If one is wanted as a safety net, a single re-resolve of the unresolved entries a few seconds later would be enough.
2. **Per-offset fallback can use `XPLMFindDataRef` returning NULL.** At resolution time this covers both unknown and orphaned datarefs, so the plugin won't serve 0 from an orphan as long as it re-resolves on every load. A held handle should never outlive the aircraft it was resolved for.
3. **Match aircraft layers on the `.acf` path or file name**, or on `acf_ui_name`. Not on `acf_ICAO`.
4. **Don't rely on `DATAREFS_ADDED`** for readiness or re-registration.

## Problems found in the diagnostics

- **Delays are measured from `PLANE_LOADED`, as the spec says, but loading takes 17–92 s.** Every delay shorter than the load time falls due at once, so those dumps are written on consecutive ticks right after `T+0s`. In the Zibo cold start, `T+1s` to `T+30s` were all taken within 9 s of the first tick. The conclusions above still hold, because the `T+60s` and `T+90s` dumps and the run 1 manual dump cover 44–90 s after the first tick. **Fixed:** delays now count from the first tick, and the summary gives the time since both the first tick and the message.
- **File names use local time with a `Z` suffix**, while `uipc.log` timestamps are UTC. In this session the two differ by 11 hours. The format was copied from capture (`ipc_host/src/lib.rs:189`), which has the same problem. **Fixed:** both now use UTC, through one helper, `ipc_host::capture::file_timestamp`.
- **The sim's elapsed time stands still during loading.** The unloaded, loaded and livery-loaded lines of one switch all show the same elapsed value, so only the `uipc.log` timestamps show the real timing.

## Follow-up run (after the fixes)

A third session (`additional test/` in the repo root: MD-82 cold start, Zibo, C172, PA-18, a failed write and a capture) checked the fixes and task 3.3.

- **Schedule:**
  - Each `T+<n>s` dump ran at n seconds after the first frame, within 0.06 s, including the Zibo, which took 47 s to load. The summaries give both times, e.g. `'T+10s' at 10.05s after the first frame (57.35s after aircraft load)`.
  - `T+1s` sometimes ran 2–4 s late, because the first frames after a load take several seconds each. It ran on the first tick it was due, as the spec says.
- **Restart:** switching from the C172 to the PA-18 cancelled the C172's remaining dumps, and the PA-18 got its own `msg` dump and a fresh `T+0s`.
  - The C172's `T+5s` was due about 2 s before its unload but wasn't written. This is most likely because no flight-loop tick ran while the aircraft-selection screen was open. Run 2 shows the same gap before each switch.
- **UTC names:** dump and capture file names now match the UTC times in `uipc.log` to the millisecond. For example, the log line at `11:38:05.170Z` goes with the capture file `2026-12-03T11-38-05.170Z.bin`.
- **Task 3.3:**
  - With a file put where the `dataref-dumps` folder should be, a manual dump logged `ERROR Failed to write dataref dump …: Cannot create a file when that file already exists. (os error 183)`, and the sim kept running.
  - After the folder was put back, the next manual dump succeeded. Its diff ran against the last successful dump, as it should: a failed dump doesn't replace the previous snapshot.

## Other checks

Task 4.2's AI-aircraft check passed: AI aircraft were present during run 2, and the log has lifecycle and identity lines only for user-aircraft loads.
