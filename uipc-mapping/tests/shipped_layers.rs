//! Checks on the mapping files shipped in `xplane_uipc/`: they load cleanly,
//! and the aircraft layers match the aircraft they're for.

use std::path::{Path, PathBuf};

use uipc_mapping::{load_layer, load_layers, load_mappings, select_layer};

fn xplane_uipc_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../xplane_uipc")
}

#[test]
fn shipped_default_mappings_load_cleanly() {
    let config = load_mappings(xplane_uipc_dir().join("mappings.toml")).unwrap();
    assert!(config.load_errors.is_empty(), "{:?}", config.load_errors);
}

#[test]
fn shipped_layers_load_cleanly() {
    let set = load_layers(xplane_uipc_dir().join("aircraft"));
    assert!(set.errors.is_empty(), "{:?}", set.errors);
    assert!(!set.layers.is_empty());
    for layer in &set.layers {
        assert!(
            layer.load_errors.is_empty(),
            "{}: {:?}",
            layer.file.display(),
            layer.load_errors
        );
    }
}

#[test]
fn default_mappings_name_no_zibo_datarefs_or_commands() {
    let config = load_mappings(xplane_uipc_dir().join("mappings.toml")).unwrap();
    for m in &config.mappings {
        for name in m.dataref_paths().into_iter().chain(m.command_paths()) {
            assert!(
                !name.starts_with("laminar/B738/") && !name.starts_with("737u/"),
                "offset 0x{:04X} names Zibo '{}'",
                m.offset,
                name
            );
        }
    }
}

#[test]
fn zibo_layer_matches_the_zibo_only() {
    let layer = load_layer(xplane_uipc_dir().join("aircraft/zibo-737.toml")).unwrap();
    assert_eq!(layer.name, "Zibo 737");
    for path in [
        "Aircraft/B737-800X/b738.acf",
        "Aircraft/B737-800X_4_00/b738.acf",
        "Aircraft/b737-800x/b738.acf",
    ] {
        assert!(layer.regex.is_match(path), "should match {}", path);
    }
    for path in [
        "Aircraft/Laminar Research/Boeing B737-800/b738.acf",
        "Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf",
        "Aircraft/B737-800X/b738_4k.acf",
    ] {
        assert!(!layer.regex.is_match(path), "should not match {}", path);
    }
}

#[test]
fn zibo_layer_is_chosen_for_the_zibo() {
    let set = load_layers(xplane_uipc_dir().join("aircraft"));
    let m = select_layer(&set.layers, "Aircraft/B737-800X/b738.acf").unwrap();
    assert_eq!(m.layer.name, "Zibo 737");
    assert!(m.also_matched.is_empty());
    assert!(
        select_layer(
            &set.layers,
            "Aircraft/Laminar Research/Cessna 172 SP/Cessna_172SP.acf"
        )
        .is_none()
    );
}

/// The example layer in the README's "Aircraft layers" section loads and
/// matches the path its comment implies.
#[test]
fn readme_example_layer_loads() {
    let readme = std::fs::read_to_string(xplane_uipc_dir().join("../README.md")).unwrap();
    let readme = readme.replace("\r\n", "\n");
    let example = readme
        .split("```toml\n")
        .skip(1)
        .filter_map(|block| block.split("```").next())
        .find(|block| block.contains("[aircraft]"))
        .expect("README has a toml block with an [aircraft] table");
    let path = std::env::temp_dir().join(format!("readme_layer_{}.toml", std::process::id()));
    std::fs::write(&path, example).unwrap();
    let layer = load_layer(&path);
    let _ = std::fs::remove_file(&path);
    let layer = layer.unwrap();
    assert!(layer.load_errors.is_empty(), "{:?}", layer.load_errors);
    assert_eq!(layer.name, "My Aircraft");
    assert_eq!(layer.mappings.len(), 1);
    assert!(layer.regex.is_match("Aircraft/My Aircraft/my_plane.acf"));
    assert!(
        !layer
            .regex
            .is_match("Aircraft/My Aircraft/my_plane_old.acf")
    );
}

#[test]
fn citation_x_layer_is_chosen_for_the_citation_x() {
    let set = load_layers(xplane_uipc_dir().join("aircraft"));
    let m = select_layer(
        &set.layers,
        "Aircraft/Laminar Research/Cessna Citation X/Cessna_CitationX.acf",
    )
    .unwrap();
    assert_eq!(m.layer.name, "Cessna Citation X");
    assert!(m.also_matched.is_empty());
    assert!(
        select_layer(&set.layers, "Aircraft/B737-800X/b738.acf")
            .is_some_and(|m| m.layer.name == "Zibo 737")
    );
}

#[test]
fn toliss_a20n_layer_is_chosen_for_the_toliss_a20n() {
    let set = load_layers(xplane_uipc_dir().join("aircraft"));
    let m = select_layer(&set.layers, "Aircraft/ToLissA320_V1p3p3/a320_StdDef.acf").unwrap();
    assert_eq!(m.layer.name, "Airbus A320N");
    assert!(m.also_matched.is_empty());
    assert!(
        select_layer(
            &set.layers,
            "Aircraft/Laminar Research/Cessna 172 SP/Cessna_172SP.acf"
        )
        .is_none()
    );
}

#[test]
fn default_mappings_name_no_citation_x_datarefs_or_commands() {
    let config = load_mappings(xplane_uipc_dir().join("mappings.toml")).unwrap();
    for m in &config.mappings {
        for name in m.dataref_paths().into_iter().chain(m.command_paths()) {
            assert!(
                !name.starts_with("laminar/CitX/"),
                "offset 0x{:04X} names Citation X '{}'",
                m.offset,
                name
            );
        }
    }
}

/// mappings.toml stays generic: aircraft-specific names, datarefs and
/// values belong in aircraft layers, including in comments and formulas.
#[test]
fn default_mappings_mention_no_specific_aircraft() {
    let text = std::fs::read_to_string(xplane_uipc_dir().join("mappings.toml")).unwrap();
    let lower = text.to_lowercase();
    for word in ["zibo", "b738", "737u", "citx", "qantas", "vh-vyd"] {
        let lines: Vec<usize> = lower
            .lines()
            .enumerate()
            .filter(|(_, l)| l.contains(word))
            .map(|(i, _)| i + 1)
            .collect();
        assert!(
            lines.is_empty(),
            "mappings.toml mentions '{}' on lines {:?}",
            word,
            lines
        );
    }
}

/// Each shipped layer sets the aircraft title.
#[test]
fn shipped_layers_set_the_aircraft_title() {
    let set = load_layers(xplane_uipc_dir().join("aircraft"));
    for layer in &set.layers {
        assert!(
            layer.mappings.iter().any(|m| m.offset == 0x3D00),
            "{} doesn't set the title (0x3D00)",
            layer.file.display()
        );
    }
}
