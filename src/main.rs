#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(target_os = "macos")]
mod settings_menu;
use diskmap::{Analysis, Metric, Page, Stats};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{Manager, State};

type Reply<T> = Result<T, &'static str>;
#[derive(Default)]
struct Session {
    busy: AtomicBool,
    stop: AtomicBool,
    stats: Mutex<Option<Stats>>,
    result: Mutex<Option<Analysis>>,
}
type Shared = Arc<Session>;

// Run GTK dialogs on the same thread as the Tauri webview. A separate GTK
// event loop here would share initialization and compete with the main loop.
#[cfg(target_os = "linux")]
fn pick(window: tauri::WebviewWindow) -> Reply<Option<std::path::PathBuf>> {
    use gtk::prelude::{FileChooserExt, NativeDialogExt};
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let owner = window.clone();
    window
        .run_on_main_thread(move || {
            let Ok(parent) = owner.gtk_window() else {
                return;
            };
            let picker = gtk::FileChooserNative::new(
                None,
                Some(&parent),
                gtk::FileChooserAction::SelectFolder,
                None,
                None,
            );
            picker.set_local_only(true);
            picker.set_modal(true);
            let result = if picker.run() == gtk::ResponseType::Accept {
                picker.filename().map(Some).ok_or("root")
            } else {
                Ok(None)
            };
            picker.destroy();
            let _ = tx.send(result);
        })
        .map_err(|_| "failed")?;
    rx.recv().map_err(|_| "failed")?
}

#[cfg(not(target_os = "linux"))]
fn pick(window: tauri::WebviewWindow) -> Reply<Option<std::path::PathBuf>> {
    Ok(rfd::FileDialog::new().set_parent(&window).pick_folder())
}

/// The browser never submits a path. Each scan starts with the native picker.
#[tauri::command]
async fn choose(window: tauri::WebviewWindow, state: State<'_, Shared>) -> Reply<bool> {
    if window.label() != "main" {
        return Err("failed");
    }
    let session = state.inner().clone();
    if session.busy.swap(true, Ordering::AcqRel) {
        return Err("busy");
    }
    session.stop.store(false, Ordering::Release);
    let job = session.clone();
    let done = tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = pick(window)? else {
            return Ok(false);
        };
        if job.stop.load(Ordering::Acquire) {
            return Err("cancelled");
        }
        *job.result.lock().map_err(|_| "failed")? = None;
        *job.stats.lock().map_err(|_| "failed")? = Some(Stats::default());
        let output = diskmap::scan(&path, &job.stop, |s| {
            if let Ok(mut v) = job.stats.lock() {
                *v = Some(s)
            }
        })
        .map_err(|e| e.code())?;
        *job.result.lock().map_err(|_| "failed")? = Some(output);
        Ok(true)
    })
    .await
    .unwrap_or(Err("failed"));

    if let Ok(mut v) = session.stats.lock() {
        *v = None
    }
    if matches!(done, Ok(true)) && session.stop.load(Ordering::Acquire) {
        if let Ok(mut result) = session.result.lock() {
            *result = None;
        }
        session.busy.store(false, Ordering::Release);
        return Err("cancelled");
    }
    session.busy.store(false, Ordering::Release);
    done
}
#[tauri::command]
fn progress(state: State<'_, Shared>) -> Reply<Option<Stats>> {
    Ok(*state.stats.lock().map_err(|_| "failed")?)
}
#[tauri::command]
fn cancel(state: State<'_, Shared>) {
    if state.busy.load(Ordering::Acquire) {
        state.stop.store(true, Ordering::Release)
    }
}
#[tauri::command]
fn page(
    state: State<'_, Shared>,
    id: u32,
    largest: bool,
    metric: Metric,
    offset: usize,
) -> Reply<Page> {
    let result = state.result.lock().map_err(|_| "failed")?;
    result
        .as_ref()
        .ok_or("invalidPage")?
        .page(id, largest, metric, offset)
        .map_err(|e| e.code())
}
#[tauri::command]
fn forget(state: State<'_, Shared>) -> Reply<()> {
    if state.busy.load(Ordering::Acquire) {
        return Err("busy");
    }
    *state.result.lock().map_err(|_| "failed")? = None;
    Ok(())
}
fn main() {
    let builder = tauri::Builder::default().manage(Shared::default());
    #[cfg(target_os = "macos")]
    let builder = builder.setup(|app| {
        settings_menu::install(app)?;
        Ok(())
    });
    builder
        .invoke_handler(tauri::generate_handler![
            #[cfg(target_os = "macos")]
            settings_menu::settings_language,
            #[cfg(target_os = "macos")]
            settings_menu::dismiss_settings,
            choose,
            progress,
            cancel,
            page,
            forget
        ])
        .on_window_event(|window, event| {
            #[cfg(target_os = "macos")]
            settings_menu::cleanup(window, event);
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.state::<Shared>().stop.store(true, Ordering::Release);
            }
        })
        .run(tauri::generate_context!())
        .expect("DiskMap could not start / DiskMap 无法启动");
}
