//! Aircraft mapping layers: mapping files that apply to the aircraft whose
//! `.acf` path matches their `match` regex, overriding `mappings.toml` offset
//! by offset.

use regex::Regex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::mapping::{DatarefMapping, RawMapping, convert_mappings};

/// File-name suffix of compound-mapping test cases, which share the folder
/// with the layers but aren't layers.
pub const TESTS_SUFFIX: &str = ".tests.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AircraftTable {
    name: Option<String>,
    r#match: String,
}

#[derive(Debug, Deserialize)]
struct LayerFile {
    aircraft: Option<AircraftTable>,
    #[serde(default, rename = "mapping")]
    mappings: Vec<RawMapping>,
}

/// One aircraft layer file.
#[derive(Debug)]
pub struct AircraftLayer {
    /// `[aircraft] name`, or the file name without `.toml`.
    pub name: String,
    pub file: PathBuf,
    pub regex: Regex,
    /// At most one mapping per offset.
    pub mappings: Vec<DatarefMapping>,
    /// Errors in individual mappings, which were left out. Each names its offset.
    pub load_errors: Vec<String>,
}

/// The layers in a folder that loaded, and an error for each file skipped.
#[derive(Debug, Default)]
pub struct LayerSet {
    pub layers: Vec<AircraftLayer>,
    pub errors: Vec<String>,
}

/// Load one layer file. Errors that make the whole file unusable (unreadable,
/// invalid TOML, no or invalid `[aircraft]` table, invalid regex) are returned
/// as `Err`, naming the file.
pub fn load_layer<P: AsRef<Path>>(path: P) -> Result<AircraftLayer, String> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read '{}': {}", path.display(), e))?;
    let raw: LayerFile = toml::from_str(&text)
        .map_err(|e| format!("TOML parse error in '{}': {}", path.display(), e))?;
    let Some(aircraft) = raw.aircraft else {
        return Err(format!("'{}' has no [aircraft] table", path.display()));
    };
    let regex = Regex::new(&aircraft.r#match).map_err(|e| {
        format!(
            "'{}': invalid match regex '{}': {}",
            path.display(),
            aircraft.r#match,
            e
        )
    })?;
    let name = aircraft.name.unwrap_or_else(|| file_stem(path));

    let (converted, mut load_errors) = convert_mappings(raw.mappings);
    let mut seen = HashSet::new();
    let mut mappings = Vec::with_capacity(converted.len());
    for m in converted {
        if seen.insert(m.offset) {
            mappings.push(m);
        } else {
            load_errors.push(format!(
                "offset 0x{:04X}: mapped more than once in this layer; only the first mapping is used",
                m.offset
            ));
        }
    }

    Ok(AircraftLayer {
        name,
        file: path.to_path_buf(),
        regex,
        mappings,
        load_errors,
    })
}

/// Load every layer in `dir`, in file-name order: the `*.toml` files that
/// don't end in `.tests.toml`. A missing folder has no layers.
pub fn load_layers<P: AsRef<Path>>(dir: P) -> LayerSet {
    let dir = dir.as_ref();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LayerSet::default(),
        Err(e) => {
            return LayerSet {
                layers: Vec::new(),
                errors: vec![format!("cannot read '{}': {}", dir.display(), e)],
            };
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_layer_file_name(&file_name(p)))
        .collect();
    paths.sort_by_key(|p| file_name(p));

    let mut set = LayerSet::default();
    for path in paths {
        match load_layer(&path) {
            Ok(layer) => set.layers.push(layer),
            Err(e) => set.errors.push(e),
        }
    }
    set
}

/// The `.acf` path that layers are matched against: relative to the X-Plane
/// folder, with `/` separators, e.g. `Aircraft/B737-800X/b738.acf`.
/// `XPLMGetNthAircraftModel` gives paths with mixed separators, and Windows
/// paths ignore case, so the X-Plane folder prefix is compared that way. A
/// path outside the X-Plane folder is returned whole, with `/` separators.
pub fn relative_acf_path(system_path: &str, acf_path: &str) -> String {
    let acf = acf_path.replace('\\', "/");
    let mut prefix = system_path.replace('\\', "/");
    if prefix.is_empty() {
        return acf;
    }
    if !prefix.ends_with('/') {
        prefix.push('/');
    }
    match acf.get(..prefix.len()) {
        Some(head) if head.eq_ignore_ascii_case(&prefix) => acf[prefix.len()..].to_string(),
        _ => acf,
    }
}

/// The layer chosen for an aircraft.
#[derive(Debug)]
pub struct LayerMatch<'a> {
    /// The first layer, in file-name order, whose regex matches.
    pub layer: &'a AircraftLayer,
    /// Every later layer that also matches.
    pub also_matched: Vec<&'a AircraftLayer>,
}

/// Choose the layer for the aircraft at `acf_path` (as from
/// [`relative_acf_path`]). `layers` must be in file-name order, as
/// [`load_layers`] returns them.
pub fn select_layer<'a>(layers: &'a [AircraftLayer], acf_path: &str) -> Option<LayerMatch<'a>> {
    let mut matching = layers.iter().filter(|l| l.regex.is_match(acf_path));
    let layer = matching.next()?;
    Some(LayerMatch {
        layer,
        also_matched: matching.collect(),
    })
}

/// A layer mapping that wasn't used because something it names isn't found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    pub offset: u16,
    /// The first dataref or command that isn't found.
    pub missing: String,
}

/// The mappings to resolve after merging a layer into the defaults.
#[derive(Debug)]
pub struct Merged {
    pub mappings: Vec<DatarefMapping>,
    /// Layer mappings used, including layer-only offsets used although
    /// something they name is missing.
    pub from_layer: usize,
    /// Default mappings kept, including those kept because the layer
    /// mapping fell back.
    pub from_default: usize,
    /// Layer mappings replaced by the default because something they name
    /// isn't found, in layer order.
    pub fallbacks: Vec<Fallback>,
}

/// The first dataref of `mapping` that `dataref_found` rejects, or else the
/// first command that `command_found` rejects.
pub fn first_missing(
    mapping: &DatarefMapping,
    dataref_found: impl Fn(&str) -> bool,
    command_found: impl Fn(&str) -> bool,
) -> Option<String> {
    let datarefs = mapping
        .dataref_paths()
        .into_iter()
        .find(|n| !dataref_found(n));
    datarefs
        .or_else(|| {
            mapping
                .command_paths()
                .into_iter()
                .find(|n| !command_found(n))
        })
        .map(str::to_string)
}

/// Merge a layer into the default mappings, offset by offset.
///
/// A layer mapping replaces the default mapping(s) for its offset when
/// `missing` returns `None` for it, i.e. everything it names is found. If
/// something is missing and the default maps that offset, the default
/// stays; if the default doesn't map it, the layer mapping is used anyway.
/// Default mappings for offsets the layer doesn't map are kept in order; a
/// replaced default is replaced in place, and layer-only offsets come last.
pub fn merge(
    default: Vec<DatarefMapping>,
    layer: Option<&AircraftLayer>,
    missing: impl Fn(&DatarefMapping) -> Option<String>,
) -> Merged {
    let Some(layer) = layer else {
        return Merged {
            from_default: default.len(),
            mappings: default,
            from_layer: 0,
            fallbacks: Vec::new(),
        };
    };

    let default_offsets: HashSet<u16> = default.iter().map(|m| m.offset).collect();
    let mut replacing: HashMap<u16, &DatarefMapping> = HashMap::new();
    let mut layer_only = Vec::new();
    let mut fallbacks = Vec::new();
    for m in &layer.mappings {
        if !default_offsets.contains(&m.offset) {
            layer_only.push(m.clone());
        } else if let Some(name) = missing(m) {
            fallbacks.push(Fallback {
                offset: m.offset,
                missing: name,
            });
        } else {
            replacing.insert(m.offset, m);
        }
    }

    let mut mappings = Vec::with_capacity(default.len() + layer_only.len());
    let mut from_default = 0;
    let mut placed = HashSet::new();
    for m in default {
        match replacing.get(&m.offset) {
            Some(layer_mapping) => {
                // Every default mapping for the offset goes; the layer
                // mapping takes the place of the first.
                if placed.insert(m.offset) {
                    mappings.push((*layer_mapping).clone());
                }
            }
            None => {
                mappings.push(m);
                from_default += 1;
            }
        }
    }
    let from_layer = replacing.len() + layer_only.len();
    mappings.extend(layer_only);

    Merged {
        mappings,
        from_layer,
        from_default,
        fallbacks,
    }
}

/// Whether a file in the layers folder is a layer: `*.toml`, but not
/// `*.tests.toml`.
pub fn is_layer_file_name(name: &str) -> bool {
    name.ends_with(".toml") && !name.ends_with(TESTS_SUFFIX)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh, empty folder under the system temp folder.
    fn temp_dir() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "uipc_layers_{}_{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    const ZIBO: &str = r#"
[aircraft]
name  = "Zibo 737"
match = 'B737-800X/b738\.acf$'

[[mapping]]
offset      = 0x0D0C
fsuipc_type = "u16"
dataref     = "laminar/B738/toggle_switch/logo_light"

[[mapping]]
offset       = 0x3304
fsuipc_type  = "u32"
static_value = 1
"#;

    #[test]
    fn valid_layer() {
        let dir = temp_dir();
        let layer = load_layer(write(&dir, "zibo-737.toml", ZIBO)).unwrap();
        assert_eq!(layer.name, "Zibo 737");
        assert_eq!(layer.mappings.len(), 2);
        assert!(layer.load_errors.is_empty(), "{:?}", layer.load_errors);
        assert!(layer.regex.is_match("Aircraft/B737-800X/b738.acf"));
    }

    #[test]
    fn name_defaults_to_file_stem() {
        let dir = temp_dir();
        let path = write(
            &dir,
            "toliss-a320.toml",
            "[aircraft]\nmatch = '^Aircraft/ToLissA32'\n",
        );
        let layer = load_layer(path).unwrap();
        assert_eq!(layer.name, "toliss-a320");
        assert!(layer.mappings.is_empty());
    }

    #[test]
    fn invalid_regex_names_file_and_regex() {
        let dir = temp_dir();
        let path = write(&dir, "bad.toml", "[aircraft]\nmatch = 'ToLiss('\n");
        let err = load_layer(path).unwrap_err();
        assert!(
            err.contains("bad.toml") && err.contains("ToLiss("),
            "{}",
            err
        );
    }

    #[test]
    fn missing_aircraft_table() {
        let dir = temp_dir();
        let path = write(
            &dir,
            "no-table.toml",
            "[[mapping]]\noffset = 0x3304\nfsuipc_type = \"u32\"\nstatic_value = 1\n",
        );
        let err = load_layer(path).unwrap_err();
        assert!(
            err.contains("no-table.toml") && err.contains("[aircraft]"),
            "{}",
            err
        );
    }

    #[test]
    fn missing_match() {
        let dir = temp_dir();
        let path = write(&dir, "no-match.toml", "[aircraft]\nname = \"X\"\n");
        let err = load_layer(path).unwrap_err();
        assert!(
            err.contains("no-match.toml") && err.contains("match"),
            "{}",
            err
        );
    }

    #[test]
    fn unknown_aircraft_key() {
        let dir = temp_dir();
        let path = write(
            &dir,
            "typo.toml",
            "[aircraft]\nmatch = 'x'\nicao = \"B738\"\n",
        );
        let err = load_layer(path).unwrap_err();
        assert!(err.contains("typo.toml") && err.contains("icao"), "{}", err);
    }

    #[test]
    fn duplicate_offset_keeps_first() {
        let dir = temp_dir();
        let path = write(
            &dir,
            "dup.toml",
            r#"
[aircraft]
match = 'x'

[[mapping]]
offset       = 0x0D0C
fsuipc_type  = "u16"
static_value = 1

[[mapping]]
offset       = 0x0D0C
fsuipc_type  = "u16"
static_value = 2
"#,
        );
        let layer = load_layer(path).unwrap();
        assert_eq!(layer.mappings.len(), 1);
        assert!(matches!(
            layer.mappings[0].source,
            crate::MappingSource::Static { static_value } if static_value == 1.0
        ));
        assert_eq!(layer.load_errors.len(), 1);
        assert!(
            layer.load_errors[0].contains("0x0D0C"),
            "{:?}",
            layer.load_errors
        );
    }

    #[test]
    fn mapping_errors_are_kept_per_mapping() {
        let dir = temp_dir();
        let path = write(
            &dir,
            "partial.toml",
            "[aircraft]\nmatch = 'x'\n\n[[mapping]]\noffset = 0x3304\nfsuipc_type = \"u32\"\n",
        );
        let layer = load_layer(path).unwrap();
        assert!(layer.mappings.is_empty());
        assert_eq!(layer.load_errors.len(), 1);
        assert!(layer.load_errors[0].contains("0x3304"));
    }

    #[test]
    fn folder_skips_tests_files_and_sorts_by_name() {
        let dir = temp_dir();
        write(&dir, "b-second.toml", "[aircraft]\nmatch = 'b'\n");
        write(&dir, "a-first.toml", "[aircraft]\nmatch = 'a'\n");
        write(&dir, "a-first.tests.toml", "[[case]]\n");
        write(&dir, "notes.txt", "not a layer");
        let set = load_layers(&dir);
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        let names: Vec<&str> = set.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["a-first", "b-second"]);
    }

    #[test]
    fn folder_reports_bad_file_and_loads_the_rest() {
        let dir = temp_dir();
        write(&dir, "bad.toml", "[aircraft]\nmatch = 'ToLiss('\n");
        write(&dir, "good.toml", "[aircraft]\nmatch = 'x'\n");
        let set = load_layers(&dir);
        assert_eq!(set.layers.len(), 1);
        assert_eq!(set.errors.len(), 1);
        assert!(set.errors[0].contains("bad.toml"));
    }

    #[test]
    fn missing_folder_has_no_layers_and_no_errors() {
        let set = load_layers(temp_dir().join("aircraft"));
        assert!(set.layers.is_empty() && set.errors.is_empty());
    }

    #[test]
    fn relative_path_strips_x_plane_folder() {
        assert_eq!(
            relative_acf_path(
                r"C:\X-Plane 12\",
                r"C:\X-Plane 12/Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf"
            ),
            "Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf"
        );
    }

    #[test]
    fn relative_path_prefix_ignores_case_and_trailing_separator() {
        assert_eq!(
            relative_acf_path(
                r"c:\x-plane 12",
                r"C:\X-Plane 12\Aircraft\B737-800X\b738.acf"
            ),
            "Aircraft/B737-800X/b738.acf"
        );
    }

    #[test]
    fn relative_path_outside_x_plane_folder_is_whole() {
        assert_eq!(
            relative_acf_path(r"C:\X-Plane 12\", r"D:\Aircraft\Test/test.acf"),
            "D:/Aircraft/Test/test.acf"
        );
        assert_eq!(relative_acf_path("", r"C:\a.acf"), "C:/a.acf");
    }

    fn layers(specs: &[(&str, &str)]) -> Vec<AircraftLayer> {
        let dir = temp_dir();
        for (name, re) in specs {
            write(
                &dir,
                &format!("{}.toml", name),
                &format!("[aircraft]\nmatch = '{}'\n", re),
            );
        }
        let set = load_layers(&dir);
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        set.layers
    }

    #[test]
    fn select_first_matching_layer() {
        let layers = layers(&[
            ("toliss", "^Aircraft/ToLissA32"),
            ("zibo", r"B737-800X/b738\.acf$"),
        ]);
        let m = select_layer(&layers, "Aircraft/B737-800X/b738.acf").unwrap();
        assert_eq!(m.layer.name, "zibo");
        assert!(m.also_matched.is_empty());
    }

    #[test]
    fn select_none_when_nothing_matches() {
        let layers = layers(&[("zibo", r"B737-800X/b738\.acf$")]);
        assert!(
            select_layer(
                &layers,
                "Aircraft/Laminar Research/Boeing B737-800/b738.acf"
            )
            .is_none()
        );
        assert!(select_layer(&[], "Aircraft/x.acf").is_none());
    }

    #[test]
    fn select_reports_other_matches() {
        let layers = layers(&[
            ("a-toliss", "ToLiss"),
            ("b-toliss-a320", "ToLissA320"),
            ("c-zibo", "B737"),
        ]);
        let m = select_layer(&layers, "Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf").unwrap();
        assert_eq!(m.layer.name, "a-toliss");
        let others: Vec<&str> = m.also_matched.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(others, ["b-toliss-a320"]);
    }

    #[test]
    fn match_is_case_sensitive_unless_flagged() {
        let layers = layers(&[("plain", "toliss"), ("flagged", "(?i)toliss")]);
        let m = select_layer(&layers, "Aircraft/ToLissA320/a320.acf").unwrap();
        assert_eq!(m.layer.name, "flagged");
    }

    // ── merge ──

    use crate::{FsuipcType, MappingSource};

    fn simple(offset: u16, path: &str) -> DatarefMapping {
        DatarefMapping {
            offset,
            fsuipc_type: FsuipcType::U16,
            size: 2,
            source: MappingSource::Simple {
                dataref_path: path.to_string(),
                array_index: None,
                scale: 1.0,
                offset_add: 0.0,
            },
            writable: false,
        }
    }

    fn static_mapping(offset: u16, value: f64) -> DatarefMapping {
        DatarefMapping {
            offset,
            fsuipc_type: FsuipcType::U16,
            size: 2,
            source: MappingSource::Static {
                static_value: value,
            },
            writable: false,
        }
    }

    fn layer_of(mappings: Vec<DatarefMapping>) -> AircraftLayer {
        AircraftLayer {
            name: "test".to_string(),
            file: PathBuf::from("test.toml"),
            regex: Regex::new("x").unwrap(),
            mappings,
            load_errors: Vec::new(),
        }
    }

    /// Anything under `missing/` isn't found.
    fn missing(m: &DatarefMapping) -> Option<String> {
        let found = |name: &str| !name.starts_with("missing/");
        first_missing(m, found, found)
    }

    fn source_path(m: &DatarefMapping) -> &str {
        match &m.source {
            MappingSource::Simple { dataref_path, .. } => dataref_path,
            other => panic!("not a simple mapping: {:?}", other),
        }
    }

    fn offsets(merged: &Merged) -> Vec<u16> {
        merged.mappings.iter().map(|m| m.offset).collect()
    }

    #[test]
    fn layer_mapping_replaces_default() {
        let layer = layer_of(vec![simple(2, "laminar/b")]);
        let merged = merge(
            vec![simple(1, "sim/a"), simple(2, "sim/b")],
            Some(&layer),
            missing,
        );
        assert_eq!(offsets(&merged), [1, 2]);
        assert_eq!(source_path(&merged.mappings[1]), "laminar/b");
        assert_eq!((merged.from_layer, merged.from_default), (1, 1));
        assert!(merged.fallbacks.is_empty());
    }

    #[test]
    fn missing_dataref_falls_back() {
        let layer = layer_of(vec![simple(2, "missing/b")]);
        let merged = merge(
            vec![simple(1, "sim/a"), simple(2, "sim/b")],
            Some(&layer),
            missing,
        );
        assert_eq!(source_path(&merged.mappings[1]), "sim/b");
        assert_eq!((merged.from_layer, merged.from_default), (0, 2));
        assert_eq!(
            merged.fallbacks,
            [Fallback {
                offset: 2,
                missing: "missing/b".to_string()
            }]
        );
    }

    #[test]
    fn missing_command_falls_back() {
        let dir = temp_dir();
        let layer = load_layer(write(
            &dir,
            "cmd.toml",
            r#"
[aircraft]
match = 'x'

[[mapping]]
offset         = 0x0002
fsuipc_type    = "u16"
datarefs       = { A = "sim/a" }
expr           = "$A"
writable       = true
write_commands = { "missing/cmd" = "$value" }
"#,
        ))
        .unwrap();
        let merged = merge(vec![simple(2, "sim/b")], Some(&layer), missing);
        assert_eq!(source_path(&merged.mappings[0]), "sim/b");
        assert_eq!(merged.fallbacks[0].missing, "missing/cmd");
    }

    #[test]
    fn layer_only_offset_is_used_even_when_missing() {
        let layer = layer_of(vec![simple(9, "missing/z")]);
        let merged = merge(vec![simple(1, "sim/a")], Some(&layer), missing);
        assert_eq!(offsets(&merged), [1, 9]);
        assert_eq!((merged.from_layer, merged.from_default), (1, 1));
        assert!(merged.fallbacks.is_empty());
    }

    #[test]
    fn default_order_is_kept() {
        let layer = layer_of(vec![simple(2, "laminar/b")]);
        let merged = merge(
            vec![simple(3, "sim/c"), simple(2, "sim/b"), simple(1, "sim/a")],
            Some(&layer),
            missing,
        );
        assert_eq!(offsets(&merged), [3, 2, 1]);
    }

    #[test]
    fn every_default_for_the_offset_is_replaced() {
        let layer = layer_of(vec![simple(2, "laminar/b")]);
        let merged = merge(
            vec![simple(2, "sim/b1"), simple(1, "sim/a"), simple(2, "sim/b2")],
            Some(&layer),
            missing,
        );
        assert_eq!(offsets(&merged), [2, 1]);
        assert_eq!(source_path(&merged.mappings[0]), "laminar/b");
    }

    #[test]
    fn static_layer_mapping_is_always_available() {
        let layer = layer_of(vec![static_mapping(2, 5.0)]);
        // Nothing at all is found, but a static mapping names nothing.
        let merged = merge(vec![simple(2, "sim/b")], Some(&layer), |m| {
            first_missing(m, |_| false, |_| false)
        });
        assert!(matches!(
            merged.mappings[0].source,
            MappingSource::Static { static_value } if static_value == 5.0
        ));
    }

    #[test]
    fn no_layer_keeps_defaults() {
        let merged = merge(vec![simple(1, "sim/a"), simple(2, "sim/b")], None, missing);
        assert_eq!(offsets(&merged), [1, 2]);
        assert_eq!((merged.from_layer, merged.from_default), (0, 2));
    }

    #[test]
    fn dataref_paths_drop_indexes_and_repeats() {
        let dir = temp_dir();
        let layer = load_layer(write(
            &dir,
            "idx.toml",
            r#"
[aircraft]
match = 'x'

[[mapping]]
offset      = 0x0002
fsuipc_type = "u16"
datarefs    = { A = "sim/bat[0]", B = "sim/bat[1]", C = "sim/a" }
expr        = "$A $B + $C +"
"#,
        ))
        .unwrap();
        assert_eq!(layer.mappings[0].dataref_paths(), ["sim/a", "sim/bat"]);
        assert!(layer.mappings[0].command_paths().is_empty());
        assert!(static_mapping(1, 0.0).dataref_paths().is_empty());
    }

    #[test]
    fn first_missing_checks_datarefs_before_commands() {
        let dir = temp_dir();
        let layer = load_layer(write(
            &dir,
            "both.toml",
            r#"
[aircraft]
match = 'x'

[[mapping]]
offset         = 0x0002
fsuipc_type    = "u16"
datarefs       = { A = "missing/a" }
expr           = "$A"
writable       = true
write_commands = { "missing/cmd" = "$value" }
"#,
        ))
        .unwrap();
        assert_eq!(missing(&layer.mappings[0]).as_deref(), Some("missing/a"));
        assert_eq!(first_missing(&layer.mappings[0], |_| true, |_| true), None);
        // Each kind is checked with its own lookup.
        assert_eq!(
            first_missing(&layer.mappings[0], |_| true, |_| false).as_deref(),
            Some("missing/cmd")
        );
    }
}
