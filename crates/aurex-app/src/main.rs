//! Aurex: one place for every light on the desk.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod audio;
mod model;
mod scene;
mod shell;
mod system;
mod text;
mod ui;

use futures::{StreamExt, channel::mpsc::unbounded};
use gpui::{
    App, AppContext, Bounds, Entity, Global, QuitMode, TitlebarOptions, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    px, size,
};

use model::Model;
use shell::Ask;
use ui::{Main, Page, tray::Panel};

/// What lives as long as the program, with or without a window.
struct Aurex {
    model: Entity<Model>,
    main: Option<WindowHandle<Main>>,
    panel: Option<WindowHandle<Panel>>,
    page: Option<Page>,
    _shell: Option<shell::Shell>,
    _only: system::OnePerUser,
}

impl Global for Aurex {}

fn open_main(cx: &mut App) {
    if let Some(w) = cx.global::<Aurex>().main
        && w.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return cx.activate(true);
    }
    let (model, page) = (cx.global::<Aurex>().model.clone(), cx.global_mut::<Aurex>().page.take());
    let free = cx.primary_display().map(|d| d.visible_bounds());
    let fit = |want: f32, have: Option<gpui::Pixels>| px(want).min(have.map_or(px(want), |h| h - px(40.0)));
    let want = size(fit(1440.0, free.map(|f| f.size.width)), fit(900.0, free.map(|f| f.size.height)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, want, cx))),
        titlebar: Some(TitlebarOptions { title: Some("Aurex".into()), appears_transparent: true, ..Default::default() }),
        window_min_size: Some(size(px(1000.0), px(640.0))),
        app_id: Some("Aurex".into()),
        ..Default::default()
    };
    let window = cx.open_window(options, move |window, cx| {
        window.on_window_should_close(cx, |_, cx| {
            let model = cx.global::<Aurex>().model.clone();
            model.update(cx, |m, _| m.save_now());
            if !model.read(cx).cfg.settings.keep_in_tray {
                cx.quit();
            }
            true
        });
        cx.new(|cx| {
            let mut m = Main::new(model, window, cx);
            if let Some(p) = page {
                m.go(p, cx);
            }
            m
        })
    });
    cx.spawn(async move |cx| match window.await {
        Ok(w) => cx.update(|cx| {
            cx.global_mut::<Aurex>().main = Some(w);
            cx.activate(true);
        }),
        Err(e) => {
            log::error!("no window: {e:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Opens the small panel in the corner of the screen, or closes it.
fn toggle_panel(cx: &mut App) {
    if let Some(w) = cx.global_mut::<Aurex>().panel.take()
        && w.update(cx, |_, window, _| window.remove_window()).is_ok()
    {
        return;
    }
    let model = cx.global::<Aurex>().model.clone();
    let Some(display) = cx.primary_display() else { return };
    let free = display.visible_bounds();
    let want = size(px(ui::tray::WIDTH), px(ui::tray::height(model.read(cx).cfg.profiles.len())));
    let at = point(free.right() - want.width - px(12.0), free.bottom() - want.height - px(12.0));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(at, want))),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_movable: false,
        ..Default::default()
    };
    let window = cx.open_window(options, move |window, cx| {
        window.activate_window();
        cx.new(|cx| Panel::new(model, open_main, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok(w) = window.await {
            cx.update(|cx| cx.global_mut::<Aurex>().panel = Some(w));
        }
    })
    .detach();
}

fn answer(ask: Ask, cx: &mut App) {
    let model = cx.global::<Aurex>().model.clone();
    match ask {
        Ask::Open => open_main(cx),
        Ask::Panel => toggle_panel(cx),
        Ask::Power => model.update(cx, |m, cx| m.change(cx, |c| c.on = !c.on)),
        Ask::Next => model.update(cx, |m, cx| m.next_profile(cx)),
        Ask::Brighter(by) => model.update(cx, |m, cx| m.change(cx, |c| c.master = c.master.saturating_add_signed(by).min(100))),
        Ask::Sleep(asleep) => model.update(cx, |m, _| m.sleep(asleep)),
        Ask::Quit => {
            model.update(cx, |m, _| m.save_now());
            cx.quit();
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    // A picture is small work: more threads would mostly wake up and wait for each other.
    let _ = rayon::ThreadPoolBuilder::new().num_threads(3).build_global();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (ask, mut asked) = unbounded::<Ask>();
    let (show, quit) = (ask.clone(), ask.clone());
    let Some(only) = system::OnePerUser::claim(move || drop(show.unbounded_send(Ask::Open)), move || drop(quit.unbounded_send(Ask::Quit))) else { return };
    let app = gpui_platform::application().with_assets(assets::Assets).with_quit_mode(QuitMode::Explicit);
    app.run(move |cx: &mut App| {
        if let Err(e) = assets::load_fonts(cx) {
            log::error!("fonts did not load: {e:#}");
        }
        let model = cx.new(Model::new);
        let sleep = ask.clone();
        system::sees_sleep(move |asleep| drop(sleep.unbounded_send(Ask::Sleep(asleep))));
        let shell = shell::Shell::new(ask).inspect_err(|e| log::error!("no icon next to the clock: {e:#}")).ok();
        let hidden = (args.iter().any(|a| a == "--background") || system::started_at_sign_in()) && shell.is_some();
        let page = args.iter().position(|a| a == "--page").and_then(|i| Page::named(args.get(i + 1)?));
        cx.set_global(Aurex { model, main: None, panel: None, page, _shell: shell, _only: only });
        if !hidden {
            open_main(cx);
        }
        if args.iter().any(|a| a == "--panel") {
            toggle_panel(cx);
        }
        cx.spawn(async move |cx| {
            while let Some(ask) = asked.next().await {
                cx.update(|cx| answer(ask, cx));
            }
        })
        .detach();
    });
}

