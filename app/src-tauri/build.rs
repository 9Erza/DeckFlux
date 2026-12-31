use std::{env, fs, path::Path};

/// Embeds every locale file for the tray menu, so a new language needs no code.
fn locales() {
    let folder = Path::new("../src/locales").canonicalize().expect("no locales folder");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut table = String::from("&[\n");
    for entry in fs::read_dir(&folder).expect("cannot read the locales") {
        let path = entry.expect("cannot read the locales").path();
        let code = path.file_stem().and_then(|s| s.to_str()).expect("odd locale file name");
        table += &format!("    ({code:?}, include_str!({:?})),\n", path.display().to_string());
    }
    table += "]\n";
    let out = env::var("OUT_DIR").expect("no OUT_DIR");
    fs::write(Path::new(&out).join("locales.rs"), table).expect("cannot write the locales");
}

fn main() {
    locales();
    tauri_build::build();
}
