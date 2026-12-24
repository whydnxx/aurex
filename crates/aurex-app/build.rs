//! Lists every svg for `assets.rs` and gives the Windows program its icon.

use std::{env, fmt::Write, fs, path::Path};

fn main() {
    let assets = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets");
    let mut files = vec![];
    for dir in ["icons", "logos", "devices"] {
        let dir_path = assets.join(dir);
        println!("cargo::rerun-if-changed={}", dir_path.display());
        for f in fs::read_dir(&dir_path).unwrap() {
            let f = f.unwrap();
            files.push((format!("{dir}/{}", f.file_name().to_string_lossy()), f.path()));
        }
    }
    files.sort();
    let mut out = String::from("static SVGS: &[(&str, &[u8])] = &[\n");
    for (name, path) in files {
        writeln!(out, "    ({name:?}, include_bytes!({:?})),", path.canonicalize().unwrap()).unwrap();
    }
    out.push_str("];\n");
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("svgs.rs"), out).unwrap();

    #[cfg(windows)]
    {
        println!("cargo::rerun-if-changed=windows/aurex.rc");
        println!("cargo::rerun-if-changed=windows/aurex.ico");
        embed_resource::compile("windows/aurex.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
