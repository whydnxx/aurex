//! Puts what setup installs where the program can include it. `release.ps1` says where that is; any
//! other build gets empty files and a setup that says so.

use std::{collections::BTreeMap, env, fs, path::Path, process::Command};

fn main() {
    println!("cargo::rerun-if-env-changed=AUREX_PAYLOAD");
    let out = env::var("OUT_DIR").unwrap();
    let payload = env::var("AUREX_PAYLOAD").ok();
    for name in ["aurex.exe", "uninstall.exe"] {
        let to = Path::new(&out).join(name);
        match &payload {
            Some(p) => {
                let from = Path::new(p).join(name);
                println!("cargo::rerun-if-changed={}", from.display());
                fs::copy(&from, to).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
            }
            None => fs::write(to, []).unwrap(),
        }
    }
    let text = if payload.is_some() { licenses() } else { String::new() };
    fs::write(Path::new(&out).join("third-party.txt"), text).unwrap();
    println!("cargo::rerun-if-changed=../../assets");
    println!("cargo::rerun-if-changed=../../Cargo.lock");
    #[cfg(windows)]
    {
        println!("cargo::rerun-if-changed=windows");
        embed_resource::compile("windows/setup.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}

/// The licenses of everything built into Aurex, each text once.
fn licenses() -> String {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let out = Command::new(env::var("CARGO").unwrap())
        .args(["metadata", "--format-version", "1", "--offline", "--locked", "--filter-platform", &env::var("TARGET").unwrap()])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in meta["packages"].as_array().unwrap() {
        // Our own crates have no source.
        if p["source"].is_null() {
            continue;
        }
        let s = |k: &str| p[k].as_str().unwrap_or_default();
        let who = format!("{} {} ({}) {}", s("name"), s("version"), s("license"), s("repository"));
        let dir = Path::new(s("manifest_path")).parent().unwrap();
        let mut found = false;
        for f in fs::read_dir(dir).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_uppercase();
            if ["LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"].iter().any(|k| name.starts_with(k))
                && let Ok(t) = fs::read_to_string(f.path())
            {
                texts.entry(t.replace("\r\n", "\n").trim().to_owned()).or_default().push(who.clone());
                found = true;
            }
        }
        if !found {
            texts.entry("Its package has no separate license text.".into()).or_default().push(who);
        }
    }
    let mut all = String::from("Aurex contains the work of others, under these licenses.\n");
    for (what, folder) in [("Fonts", "assets/fonts"), ("Icons", "assets/licenses")] {
        for f in fs::read_dir(root.join(folder)).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "txt")) {
            texts.entry(fs::read_to_string(f.path()).unwrap()).or_default().push(format!("{what}: {}", f.path().file_stem().unwrap().to_string_lossy()));
        }
    }
    for (text, who) in texts {
        all += &format!("\n{}\n{}\n\n{text}\n", "=".repeat(80), who.join("\n"));
    }
    all.replace('\n', "\r\n")
}
