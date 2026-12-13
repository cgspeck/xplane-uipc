# Spec Delta

## MODIFIED Requirements

### Requirement: Shared mapping loader
The system SHALL provide a single shared function to load and resolve mappings from the plugin directory's `mappings.toml` file and its `aircraft/` layers, used at startup, when the user triggers a reload, and on the first flight-loop tick after every user-aircraft load. Each run SHALL read the files again and choose the aircraft layer for the aircraft loaded at that moment.

#### Scenario: Startup loads mappings via shared loader
- **WHEN** the plugin starts up (during `XPluginEnable`)
- **THEN** the system SHALL call the shared mapping loader to load and resolve mappings from `mappings.toml` and the `aircraft/` layers in the plugin directory
- **THEN** all resolved mappings SHALL be available in the plugin state

#### Scenario: Reload uses same shared loader
- **WHEN** the user clicks "Reload Mappings" in the plugin menu
- **THEN** the system SHALL call the same shared mapping loader used at startup, NOT a separate code path

#### Scenario: User aircraft load uses same shared loader
- **WHEN** the user loads another aircraft
- **THEN** the shared mapping loader SHALL run on the first flight-loop tick after the plane-loaded message, and choose the layer for the new aircraft

#### Scenario: Edited layer picked up on aircraft load
- **WHEN** the user edits `aircraft/zibo-737.toml` and then loads the Zibo, without clicking "Reload Mappings"
- **THEN** the edited layer SHALL be used

#### Scenario: Path is absolute and based on X-Plane system path
- **WHEN** the shared mapping loader resolves the path to `mappings.toml` and the `aircraft/` folder
- **THEN** the paths SHALL be constructed from `XPLMGetSystemPath` + `Resources/plugins/xplane-uipc/mappings.toml` and `Resources/plugins/xplane-uipc/aircraft/`
- **THEN** the paths SHALL be absolute filesystem paths

#### Scenario: Invalid file on reload preserves old mappings
- **WHEN** the user clicks "Reload Mappings", or loads an aircraft, and `mappings.toml` is missing or contains invalid TOML
- **THEN** the system SHALL log the error
- **THEN** the existing mappings SHALL remain unchanged and the plugin SHALL continue running normally

#### Scenario: Invalid layer doesn't block the defaults
- **WHEN** `mappings.toml` is valid but an aircraft layer file contains invalid TOML
- **THEN** the system SHALL log the error, skip that layer, and resolve the other mappings as usual

#### Scenario: Menu item exists
- **WHEN** the plugin is loaded
- **THEN** there SHALL be a "Reload Mappings" menu item under the X-Plane UIPC plugin menu
