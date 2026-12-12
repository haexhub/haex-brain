//! Lists every `schema/*.sql` file so that the migration runner embeds them without a hand-kept
//! list. Which of them are numbered shared migrations is decided at run time by
//! `migrate::select_numbered`, which the tests cover.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=schema");

    let manifest =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets the manifest dir"));
    let mut names: Vec<String> = fs::read_dir(manifest.join("schema"))
        .expect("schema directory is readable")
        .map(|entry| entry.expect("schema entry is readable").file_name())
        .filter_map(|name| name.into_string().ok())
        .filter(|name| name.ends_with(".sql"))
        .collect();
    names.sort();

    let mut generated = String::from("pub const SCHEMA_FILES: &[(&str, &str)] = &[\n");
    for name in &names {
        generated.push_str(&format!(
            "    ({name:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/schema/{name}\"))),\n"
        ));
    }
    generated.push_str("];\n");

    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets the out dir"));
    fs::write(out.join("schema_files.rs"), generated).expect("generated list is writable");
}
