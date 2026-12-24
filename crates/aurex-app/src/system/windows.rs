use std::{ffi::c_void, fs, path::{Path, PathBuf}, sync::OnceLock, thread};

use anyhow::{Result, anyhow, bail, ensure};
use aurex_core::profile::Now;
use windows::{
    ApplicationModel::{Activation::ActivationKind, AppInstance, Package, StartupTask, StartupTaskState},
    Storage::ApplicationData,
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification},
            Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW},
            RemoteDesktop::{
                WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx,
            },
            SystemInformation::{GetLocalTime, GetTickCount},
            Threading::{
                CreateEventW, CreateMutexW, INFINITE, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW, SetEvent, WaitForSingleObject,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO},
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                DEVICE_NOTIFY_CALLBACK, EnumWindows, GW_OWNER, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
                IsWindowVisible, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, PostMessageW, SW_HIDE, WM_CLOSE,
            },
        },
    },
    core::{BOOL, PCWSTR, PWSTR, h, w},
};

use super::OpenApp;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn text(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

/// Holds the claim to be the only Aurex this user runs.
pub struct OnePerUser(#[allow(dead_code)] HANDLE);

impl OnePerUser {
    /// `None` if Aurex already runs; that one is asked to show itself. Otherwise `show` is called
    /// whenever a later start does the same, and `quit` when setup is about to replace this program.
    pub fn claim(show: impl Fn() + Send + 'static, quit: impl Fn() + Send + 'static) -> Option<OnePerUser> {
        // Another settings folder is another Aurex, so a test copy can run next to the real one.
        let whose = std::env::var("AUREX_CONFIG_DIR").unwrap_or_default().replace(['\\', '/'], "|");
        let name = |what: &str| wide(&format!("Local\\Aurex{what}{whose}"));
        let (event, mutex, leave) = (name("Show"), name("Running"), name("Quit"));
        // SAFETY: the names are NUL-terminated and outlive the calls. The handles live as long as the program.
        unsafe {
            let event = CreateEventW(None, false, false, PCWSTR(event.as_ptr())).ok()?;
            let mutex = CreateMutexW(None, true, PCWSTR(mutex.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = SetEvent(event);
                return None;
            }
            on_event(event, show);
            on_event(CreateEventW(None, false, false, PCWSTR(leave.as_ptr())).ok()?, quit);
            Some(OnePerUser(mutex))
        }
    }
}

fn on_event(event: HANDLE, f: impl Fn() + Send + 'static) {
    let event = event.0 as usize;
    thread::spawn(move || {
        // SAFETY: the event is never closed.
        while unsafe { WaitForSingleObject(HANDLE(event as *mut c_void), INFINITE) } == WAIT_OBJECT_0 {
            f();
        }
    });
}

fn processes() -> Vec<(u32, String)> {
    let mut out = vec![];
    // SAFETY: the snapshot is closed below and the entry has its size set, as the calls require.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            out.push((e.th32ProcessID, text(&e.szExeFile).to_lowercase()));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn locked() -> bool {
    // SAFETY: the buffer comes from the call itself, is read only if it is large enough, and is
    // freed with the matching function.
    unsafe {
        let (mut buf, mut len) = (PWSTR::null(), 0);
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buf, &mut len).is_err() {
            return false;
        }
        let locked = len as usize >= size_of::<WTSINFOEXW>() && {
            let info = &*(buf.0 as *const WTSINFOEXW);
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == 0
        };
        WTSFreeMemory(buf.0 as *mut c_void);
        locked
    }
}

/// What rules look at, and whether the screen is locked.
pub fn now() -> (Now, bool) {
    // SAFETY: simple queries into local structures.
    let (t, idle) = unsafe {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let idle = if GetLastInputInfo(&mut i).as_bool() { GetTickCount().wrapping_sub(i.dwTime) } else { 0 };
        (GetLocalTime(), idle)
    };
    let mut apps: Vec<String> = processes().into_iter().map(|p| p.1).collect();
    apps.sort();
    apps.dedup();
    let now = Now {
        weekday: (t.wDayOfWeek as usize + 6) % 7, // Windows starts on Sunday
        hour: t.wHour as u8,
        idle_minutes: idle / 60_000,
        apps,
    };
    (now, locked())
}

/// Visible top-level windows with a title: process and title.
fn windows() -> Vec<(HWND, u32, String)> {
    extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the vector below, which outlives the enumeration.
        unsafe {
            let out = &mut *(out.0 as *mut Vec<(HWND, u32, String)>);
            let mut b = [0u16; 256];
            let n = GetWindowTextW(h, &mut b);
            if n > 0 && IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                out.push((h, pid, text(&b)));
            }
        }
        true.into()
    }
    let mut out: Vec<(HWND, u32, String)> = vec![];
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn exe_name(pid: u32) -> Option<String> {
    // SAFETY: the handle is closed below and the buffer length is passed along.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| text(&b).rsplit('\\').next().unwrap_or("").to_string())
    }
}

pub fn open_apps() -> Vec<OpenApp> {
    let mut out: Vec<OpenApp> = vec![];
    for (_, pid, title) in windows() {
        let Some(exe) = exe_name(pid) else { continue };
        let system = ["explorer.exe", "applicationframehost.exe", "textinputhost.exe", "systemsettings.exe", "aurex.exe"];
        if !system.contains(&exe.to_lowercase().as_str()) && !out.iter().any(|a| a.exe == exe) {
            out.push(OpenApp { exe, title });
        }
    }
    out.sort_by_key(|a| a.exe.to_lowercase());
    out
}

/// Asks a program to close, the same way its own close button does. Nothing is forced.
pub fn close(exe: &str) -> bool {
    let mut asked = false;
    for (h, pid, _) in windows() {
        if exe_name(pid).is_some_and(|e| e.eq_ignore_ascii_case(exe)) {
            // SAFETY: posting a message to a window that may be gone by now fails harmlessly.
            asked |= unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok();
        }
    }
    asked
}

/// Stops a Windows service until the next restart. Windows itself asks the person for permission.
pub fn stop_service(name: &'static str) {
    // The call only returns once the question is answered.
    thread::spawn(move || {
        let args = wide(&format!("stop {name}"));
        // SAFETY: every string is NUL-terminated and outlives the call.
        unsafe { ShellExecuteW(None, w!("runas"), w!("sc.exe"), PCWSTR(args.as_ptr()), PCWSTR::null(), SW_HIDE) };
    });
}

/// Whether this copy came from the Microsoft Store, or another package. Windows then keeps its files
/// and its place in the registry apart, so some things have to be asked for instead of written.
fn packaged() -> bool {
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(|| Package::Current().is_ok())
}

/// The folder for settings, if this copy can't use the usual one. A packaged program that writes to
/// AppData ends up in a hidden copy of it, which Explorer doesn't show.
pub fn own_folder() -> Option<PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            if !packaged() {
                return None;
            }
            let path = || ApplicationData::Current()?.LocalFolder()?.Path();
            let dir = path().inspect_err(|e| log::error!("Windows gave no folder for settings: {e}")).ok()?;
            let dir = PathBuf::from(dir.to_os_string());
            if let Some(old) = std::env::var_os("APPDATA")
                && let Err(e) = bring_settings(&Path::new(&old).join("Aurex"), &dir)
            {
                log::warn!("the settings of the other Aurex were not copied: {e}");
            }
            Some(dir)
        })
        .clone()
}

/// Copies the settings and packs of an Aurex that was installed another way, once.
fn bring_settings(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.join("config.json").exists() || !from.join("config.json").exists() {
        return Ok(());
    }
    if from.join("packs").is_dir() {
        fs::create_dir_all(to.join("packs"))?;
        for f in fs::read_dir(from.join("packs"))?.flatten().filter(|f| f.path().is_file()) {
            fs::copy(f.path(), to.join("packs").join(f.file_name()))?;
        }
    }
    // Last, because its presence says that everything is there.
    fs::copy(from.join("config.json"), to.join("config.json")).map(drop)
}

/// The same name as in `packaging/AppxManifest.xml`.
fn startup_task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(h!("Aurex"))?.join()
}

/// Whether Windows starts this copy at sign-in, where Windows itself keeps that. The person can also
/// change it in Task Manager and in Windows' settings.
pub fn autostart() -> Option<bool> {
    if !packaged() {
        return None;
    }
    // On a thread of its own, because waiting is not allowed on the one that draws.
    let state = thread::spawn(|| startup_task()?.State()).join().ok()?;
    let state = state.inspect_err(|e| log::warn!("Windows didn't say if Aurex starts at sign-in: {e}")).ok()?;
    Some(matches!(state, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy))
}

fn set_startup_task(on: bool) -> Result<()> {
    let task = startup_task()?;
    if !on {
        task.Disable()?;
        ensure!(task.State()? != StartupTaskState::EnabledByPolicy, "your organization keeps it on");
        return Ok(());
    }
    match task.RequestEnableAsync()?.join()? {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => Ok(()),
        StartupTaskState::DisabledByUser => bail!("it was turned off in Windows. Turn it on in Settings, Apps, Startup"),
        StartupTaskState::DisabledByPolicy => bail!("your organization doesn't allow it"),
        _ => bail!("Windows didn't turn it on"),
    }
}

/// Whether Windows started this copy at sign-in. Otherwise the `--background` option says so.
pub fn started_at_sign_in() -> bool {
    packaged() && AppInstance::GetActivatedEventArgs().and_then(|a| a.Kind()).is_ok_and(|k| k == ActivationKind::StartupTask)
}

pub fn set_autostart(on: bool) -> Result<()> {
    if packaged() {
        return thread::spawn(move || set_startup_task(on)).join().map_err(|_| anyhow!("Windows didn't answer"))?;
    }
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    // SAFETY: the value is a NUL-terminated string and its size is given in bytes.
    unsafe {
        if on {
            let v = wide(&format!("\"{}\" --background", std::env::current_exe()?.display()));
            let r = RegSetKeyValueW(HKEY_CURRENT_USER, key, w!("Aurex"), REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2);
            ensure!(r.is_ok(), "Windows refused the change: {r:?}");
        } else {
            // Not being there is what we want.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, w!("Aurex"));
        }
    }
    Ok(())
}

/// Keys that are down right now.
pub fn held_keys() -> Vec<u8> {
    // SAFETY: takes any key number and touches no memory.
    (8..=0xDE).filter(|&k| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0).map(|k| k as u8).collect()
}

/// Calls back with `true` when the computer is about to sleep and `false` when it wakes.
pub fn sees_sleep(f: impl Fn(bool) + Send + Sync + 'static) {
    type Callback = Box<dyn Fn(bool) + Send + Sync>;
    unsafe extern "system" fn on_power(context: *const c_void, kind: u32, _: *const c_void) -> u32 {
        // SAFETY: `context` is the leaked box below.
        let f = unsafe { &*(context as *const Callback) };
        match kind {
            PBT_APMSUSPEND => f(true),
            PBT_APMRESUMEAUTOMATIC => f(false),
            _ => {}
        }
        0
    }
    let f: Callback = Box::new(f);
    let p = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power), Context: Box::into_raw(Box::new(f)).cast() };
    let p = Box::leak(Box::new(p));
    let mut handle = std::ptr::null_mut();
    // SAFETY: the parameters are leaked, so they stay valid for as long as Windows may call.
    let r = unsafe { PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, HANDLE(p as *mut _ as *mut c_void), &mut handle) };
    if r.is_err() {
        log::warn!("sleep can't be noticed: {r:?}");
    }
}

pub fn version() -> String {
    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let read = |name: PCWSTR| {
        use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
        let (mut b, mut n) = ([0u16; 128], 256u32);
        // SAFETY: the size is given in bytes and matches the buffer.
        let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) };
        if r.is_ok() { text(&b) } else { String::new() }
    };
    format!("Windows build {} ({})", read(w!("CurrentBuild")), read(w!("DisplayVersion")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_answers() {
        let (n, locked) = now();
        assert!(n.weekday < 7 && n.hour < 24);
        assert!(n.apps.len() > 5, "{:?}", n.apps);
        println!("locked: {locked}, idle: {}, {}", n.idle_minutes, version());
    }

    #[test]
    fn outside_a_package_nothing_changes() {
        assert!(!packaged() && !started_at_sign_in());
        assert_eq!((own_folder(), autostart()), (None, None));
    }

    /// Needs the identity of an installed package, and turns its startup task on and off:
    /// `Invoke-CommandInDesktopPackage` with this test program, the package's family name and app id `Aurex`.
    /// That command shows no output, so what it finds goes to `aurex-package-test.txt` next to the Temp folder.
    #[test]
    #[ignore = "only inside an installed package"]
    fn in_a_package_windows_keeps_the_autostart() {
        let (name, before) = (Package::Current().and_then(|p| p.Id()?.FullName()), autostart());
        let on = (set_autostart(true).map_err(|e| e.to_string()), autostart());
        let off = (set_autostart(false).map_err(|e| e.to_string()), autostart());
        let found = format!("{name:?}\nbefore {before:?}\non {on:?}\noff {off:?}\nfolder {:?}\nat sign-in {}\n", own_folder(), started_at_sign_in());
        if let Some(to) = std::env::temp_dir().parent().map(|d| d.join("aurex-package-test.txt")) {
            fs::write(to, &found).unwrap();
        }
        assert_eq!((on, off), ((Ok(()), Some(true)), (Ok(()), Some(false))), "{found}");
    }

    #[test]
    fn settings_are_brought_along_once() {
        let base = std::env::temp_dir().join(format!("aurex-bring-{}", std::process::id()));
        let (from, to) = (base.join("from"), base.join("to"));
        fs::create_dir_all(from.join("packs")).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("packs/a.json"), "pack").unwrap();
        bring_settings(&from, &to).unwrap();
        assert!(!to.join("packs").exists(), "nothing to bring without settings");
        fs::write(from.join("config.json"), "old").unwrap();
        bring_settings(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("packs/a.json")).unwrap(), "pack");
        fs::write(to.join("config.json"), "new").unwrap();
        bring_settings(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("config.json")).unwrap(), "new");
        fs::remove_dir_all(base).unwrap();
    }
}
