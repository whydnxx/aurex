//! Removes Aurex. `--quiet` does it without questions and keeps the settings.
#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    use aurex_setup::{ask, tell, uninstall};

    let quiet = std::env::args().any(|a| a == "--quiet");
    let settings = match quiet {
        true => false,
        false => match ask("Uninstall Aurex?", "Your lights go back to what the devices do on their own.", "Uninstall", "Also delete my profiles, device packs and settings", false) {
            Some(s) => s,
            None => return,
        },
    };
    match uninstall(settings) {
        Ok(()) if !quiet => tell("Aurex is uninstalled", if settings { "Your settings are deleted too." } else { "Your settings are still there if you install it again." }),
        Ok(()) => {}
        Err(e) => {
            if !quiet {
                tell("Aurex could not be uninstalled", &format!("{e:#}"));
            }
            std::process::exit(1)
        }
    }
}

#[cfg(not(windows))]
fn main() {}
