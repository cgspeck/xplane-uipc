# dataref-diagnostics Specification

## Purpose

Diagnostics that show which aircraft is loaded and how datarefs are registered, orphaned and re-registered while X-Plane runs, so mapping layers per aircraft can be written and their resolution rules checked against real sim behaviour.

## Requirements

### Requirement: Aircraft identity logged on user plane load

When X-Plane sends `XPLM_MSG_PLANE_LOADED` for the user plane (index 0), the plugin SHALL log one info-level line holding the `.acf` file name, the `.acf` path and the values of `sim/aircraft/view/acf_ui_name`, `acf_ICAO`, `acf_descrip` and `acf_author`. A field that can't be read SHALL appear as `-`. Loads of other planes (index other than 0) SHALL NOT produce this line.

#### Scenario: User plane loaded
- **WHEN** the user loads the Toliss A321
- **THEN** `uipc.log` gets one info line with its `.acf` file name and path, UI name, ICAO, description and author

#### Scenario: AI plane loaded
- **WHEN** X-Plane loads an AI plane at index 3
- **THEN** no aircraft identity line is logged

### Requirement: Dataref lifecycle events logged

The plugin SHALL log a line for each user-plane `XPLM_MSG_PLANE_LOADED`, `XPLM_MSG_PLANE_UNLOADED` and `XPLM_MSG_LIVERY_LOADED`, and for each `XPLM_MSG_DATAREFS_ADDED`. Each line SHALL include the event, the sim elapsed time and the total number of registered datarefs. `DATAREFS_ADDED` lines SHALL also include the previous count. The plugin SHALL request dataref notifications when it starts.

#### Scenario: Datarefs added during aircraft load
- **WHEN** an aircraft plugin registers datarefs and X-Plane sends `XPLM_MSG_DATAREFS_ADDED` with a new total of 9500, after a previous total of 8200
- **THEN** a lifecycle line containing `8200`, `9500` and the elapsed time is logged

#### Scenario: Notifications unsupported
- **WHEN** X-Plane does not offer `XPLM_WANTS_DATAREF_NOTIFICATIONS`
- **THEN** a warning is logged once at startup, and the other lifecycle lines are still logged

### Requirement: Lifecycle log level

Lifecycle lines SHALL be logged at the level set by `dataref_lifecycle` in `config.toml`'s `[log_levels]` table. Accepted values are `off`, `error`, `warn`, `info`, `debug` and `trace`. A missing setting SHALL mean `info`. An invalid value SHALL log a warning and fall back to `info`. The setting SHALL be re-applied when the config is reloaded.

#### Scenario: Lifecycle logging silenced
- **WHEN** `[log_levels] dataref_lifecycle = "off"` and the user loads an aircraft
- **THEN** no lifecycle lines are logged, and the aircraft identity line is still logged

#### Scenario: Invalid level
- **WHEN** `[log_levels] dataref_lifecycle = "loud"`
- **THEN** a warning naming the setting is logged, and lifecycle lines are logged at info

### Requirement: Dataref dump file contents

A dataref dump SHALL be a UTF-8, tab-separated file with a header row and one row per dataref in registration order. The columns SHALL be: registration index, name, types, writable, good, owner plugin ID, owner plugin name, and value. `good` SHALL be `1` for a handle that is valid and not orphaned, and `0` otherwise. A tab or newline inside a value SHALL be escaped.

#### Scenario: Orphaned dataref
- **WHEN** a dump is written after switching from the Zibo 737 to the Toliss A321
- **THEN** the rows for the Zibo's `laminar/B738/...` datarefs are present, with `good` = `0`

#### Scenario: Header row
- **WHEN** any dump is written
- **THEN** its first line is the column names, separated by tabs

### Requirement: Dataref dump values

The value column SHALL hold an int, float or double dataref's scalar value. For an int or float array, it SHALL hold the array length followed by up to the first 8 elements. For byte data, it SHALL hold the length followed by up to the first 64 bytes, with non-printable bytes escaped. Unreadable datarefs SHALL show `-`.

#### Scenario: Array value
- **WHEN** a dump includes a float array of 16 elements
- **THEN** its value shows the length 16 and the first 8 elements

#### Scenario: Byte data value
- **WHEN** a dump includes `sim/aircraft/view/acf_ui_name`
- **THEN** its value shows the byte length and the aircraft name text

### Requirement: Dataref dump scope

`[diagnostics] dump_scope` SHALL select which datarefs a dump lists: `plugins` (the default) lists datarefs registered by plugins, and `all` lists every dataref, X-Plane's own included. An invalid value SHALL log a warning and fall back to `plugins`. If X-Plane's own datarefs can't be told apart from plugin datarefs, `plugins` SHALL log a warning and list every dataref.

#### Scenario: Plugins scope
- **WHEN** `dump_scope` is unset and a dump is written
- **THEN** the dump lists plugin-registered datarefs and no datarefs owned by X-Plane itself

#### Scenario: All scope
- **WHEN** `dump_scope = "all"` and a dump is written
- **THEN** the dump also lists X-Plane's own datarefs, such as `sim/cockpit2/switches/beacon_on`

### Requirement: Dataref dump location and naming

Dumps SHALL be written to `Resources/plugins/xplane-uipc/dataref-dumps/`, which SHALL be created if it doesn't exist. Each file SHALL be named `<timestamp>_<acf>_<label>.tsv`. The timestamp is UTC, in the capture file format. `<acf>` is the user plane's `.acf` file name without extension. `<label>` is `manual`, `msg` or `T+<n>s`. A dump that can't be written SHALL log an error and SHALL NOT affect the simulator.

#### Scenario: Scheduled dump file name
- **WHEN** the 5-second scheduled dump runs after the Toliss A321 (`a321.acf`) is loaded
- **THEN** a file named `<timestamp>_a321_T+5s.tsv` is written to the dumps directory

#### Scenario: Directory missing
- **WHEN** the dumps directory doesn't exist and a dump is requested
- **THEN** the directory is created and the dump is written

#### Scenario: Write fails
- **WHEN** the dump file can't be created
- **THEN** an error is logged and the plugin keeps running

### Requirement: Dataref dump summary

Every dump SHALL log one info-level summary line with: label, file path, number of datarefs listed, counts per owner plugin, how many datarefs are new since the previous dump this session, how many changed from good to orphaned and from orphaned to good, and how long the dump took in milliseconds. The first dump of a session SHALL report changes against an empty baseline.

#### Scenario: Summary after aircraft switch
- **WHEN** a dump follows an earlier dump, and in between the Zibo 737 was unloaded and the Toliss A321 loaded
- **THEN** the summary line counts the new Toliss datarefs, and counts the Zibo datarefs as changed from good to orphaned

### Requirement: Manual dataref dump

The plugin menu SHALL have a "Dump Aircraft Datarefs" item. Selecting it SHALL write one dump labelled `manual` immediately, whatever `[diagnostics]` says.

#### Scenario: Manual dump with scheduled dumps disabled
- **WHEN** `dump_on_aircraft_load` is false and the user selects "Dump Aircraft Datarefs"
- **THEN** one dump labelled `manual` is written and summarised

### Requirement: Scheduled dumps on aircraft load

When `[diagnostics] dump_on_aircraft_load = true`, a user-plane `XPLM_MSG_PLANE_LOADED` SHALL write a `msg` dump while handling the message. It SHALL then write one dump per delay in `dump_schedule_secs`, on the first flight-loop tick at or after that many real-time seconds since the first flight-loop tick after the message. A delay of `0` means that first tick. Delays count from the first tick, not from the message, because the aircraft loads between the two, which can take more than a minute. The setting defaults to false.

#### Scenario: Default schedule
- **WHEN** `dump_on_aircraft_load = true`, `dump_schedule_secs` is unset, and the user loads an aircraft
- **THEN** dumps labelled `msg`, `T+0s`, `T+1s`, `T+2s`, `T+5s`, `T+10s`, `T+20s` and `T+30s` are written

#### Scenario: Slow aircraft load
- **WHEN** the first flight-loop tick comes 40 seconds after the message
- **THEN** only the `T+0s` dump runs on that tick, and the `T+1s` dump runs on the first tick at least 1 second later

#### Scenario: Disabled by default
- **WHEN** `[diagnostics]` is absent and the user loads an aircraft
- **THEN** no dumps are written

### Requirement: Dump schedule configuration

`dump_schedule_secs` SHALL default to `[0, 1, 2, 5, 10, 20, 30]`. Negative or non-finite delays SHALL be ignored with a warning, and duplicates SHALL be dropped. Dumps SHALL run in ascending delay order. Each scheduled dump's summary SHALL include the actual time since the first tick and since the message. `[diagnostics]` changes SHALL take effect on the next aircraft load after a config reload.

#### Scenario: Invalid delay
- **WHEN** `dump_schedule_secs = [5, -1, 2]`
- **THEN** a warning about `-1` is logged, and dumps run at 2 and 5 seconds

#### Scenario: Dump runs late
- **WHEN** the 1-second dump is due but the next flight-loop tick comes 1.4 seconds after the first tick
- **THEN** the `T+1s` dump runs on that tick, and its summary reports 1.4 seconds after the first tick

### Requirement: Dump schedule restarts on a new load

A user-plane `XPLM_MSG_PLANE_LOADED` that arrives while scheduled dumps are still pending SHALL cancel the pending dumps and start a new schedule from the new message.

#### Scenario: Aircraft reloaded during schedule
- **WHEN** the user loads another aircraft 4 seconds into a schedule
- **THEN** the old schedule's 5-to-30-second dumps aren't written, and a new `msg` dump and schedule start for the new aircraft
