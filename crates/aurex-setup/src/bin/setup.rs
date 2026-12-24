//! Installs or updates Aurex. `--quiet` does it without questions.
#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    use aurex_setup::{Files, VERSION, ask, folder, install, tell};

    let files = Files {
        program: include_bytes!(concat!(env!("OUT_DIR"), "/aurex.exe")),
        uninstall: include_bytes!(concat!(env!("OUT_DIR"), "/uninstall.exe")),
        license: include_bytes!("../../../../LICENSE"),
        others: include_bytes!(concat!(env!("OUT_DIR"), "/third-party.txt")),
    };
    let quiet = std::env::args().any(|a| a == "--quiet");
    let fail = |text: &str| -> ! {
        if !quiet {
            tell("Aurex could not be installed", text);
        }
        std::process::exit(1)
    };
    if files.program.is_empty() {
        fail("This setup was built without Aurex inside. Build it with release.ps1.");
    }
    let dir = folder().unwrap_or_else(|e| fail(&format!("{e:#}")));
    let mut open = false;
    if !quiet {
        let (title, button) = if dir.join("aurex.exe").exists() {
            (format!("Update Aurex to {VERSION}"), "Update")
        } else {
            (format!("Install Aurex {VERSION}"), "Install")
        };
        let text = format!("Aurex goes into {} and the Start menu, only for you. It needs no administrator permission.\n\nAurex is free software under the GNU General Public License, version 3.", dir.display());
        match ask(&title, &text, button, "Open Aurex afterwards", true) {
            Some(o) => open = o,
            None => return,
        }
    }
    match install(&files) {
        Ok(program) if open => {
            if let Err(e) = std::process::Command::new(program).spawn() {
                tell("Aurex is installed", &format!("It did not open, though: {e}"));
            }
        }
        Ok(_) if !quiet => tell("Aurex is installed", "You can find it in the Start menu."),
        Ok(_) => {}
        Err(e) => fail(&format!("{e:#}")),
    }
}

#[cfg(not(windows))]
fn main() {}
