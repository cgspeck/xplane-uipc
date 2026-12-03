# Spec Delta

## Purpose

Per-aircraft mapping files that override `mappings.toml` offset by offset for the aircraft they match, falling back to the default mapping for any offset whose aircraft-specific datarefs or commands aren't available.

## ADDED Requirements

### Requirement: Aircraft layer files

Aircraft layers SHALL be the `*.toml` files in `Resources/plugins/xplane-uipc/aircraft/`, except files ending in `.tests.toml`. A layer SHALL have an `[aircraft]` table with a required `match` regex and an optional `name`, and `[[mapping]]` entries in the same format as `mappings.toml`. `name` SHALL default to the file name without `.toml`. A missing folder SHALL mean there are no layers, and SHALL NOT be an error.

#### Scenario: Layer file
- **GIVEN** `aircraft/zibo-737.toml` with `[aircraft] name = "Zibo 737"`, `match = 'B737-800X/b738\.acf$'` and three `[[mapping]]` entries
- **THEN** it is a layer named `Zibo 737` with three mappings

#### Scenario: Name defaults to the file name
- **GIVEN** `aircraft/toliss-a320.toml` whose `[aircraft]` table has only `match`
- **THEN** the layer is named `toliss-a320`

#### Scenario: Test-case files are not layers
- **GIVEN** `aircraft/zibo-737.tests.toml`
- **THEN** it is not loaded as a layer

#### Scenario: No aircraft folder
- **WHEN** the `aircraft/` folder doesn't exist
- **THEN** only `mappings.toml` is used, and no error is logged

### Requirement: Invalid layer files are skipped

A layer file with invalid TOML, no `[aircraft]` table, no `match`, an unknown key in `[aircraft]`, or a `match` that isn't a valid regex SHALL be skipped with an error naming the file. Its mapping errors SHALL be reported like those in `mappings.toml`, and a mapping with an error SHALL be left out. A second mapping for an offset already mapped in the same layer SHALL be a load error naming the file and the offset. A bad layer SHALL NOT stop `mappings.toml` or other layers loading.

#### Scenario: Invalid regex
- **WHEN** a layer has `match = "ToLiss("`
- **THEN** an error names the file and the regex, the layer is skipped, and the default mappings still load

#### Scenario: Duplicate offset in a layer
- **WHEN** a layer maps `0x0D0C` twice
- **THEN** the first mapping is kept and a load error names the file and `0x0D0C`

### Requirement: Layer matched by .acf path

When mappings are resolved, the user aircraft's `.acf` path SHALL be matched against each layer's `match` regex, in ascending file-name order. The path SHALL be relative to the X-Plane folder, with `/` separators. The regex SHALL match anywhere in the path unless it's anchored, and SHALL be case-sensitive unless it uses `(?i)`. The first layer that matches SHALL be used. If no layer matches, only `mappings.toml` SHALL be used.

#### Scenario: Toliss matched by folder
- **GIVEN** the user aircraft `C:\X-Plane 12\Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf` and a layer with `match = '^Aircraft/ToLissA32'`
- **THEN** the path matched is `Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf`, and the layer is used

#### Scenario: Zibo and the Laminar 737 share a file name
- **GIVEN** a layer with `match = 'B737-800X/b738\.acf$'`
- **WHEN** the user aircraft is `Aircraft/Laminar Research/Boeing B737-800/b738.acf`
- **THEN** the layer isn't used

#### Scenario: No layer matches
- **WHEN** the user aircraft is the C172 and no layer matches its path
- **THEN** all offsets come from `mappings.toml`

### Requirement: Several layers match

When more than one layer matches, the first in file-name order SHALL be used, and a warning SHALL name the layer used and every other layer that matched.

#### Scenario: Two Toliss layers
- **GIVEN** `aircraft/a-toliss.toml` and `aircraft/b-toliss-a320.toml` both match the Toliss A320
- **THEN** `a-toliss` is used and a warning names both layers

### Requirement: Layer mappings override per offset

Mappings SHALL be merged by `offset`. For each offset the chosen layer maps, its mapping SHALL be used when it is available. Otherwise the default mapping for that offset SHALL be used, if `mappings.toml` has one, and if not the layer mapping SHALL still be used. Every offset that only `mappings.toml` maps SHALL use the default mapping. The merged mappings SHALL then go through the same built-in and user-area checks as `mappings.toml` mappings do today.

#### Scenario: Layer replaces the default
- **GIVEN** the Zibo is loaded, its layer maps `0x0D0C`, and every dataref and command in that mapping is found
- **THEN** `0x0D0C` uses the layer mapping, not the default one

#### Scenario: Default fills offsets the layer doesn't map
- **GIVEN** the Zibo layer doesn't map `0x02BC`
- **THEN** `0x02BC` uses the `mappings.toml` mapping

#### Scenario: Layer-only offset
- **GIVEN** a layer maps `0x3367` and `mappings.toml` doesn't
- **THEN** `0x3367` uses the layer mapping whether or not its datarefs are found

### Requirement: Availability of a layer mapping

A layer mapping SHALL be available when every dataref it names (`dataref`, or every `datarefs` entry, ignoring any `[N]` index) and every `write_commands` command is found at resolution time. Static mappings SHALL always be available. A dataref whose plugin has been unloaded SHALL count as not found.

#### Scenario: Missing dataref falls back
- **GIVEN** a layer maps `0x0D0C` with `Logo = "laminar/B738/toggle_switch/logo_light"`, and that dataref isn't found
- **THEN** `0x0D0C` uses the default mapping

#### Scenario: Missing command falls back
- **GIVEN** every dataref of a layer mapping is found but one of its `write_commands` isn't
- **THEN** the offset uses the default mapping

#### Scenario: Orphaned dataref after an aircraft switch
- **GIVEN** the Zibo was loaded, then the C172, with a layer that matches the C172 and maps `0x0D0C` with a `laminar/B738/...` dataref
- **THEN** that dataref counts as not found, and `0x0D0C` uses the default mapping

### Requirement: Layer selection is logged

Each resolution SHALL log at info level the `.acf` path it matched, the layer used (name and file) or that no layer matched, and how many offsets came from the layer, from the default, and fell back. Each fallback SHALL be logged at info level with the offset, the layer, and the first dataref or command that wasn't found.

#### Scenario: Zibo resolution
- **WHEN** the Zibo is loaded with the Zibo layer installed
- **THEN** the log names `Aircraft/B737-800X/b738.acf`, `Zibo 737` and `aircraft/zibo-737.toml`, and gives the three counts

#### Scenario: Fallback line
- **WHEN** `0x0D0C` falls back because `laminar/B738/toggle_switch/logo_light` isn't found
- **THEN** an info line names `0x0D0C`, the layer, and that dataref

### Requirement: Zibo 737 layer

A layer `aircraft/zibo-737.toml` SHALL ship, matching the Zibo 737's `.acf` path but not the Laminar 737's. It SHALL map `0x0D0C`, `0x281C`, `0x3102` and `0x3367` as `mappings.toml` mapped them before this change, without the Citation X terms. The default mappings for those offsets SHALL no longer name Zibo datarefs or commands, and `0x3367` SHALL be removed from `mappings.toml`.

#### Scenario: Zibo behaviour kept
- **GIVEN** the Zibo is loaded
- **WHEN** a client reads or writes `0x0D0C`, `0x281C`, `0x3102` or `0x3367`
- **THEN** the same values are served and the same datarefs and commands are written or run as before this change

#### Scenario: Other aircraft no longer look up Zibo datarefs
- **GIVEN** the Toliss A320 is loaded
- **THEN** the log has no `dataref not found` or `command not found` warnings for `laminar/B738/...` or `737u/...` names

#### Scenario: Lights on other aircraft
- **GIVEN** an aircraft with no layer and `sim/cockpit2/switches/taxi_light_on = 1`
- **WHEN** a client reads `0x0D0C`
- **THEN** bit `8` is set, as it was before this change when no Zibo dataref was found
