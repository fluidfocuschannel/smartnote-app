fn main() {
    // Naming the commands makes Tauri refuse any that capabilities/main.json
    // does not allow.
    let commands = &[
        "check",
        "settle",
        "suggest",
        "correct",
        "notes",
        "save_note",
        "delete_note",
        "restore_note",
        "settings",
        "save_settings",
        "model_state",
        "download_model",
        "stop_answer",
        "stop_download",
        "ask",
        "on_close",
        "close_now",
    ];
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(commands)),
    )
    .expect("could not prepare the app");
}
