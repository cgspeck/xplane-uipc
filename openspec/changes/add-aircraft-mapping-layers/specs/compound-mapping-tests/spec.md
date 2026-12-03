# Spec Delta

## MODIFIED Requirements

### Requirement: Test-case file

`xplane_uipc/mappings.tests.toml` SHALL hold `[[case]]` entries for `mappings.toml`, and each shipped aircraft layer `xplane_uipc/aircraft/<name>.toml` SHALL have its cases in `xplane_uipc/aircraft/<name>.tests.toml`. Each case SHALL have an `offset`, a `name`, and a `state` table mapping the mapping's `datarefs` names to values. Names left out of `state` SHALL be `0`, as an unavailable dataref is. A case with `write` SHALL be a write case, and any other case SHALL be a read case. Test-case files SHALL NOT be copied into `dist`.

#### Scenario: Read case

- **GIVEN** a case with `offset = 0x0D0C`, `state = { Bcn = 1 }` and `expect = 2`
- **THEN** it is a read case for the lights offset with every other light off

#### Scenario: Write case

- **GIVEN** a case with `offset = 0x0D0C`, `write = 2` and `expect_datarefs = { Nav = 0, Bcn = 1, Land = 0, Taxi = 0, Strb = 0 }`
- **THEN** it is a write case

#### Scenario: Layer cases are checked against the layer

- **GIVEN** `aircraft/zibo-737.tests.toml` has a case for `0x0D0C` with `state = { Logo = 1 }`
- **THEN** the case is evaluated against the Zibo layer's `0x0D0C` mapping, not the one in `mappings.toml`

### Requirement: Coverage

The test SHALL fail, listing each gap by file and offset, when a compound mapping in the shipped `mappings.toml` or in a shipped aircraft layer:

- has no read case;
- is writable and has no write case;
- has a `datarefs` name used by its `expr` or `update_if_expr` that is not non-zero in any of its read cases;
- has a `write_exprs` target not expected non-zero in any of its write cases, unless its write expression is a constant (such as `UseSys = "0"`);
- has a `write_commands` command not expected to run in any of its write cases.

A shipped layer SHALL also load without errors, and its `match` SHALL be a valid regex.

#### Scenario: New compound mapping without cases

- **WHEN** a compound mapping is added to `mappings.toml` with no cases
- **THEN** `cargo test` fails naming its offset

#### Scenario: Untested part

- **GIVEN** the lights mapping has read cases, but none sets `Logo` non-zero
- **THEN** `cargo test` fails naming `0x0D0C` and `Logo`

#### Scenario: Layer without a test-case file

- **WHEN** a layer with a compound mapping is added to `xplane_uipc/aircraft/` without a `.tests.toml` file
- **THEN** `cargo test` fails naming the layer file and the offset

#### Scenario: Layer with an invalid regex

- **WHEN** a shipped layer has `match = "ToLiss("`
- **THEN** `cargo test` fails naming the layer file

### Requirement: Invalid cases

The test SHALL fail when a case names an offset with no mapping or with a non-compound mapping in the file the cases belong to, uses a `state` name that isn't in the mapping's `datarefs`, gives a write case for a mapping that isn't writable, or has an expectation name or command that the mapping doesn't have. A `.tests.toml` file in `xplane_uipc/aircraft/` with no matching layer file SHALL also fail the test.

#### Scenario: Typo in a state name

- **WHEN** a lights case has `state = { Bcon = 1 }`
- **THEN** the test fails naming the case and `Bcon`

#### Scenario: Stale offset

- **WHEN** a case names an offset that has been removed from `mappings.toml`
- **THEN** the test fails naming the case

#### Scenario: Offset moved to a layer

- **WHEN** `0x3367` is moved from `mappings.toml` to the Zibo layer but its case stays in `mappings.tests.toml`
- **THEN** the test fails naming the case

#### Scenario: Orphaned test-case file

- **WHEN** `aircraft/old-aircraft.tests.toml` exists without `aircraft/old-aircraft.toml`
- **THEN** the test fails naming the file
