//! Standard application menu and an on-demand, single-pane settings window.
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    Manager, WebviewUrl, WebviewWindowBuilder, Wry,
};

struct SettingsItem(MenuItem<Wry>);

pub fn install(app: &tauri::App) -> tauri::Result<()> {
    let menu = Menu::default(app.handle())?;
    let entry = MenuItem::with_id(app, "open_settings", "Settings…", true, Some("Cmd+Comma"))?;
    if let Some(submenu) = menu.items()?.first().and_then(|item| item.as_submenu()) {
        submenu.insert(&entry, 2)?;
        submenu.insert(&PredefinedMenuItem::separator(app)?, 3)?;
    }
    app.set_menu(menu)?;
    app.manage(SettingsItem(entry));
    app.on_menu_event(|app, event| {
        if event.id().as_ref() != "open_settings" {
            return;
        }
        if let Some(win) = app.get_webview_window("settings") {
            let _ = win.show();
            let _ = win.set_focus();
            return;
        }
        let zh = app
            .state::<SettingsItem>()
            .0
            .text()
            .is_ok_and(|s| s.starts_with("设置"));
        let result =
            WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html".into()))
                .title(title(zh))
                .inner_size(500., 344.)
                .center()
                .minimizable(false)
                .maximizable(false)
                .resizable(false)
                .disable_drag_drop_handler()
                .build();
        if result.is_err() {
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.show();
                let _ = main.set_focus();
                let _ = main.eval("window.showLocalSettings?.()");
            }
        }
    });
    Ok(())
}

fn title(zh: bool) -> &'static str {
    if zh {
        "DiskMap 设置"
    } else {
        "DiskMap Settings"
    }
}

#[tauri::command]
pub fn settings_language(window: tauri::WebviewWindow, zh: bool) -> Result<(), ()> {
    if !matches!(window.label(), "main" | "settings") {
        return Err(());
    }
    let app = window.app_handle();
    let label = if zh { "设置…" } else { "Settings…" };
    app.state::<SettingsItem>()
        .0
        .set_text(label)
        .map_err(|_| ())?;
    if window.label() == "settings" {
        window.set_title(title(zh)).map_err(|_| ())?
    }
    Ok(())
}

#[tauri::command]
pub fn dismiss_settings(window: tauri::WebviewWindow) -> Result<(), ()> {
    if window.label() != "settings" {
        return Err(());
    }
    window.close().map_err(|_| ())
}

pub fn cleanup(window: &tauri::Window, event: &tauri::WindowEvent) {
    if !matches!(event, tauri::WindowEvent::Destroyed) {
        return;
    }
    match window.label() {
        "main" => {
            if let Some(settings) = window.get_webview_window("settings") {
                let _ = settings.destroy();
            }
        }
        "settings" => {
            if let Some(main) = window.get_webview_window("main") {
                let _ = main.set_focus();
            }
        }
        _ => {}
    }
}
