use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use dircpy::CopyBuilder;

type DynError = Box<dyn std::error::Error>;

fn main() {
    if let Err(e) = try_main() {
        eprintln!("{}", e);
        std::process::exit(-1);
    }
}

fn try_main() -> Result<(), DynError> {
    let task = env::args().nth(1);
    match task.as_deref() {
        Some("dist") => dist()?,
        Some("deploy") => deploy()?,
        Some("mappings") => mappings()?,
        _ => print_help(),
    }
    Ok(())
}

fn print_help() {
    eprintln!(
        "Tasks:

dist            builds application and copies assets to dist/ for packaging
deploy          builds and deploys to X-Plane plugins directory
mappings        deploys mappings and aircraft layers from source to X-Plane plugin directory
"
    )
}

fn deploy() -> Result<(), DynError> {
    dist()?;

    let dist_dir = dist_dir();
    let dest_dir = PathBuf::from(r"C:\X-Plane 12\Resources\plugins\xplane-uipc");
    CopyBuilder::new(&dist_dir, &dest_dir)
        .overwrite(true)
        .with_progress(|all, done| {
            println!("copied {done}/{all}");
        })
        .run()
        .unwrap();

    Ok(())
}

fn mappings() -> Result<(), DynError> {
    let dest_dir = PathBuf::from(r"C:\X-Plane 12\Resources\plugins\xplane-uipc");
    let src_mappings = project_root().join("xplane_uipc").join("mappings.toml");
    fs::copy(&src_mappings, dest_dir.join("mappings.toml"))?;
    copy_aircraft_layers(&dest_dir.join("aircraft"))?;
    Ok(())
}

/// Copy the aircraft layer files to `dest`, leaving out their test cases.
fn copy_aircraft_layers(dest: &Path) -> Result<(), DynError> {
    fs::create_dir_all(dest)?;
    let src_dir = project_root().join("xplane_uipc").join("aircraft");
    for entry in fs::read_dir(&src_dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_file() && name.ends_with(".toml") && !name.ends_with(".tests.toml") {
            eprintln!("copying {} to {}", path.display(), dest.display());
            fs::copy(&path, dest.join(name))?;
        }
    }
    Ok(())
}

fn dist() -> Result<(), DynError> {
    let _ = fs::remove_dir_all(dist_dir());
    fs::create_dir_all(dist_dir())?;

    dist_binary()?;
    // dist_manpage()?;

    Ok(())
}

fn dist_binary() -> Result<(), DynError> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(cargo)
        .current_dir(project_root())
        .args(["build", "--release"])
        .status()?;

    if !status.success() {
        Err("cargo build failed")?;
    }

    eprintln!("cargo build succeeded");

    let src = project_root()
        .join("target")
        .join("release")
        .join("xplane_uipc.dll");
    let dll_dir = dist_dir().join("win_x64");
    fs::create_dir_all(&dll_dir)?;
    eprintln!("copying {} to {}", src.display(), dll_dir.display());
    fs::copy(&src, dll_dir.join("xplane-uipc.xpl"))?;

    let src_expr_calculator = project_root()
        .join("target")
        .join("release")
        .join("expr-calculator.exe");

    fs::copy(&src_expr_calculator, dist_dir().join("expr-calculator.exe"))?;
    let src_license = project_root().join("LICENSE.md");
    fs::copy(&src_license, dist_dir().join("LICENSE.md"))?;
    let src_readme = project_root().join("README.md");
    fs::copy(&src_readme, dist_dir().join("README.md"))?;
    let src_mappings = project_root().join("xplane_uipc").join("mappings.toml");
    fs::copy(&src_mappings, dist_dir().join("mappings.toml"))?;
    copy_aircraft_layers(&dist_dir().join("aircraft"))?;
    let src_config = project_root().join("xplane_uipc").join("config.toml");
    fs::copy(&src_config, dist_dir().join("config.toml"))?;
    let expr_readme = project_root().join("uipc-expr").join("README-EXPR.md");
    fs::copy(&expr_readme, dist_dir().join("README-EXPR.md"))?;
    let lua_datetime_helper = project_root()
        .join("lua")
        .join("Xplane_Uipc_Helper_Set_Date_Datarefs.lua");
    fs::copy(
        &lua_datetime_helper,
        dist_dir().join("Xplane_Uipc_Helper_Set_Date_Datarefs.lua"),
    )?;
    Ok(())
}

fn project_root() -> PathBuf {
    Path::new(&env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(1)
        .unwrap()
        .to_path_buf()
}

fn dist_dir() -> PathBuf {
    project_root().join("dist").join("xplane-uipc")
}
