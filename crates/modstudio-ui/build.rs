use std::path::PathBuf;
use std::{env, fs, io};

fn main() -> io::Result<()> {

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../modstudio-ui/src/themes");

    println!("cargo:rerun-if-changed={}", dir.display());

    let mut paths = Vec::new();

    for entry in fs::read_dir(dir)? {

        let path = entry?.path();

        if path.is_file() && path.extension().is_some_and(|ext| ext == "rs") {

            paths.push(path);
        }
    }

    paths.sort();

    let mut source = String::new();

    for (i, path) in paths.iter().enumerate() {

        source.push_str(&format!("#[path = {path:?}] mod theme_{i};\r\n"));
    }

    source.push_str("const DEFINITIONS: &[fn() -> modstudio_ui_kit::theme::ThemeDefinition] = &[\r\n");

    for i in 0..paths.len() {

        source.push_str(&format!("    theme_{i}::definition,\r\n"));
    }

    source.push_str("];\r\n");

    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("themes.rs");

    if fs::read_to_string(&output).is_ok_and(|previous| previous == source) {

        return Ok(());
    }

    fs::write(output, source)
}
