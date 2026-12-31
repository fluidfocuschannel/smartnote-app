#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use engine::ask::{self, Kind};
use engine::check::{Checker, Finding};
use engine::download;
use engine::llm::{self, Llm};
use engine::store::{Note, Store};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};

/// The model takes about 400 MB of memory, so let go of it when not in use.
const MODEL_IDLE: Duration = Duration::from_secs(300);

struct App {
    store: Store,
    model_file: PathBuf,
    /// The checker, and the kind of English it was made for.
    checker: Mutex<Option<(String, Checker)>>,
    llm: Mutex<Option<Llm>>,
    /// Goes up with each answer, so an idle timer can tell if it is stale.
    llm_uses: AtomicU64,
    stop_answer: AtomicBool,
    stop_download: AtomicBool,
    downloading: AtomicBool,
    closing: Mutex<Option<Channel<()>>>,
}

/// A panic elsewhere must not lock the person out of their notes.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command(async)]
fn check(app: State<App>, text: String, english: String, words: Vec<String>) -> Vec<Finding> {
    let mut slot = lock(&app.checker);
    if slot.as_ref().map(|(e, _)| e) != Some(&english) {
        *slot = Some((english.clone(), Checker::new(&english)));
    }
    slot.as_mut()
        .map(|(_, c)| c.check(&text, &words))
        .unwrap_or_default()
}

#[tauri::command(async)]
fn notes(app: State<App>) -> Result<Vec<Note>, String> {
    app.store.notes()
}

#[tauri::command(async)]
fn save_note(app: State<App>, note: Note) -> Result<(), String> {
    app.store.save(&note)
}

#[tauri::command(async)]
fn delete_note(app: State<App>, id: String) -> Result<(), String> {
    app.store.delete(&id)
}

#[tauri::command(async)]
fn restore_note(app: State<App>, id: String) -> Result<(), String> {
    app.store.restore(&id)
}

#[tauri::command(async)]
fn settings(app: State<App>) -> Value {
    app.store.settings()
}

#[tauri::command(async)]
fn save_settings(app: State<App>, settings: Value) -> Result<(), String> {
    app.store.save_settings(&settings)
}

#[derive(Serialize)]
struct ModelState {
    supported: bool,
    ready: bool,
}

#[tauri::command]
fn model_state(app: State<App>) -> ModelState {
    ModelState {
        supported: llm::supported(),
        ready: app.model_file.exists(),
    }
}

#[tauri::command(async)]
fn download_model(app: State<App>, progress: Channel<(u64, Option<u64>)>) -> Result<(), String> {
    if app.model_file.exists() {
        return Ok(());
    }
    if app.downloading.swap(true, Ordering::SeqCst) {
        return Err("already downloading".into());
    }
    app.stop_download.store(false, Ordering::SeqCst);
    let mut sent = 0;
    let result = download::fetch(
        download::MODEL_URL,
        download::MODEL_SHA256,
        &app.model_file,
        &app.stop_download,
        |done, total| {
            if done - sent > 1_000_000 || Some(done) == total {
                sent = done;
                let _ = progress.send((done, total));
            }
        },
    );
    app.downloading.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
fn stop_answer(app: State<App>) {
    app.stop_answer.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn stop_download(app: State<App>) {
    app.stop_download.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
fn ask(
    handle: AppHandle,
    app: State<App>,
    kind: String,
    note: String,
    question: String,
    tries: u32,
) -> Result<String, String> {
    if !llm::supported() {
        return Err("unsupported".into());
    }
    let kind = match kind.as_str() {
        "summary" => Kind::Summary,
        "bullets" => Kind::Bullets,
        "ask" => Kind::Ask,
        _ => return Err("unknown kind".into()),
    };
    // Any answer still being written is no longer wanted.
    app.stop_answer.store(true, Ordering::SeqCst);
    let mut slot = lock(&app.llm);
    app.stop_answer.store(false, Ordering::SeqCst);
    let model = match slot.take() {
        Some(m) => m,
        None => {
            // A damaged or swapped file must not reach llama.cpp. Tests use
            // another copy of the model, so only real builds check.
            let real = cfg!(debug_assertions)
                || download::fingerprint(&app.model_file)
                    .is_ok_and(|f| f == download::MODEL_SHA256);
            if !real {
                let _ = std::fs::remove_file(&app.model_file);
                return Err("damaged".into());
            }
            Llm::load(&app.model_file)?
        }
    };
    let answer = ask::run(&model, kind, &note, &question, tries, |_| {
        !app.stop_answer.load(Ordering::Relaxed)
    });
    *slot = Some(model);
    drop(slot);

    let mine = app.llm_uses.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(MODEL_IDLE);
        let app = handle.state::<App>();
        if app.llm_uses.load(Ordering::SeqCst) == mine {
            lock(&app.llm).take();
        }
    });
    if app.stop_answer.load(Ordering::SeqCst) {
        return Err("stopped".into());
    }
    answer
}

/// The window leaves a channel here, and hears on it when it is about to close.
/// Leaving another one after that keeps the window open.
#[tauri::command]
fn on_close(app: State<App>, channel: Channel<()>) {
    *lock(&app.closing) = Some(channel);
}

#[tauri::command]
fn close_now(window: tauri::WebviewWindow) {
    let _ = window.destroy();
}

/// The usual Mac menu, except that Quit closes the window, which saves first.
/// It has no Undo, so that Cmd+Z reaches SmartNote's own.
fn mac_menu(handle: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let quit = MenuItemBuilder::with_id("quit", "Quit SmartNote")
        .accelerator("CmdOrCtrl+Q")
        .build(handle)?;
    let app = SubmenuBuilder::new(handle, "SmartNote")
        .about(None)
        .separator()
        .hide()
        .hide_others()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(handle, "Edit")
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(handle, "Window")
        .minimize()
        .close_window()
        .build()?;
    MenuBuilder::new(handle)
        .items(&[&app, &edit, &window])
        .build()
}

fn main() {
    tauri::Builder::default()
        // Two copies would overwrite each other's notes.
        .plugin(tauri_plugin_single_instance::init(|handle, _, _| {
            if let Some(w) = handle.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .setup(|app| {
            if cfg!(target_os = "macos") {
                app.set_menu(mac_menu(app.handle())?)?;
                app.on_menu_event(|handle, event| {
                    if event.id() == "quit" {
                        if let Some(w) = handle.get_webview_window("main") {
                            let _ = w.close();
                        }
                    }
                });
            }
            let dir = app.path().app_local_data_dir()?;
            app.manage(App {
                store: Store::open(&dir)?,
                model_file: download::model_path(&dir),
                checker: Mutex::new(None),
                llm: Mutex::new(None),
                llm_uses: AtomicU64::new(0),
                stop_answer: AtomicBool::new(false),
                stop_download: AtomicBool::new(false),
                downloading: AtomicBool::new(false),
                closing: Mutex::new(None),
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Give the window a moment to save the last words typed.
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.state::<App>();
                app.stop_answer.store(true, Ordering::SeqCst);
                app.stop_download.store(true, Ordering::SeqCst);
                let told = lock(&app.closing).take().map(|c| c.send(()).is_ok());
                if told == Some(true) {
                    api.prevent_close();
                    let window = window.clone();
                    std::thread::spawn(move || {
                        // In case the window has stopped answering.
                        std::thread::sleep(Duration::from_secs(5));
                        if lock(&window.state::<App>().closing).is_none() {
                            let _ = window.destroy();
                        }
                    });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            check,
            notes,
            save_note,
            delete_note,
            restore_note,
            settings,
            save_settings,
            model_state,
            download_model,
            stop_answer,
            stop_download,
            ask,
            on_close,
            close_now
        ])
        .build(tauri::generate_context!())
        .expect("SmartNote could not start")
        .run(|handle, event| {
            // Let an answer being written stop before the app goes away.
            if let RunEvent::Exit = event {
                let app = handle.state::<App>();
                app.stop_answer.store(true, Ordering::SeqCst);
                lock(&app.llm).take();
            }
        });
}
