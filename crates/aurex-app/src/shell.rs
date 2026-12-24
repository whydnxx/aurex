//! The icon next to the clock and the shortcuts that work in every program.

/// Something asked for from outside a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Open,
    Panel,
    Power,
    Next,
    Brighter(i8),
    Sleep(bool),
    Quit,
}

#[cfg(any(windows, target_os = "macos"))]
mod imp {
    use anyhow::Result;
    use futures::channel::mpsc::UnboundedSender;
    use global_hotkey::{
        GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
        hotkey::{Code, HotKey, Modifiers},
    };
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    };

    use super::Ask;

    pub struct Shell {
        _icon: TrayIcon,
        _keys: Option<GlobalHotKeyManager>,
    }

    impl Shell {
        /// Has to run on the main thread, which hands out the events.
        pub fn new(ask: UnboundedSender<Ask>) -> Result<Self> {
            let picture = image::load_from_memory(include_bytes!("../windows/tray.png"))?.into_rgba8();
            let (w, h) = picture.dimensions();
            let items = [("Open Aurex", Ask::Open), ("Lights on or off", Ask::Power), ("Next profile", Ask::Next), ("Quit", Ask::Quit)]
                .map(|(label, ask)| (MenuItem::new(label, true, None), ask));
            let menu = Menu::new();
            for (item, ask) in &items {
                if *ask == Ask::Quit {
                    menu.append(&PredefinedMenuItem::separator())?;
                }
                menu.append(item)?;
            }
            let ids = items.map(|(item, ask)| (item.id().clone(), ask));
            let chosen = ask.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                if let Some((_, a)) = ids.iter().find(|i| i.0 == e.id) {
                    let _ = chosen.unbounded_send(*a);
                }
            })));
            let clicked = ask.clone();
            TrayIconEvent::set_event_handler(Some(move |e| {
                let ask = match e {
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => Ask::Panel,
                    TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => Ask::Open,
                    _ => return,
                };
                let _ = clicked.unbounded_send(ask);
            }));
            let icon = TrayIconBuilder::new()
                .with_icon(Icon::from_rgba(picture.into_raw(), w, h)?)
                .with_tooltip("Aurex")
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()?;
            let keys = hotkeys(ask).inspect_err(|e| log::warn!("no shortcuts: {e:#}")).ok();
            Ok(Self { _icon: icon, _keys: keys })
        }
    }

    fn hotkeys(ask: UnboundedSender<Ask>) -> Result<GlobalHotKeyManager> {
        let manager = GlobalHotKeyManager::new()?;
        let keys = [(Code::KeyL, Ask::Power), (Code::KeyN, Ask::Next), (Code::ArrowUp, Ask::Brighter(10)), (Code::ArrowDown, Ask::Brighter(-10))]
            .map(|(code, ask)| (HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), code), ask));
        for (k, _) in &keys {
            // Another program may own one. The others still work.
            if let Err(e) = manager.register(*k) {
                log::warn!("shortcut {k:?} is taken: {e}");
            }
        }
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state() == HotKeyState::Pressed
                && let Some((_, a)) = keys.iter().find(|k| k.0.id() == e.id())
            {
                let _ = ask.unbounded_send(*a);
            }
        }));
        Ok(manager)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub struct Shell;

    impl Shell {
        pub fn new(_ask: futures::channel::mpsc::UnboundedSender<super::Ask>) -> anyhow::Result<Self> {
            anyhow::bail!("not available on this system yet")
        }
    }
}

pub use imp::Shell;
