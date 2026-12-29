// No console window next to the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{prelude::*, *};
use rubsidian::{assets::{Assets, LOGO}, update::Updater, workspace};
use std::path::PathBuf;

fn settings_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    base.unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config")).join("rubsidian/state.json")
}

fn main() {
    // Also how an update finds out whether a new version runs here.
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--version") {
        println!("rubsidian {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut settings = workspace::Settings::load(settings_file());
    if let Some(folder) = std::env::args_os().nth(1).map(PathBuf::from) {
        let Some(folder) = std::fs::canonicalize(&folder).ok().filter(|f| f.is_dir()) else {
            eprintln!("rubsidian: {} is not a folder", folder.display());
            std::process::exit(1);
        };
        settings.vault = Some(folder);
    }
    gpui_platform::application().with_assets(Assets).run(move |cx: &mut App| {
        workspace::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let (width, height, full) = settings.window.unwrap_or((1280., 820., false));
        let bounds = Bounds::centered(None, size(px(width.max(640.)), px(height.max(400.))), cx);
        let options = WindowOptions {
            window_bounds: Some(if full { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
            window_min_size: Some(size(px(640.), px(400.))),
            window_decorations: Some(WindowDecorations::Client),
            window_background: WindowBackgroundAppearance::Transparent,
            icon: image::load_from_memory(LOGO).ok().map(|logo| std::sync::Arc::new(logo.thumbnail(128, 128).to_rgba8())),
            app_id: Some("rubsidian".into()),
            titlebar: Some(TitlebarOptions { title: Some("Rubsidian".into()), ..Default::default() }),
            ..Default::default()
        };
        let window = cx.open_window(options, |window, cx| {
            let updater = settings.file.as_ref().and_then(|file| Updater::new(file.with_file_name("update")));
            cx.new(|cx| {
                let mut workspace = workspace::Workspace::new(settings, window, cx);
                workspace.updates_from(updater, cx);
                workspace
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                eprintln!("rubsidian: could not open a window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
