//! What setup and uninstall share: where Aurex goes and how Windows knows about it.
#![cfg(windows)]

use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile},
            Registry::{
                HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
            },
            Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent},
        },
        UI::{
            Controls::{
                TASKDIALOG_BUTTON, TASKDIALOG_FLAGS, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TDCBF_CANCEL_BUTTON, TDCBF_CLOSE_BUTTON,
                TDF_SIZE_TO_CONTENT, TDF_VERIFICATION_FLAG_CHECKED, TaskDialogIndirect,
            },
            Shell::{FOLDERID_Programs, FOLDERID_RoamingAppData, FOLDERID_UserProgramFiles, IShellLinkW, KF_FLAG_CREATE, SHGetKnownFolderPath, ShellLink},
        },
    },
    core::{BOOL, GUID, HSTRING, Interface, PCWSTR, w},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROGRAM: &str = "aurex.exe";
const UNINSTALL: &str = "uninstall.exe";
const LICENSE: &str = "LICENSE.txt";
const OTHERS: &str = "third-party.txt";
/// What the first setup called it.
const OLD: &str = "licenses.txt";
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Aurex";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn known(id: &GUID) -> Result<PathBuf> {
    // SAFETY: the returned text is copied before it is freed.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_CREATE, None)?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(s?.into())
    }
}

/// Where Aurex goes: a folder of the user's own, so no permission is needed.
pub fn folder() -> Result<PathBuf> {
    Ok(known(&FOLDERID_UserProgramFiles)?.join("Aurex"))
}

fn shortcut() -> Result<PathBuf> {
    Ok(known(&FOLDERID_Programs)?.join("Aurex.lnk"))
}

pub struct Files<'a> {
    pub program: &'a [u8],
    pub uninstall: &'a [u8],
    pub license: &'a [u8],
    pub others: &'a [u8],
}

/// Asks a running Aurex to quit. It saves first.
fn ask_to_quit() {
    // The same name as in `OnePerUser` of the app.
    let whose = std::env::var("AUREX_CONFIG_DIR").unwrap_or_default().replace(['\\', '/'], "|");
    // SAFETY: the handle is closed right after use.
    unsafe {
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(format!("Local\\AurexQuit{whose}"))) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
    }
}

/// Windows refuses to change a program that is running, so try until it has quit.
fn once_closed(mut f: impl FnMut() -> io::Result<()>) -> Result<()> {
    ask_to_quit();
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match f() {
            Ok(()) => return Ok(()),
            // Denied or in use, both of which a running program causes.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => {
                if Instant::now() > until {
                    bail!("Aurex is still open. Choose Quit from its icon next to the clock, then try again.");
                }
            }
            Err(e) => return Err(e.into()),
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Writes next to the old file first, so a full disk can't leave half a program.
fn put(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let (new, to) = (dir.join(format!("{name}.new")), dir.join(name));
    let done = fs::write(&new, data).map_err(Into::into).and_then(|()| once_closed(|| fs::rename(&new, &to)));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done.with_context(|| format!("{} could not be written", to.display()))
}

pub fn install(f: &Files) -> Result<PathBuf> {
    let dir = folder()?;
    fs::create_dir_all(&dir).with_context(|| format!("{} could not be made", dir.display()))?;
    put(&dir, PROGRAM, f.program)?;
    put(&dir, UNINSTALL, f.uninstall)?;
    put(&dir, LICENSE, f.license)?;
    put(&dir, OTHERS, f.others)?;
    let _ = fs::remove_file(dir.join(OLD));
    let program = dir.join(PROGRAM);
    link(&program, &shortcut()?).context("the Start menu shortcut could not be made")?;
    let remove = format!("\"{}\"", dir.join(UNINSTALL).display());
    let kb = (f.program.len() + f.uninstall.len() + f.license.len() + f.others.len()) / 1024;
    for (name, value) in [
        ("DisplayName", "Aurex".into()),
        ("DisplayVersion", VERSION.into()),
        ("Publisher", "WYCA".into()),
        ("DisplayIcon", program.display().to_string()),
        ("InstallLocation", dir.display().to_string()),
        ("UninstallString", remove.clone()),
        ("QuietUninstallString", format!("{remove} --quiet")),
    ] {
        set(name, REG_SZ.0, &wide_bytes(&value))?;
    }
    for (name, value) in [("EstimatedSize", kb as u32), ("NoModify", 1), ("NoRepair", 1)] {
        set(name, REG_DWORD.0, &value.to_le_bytes())?;
    }
    Ok(program)
}

fn wide_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn set(name: &str, kind: u32, data: &[u8]) -> Result<()> {
    // SAFETY: the size given is that of the data.
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(ENTRY), &HSTRING::from(name), kind, Some(data.as_ptr().cast()), data.len() as u32)
    };
    r.ok().context("Windows did not add Aurex to the list of apps")
}

fn link(program: &Path, at: &Path) -> Result<()> {
    // SAFETY: plain COM calls on this thread, with strings that outlive them.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(program))?;
        l.SetDescription(w!("RGB lighting for every brand"))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)?;
    }
    Ok(())
}

/// Removes what `install` made. Settings stay unless `settings` is set.
pub fn uninstall(settings: bool) -> Result<()> {
    let dir = folder()?;
    let gone = |p: &Path| match fs::remove_file(p) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    once_closed(|| gone(&dir.join(PROGRAM)))?;
    for f in [LICENSE, OTHERS, OLD] {
        gone(&dir.join(f))?;
    }
    gone(&shortcut()?)?;
    if starts_from(&dir) {
        // SAFETY: names one value and touches no memory of ours.
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("Aurex")) };
    }
    if settings {
        let s = known(&FOLDERID_RoamingAppData)?.join("Aurex");
        if s.exists() {
            fs::remove_dir_all(s).context("your settings could not be deleted")?;
        }
    }
    // A running program can't be deleted, but it can be moved, and Windows empties this folder.
    let own = dir.join(UNINSTALL);
    let temp = std::env::temp_dir().join(format!("aurex-uninstall-{}.exe", std::process::id()));
    if own.exists() && fs::rename(&own, &temp).is_err() {
        gone(&own)?;
    }
    // Only when empty: anything else in there isn't ours.
    let _ = fs::remove_dir(&dir);
    // SAFETY: names one key and touches no memory of ours.
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(ENTRY)) };
    r.ok().context("Windows did not take Aurex off the list of apps")
}

/// Whether "Start when I sign in" starts the copy in this folder, and not another one.
fn starts_from(dir: &Path) -> bool {
    let mut b = [0u16; 1024];
    let mut size = size_of_val(&b) as u32;
    // SAFETY: the size given is that of the buffer.
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("Aurex"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut size))
    };
    let s = String::from_utf16_lossy(&b[..(size as usize / 2).min(b.len())]);
    r == ERROR_SUCCESS && s.to_lowercase().starts_with(&format!("\"{}\\", dir.display()).to_lowercase())
}

/// A question with one button that does it, Cancel, and a check box. `None` if cancelled.
pub fn ask(title: &str, text: &str, button: &str, check: &str, checked: bool) -> Option<bool> {
    let [title, text, button, check] = [title, text, button, check].map(HSTRING::from);
    let buttons = [TASKDIALOG_BUTTON { nButtonID: 100, pszButtonText: PCWSTR(button.as_ptr()) }];
    let c = TASKDIALOGCONFIG {
        cButtons: 1,
        pButtons: buttons.as_ptr(),
        pszVerificationText: PCWSTR(check.as_ptr()),
        dwFlags: TDF_SIZE_TO_CONTENT | if checked { TDF_VERIFICATION_FLAG_CHECKED } else { TASKDIALOG_FLAGS(0) },
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        ..config(&title, &text)
    };
    let (mut pressed, mut ticked) = (0, BOOL(0));
    // SAFETY: every string and the button list outlive the call.
    let r = unsafe { TaskDialogIndirect(&c, Some(&mut pressed), None, Some(&mut ticked)) };
    (r.is_ok() && pressed == 100).then_some(ticked.as_bool())
}

pub fn tell(title: &str, text: &str) {
    let [title, text] = [title, text].map(HSTRING::from);
    let c = TASKDIALOGCONFIG { dwCommonButtons: TDCBF_CLOSE_BUTTON, dwFlags: TDF_SIZE_TO_CONTENT, ..config(&title, &text) };
    // SAFETY: both strings outlive the call.
    let _ = unsafe { TaskDialogIndirect(&c, None, None, None) };
}

fn config(title: &HSTRING, text: &HSTRING) -> TASKDIALOGCONFIG {
    // SAFETY: asks for this program itself, whose icon has number 1.
    let me = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.unwrap_or_default();
    TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hInstance: me.into(),
        pszWindowTitle: w!("Aurex"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: PCWSTR(1 as _) },
        pszMainInstruction: PCWSTR(title.as_ptr()),
        pszContent: PCWSTR(text.as_ptr()),
        ..Default::default()
    }
}
