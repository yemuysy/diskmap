#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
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

/// The browser never submits a path. Each scan starts with the native picker.
#[tauri::command]
async fn choose(state: State<'_, Shared>) -> Reply<bool> {
    let session = state.inner().clone();
    if session.busy.swap(true, Ordering::AcqRel) {
        return Err("busy");
    }
    session.stop.store(false, Ordering::Release);
    let job = session.clone();
    let done = tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new().pick_folder() else {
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
    tauri::Builder::default()
        .manage(Shared::default())
        .invoke_handler(tauri::generate_handler![
            choose, progress, cancel, page, forget
        ])
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window.state::<Shared>().stop.store(true, Ordering::Release);
            }
        })
        .run(tauri::generate_context!())
        .expect("DiskMap could not start / DiskMap 无法启动");
}
