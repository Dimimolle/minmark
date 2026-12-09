mod embeddings;
mod fs_notes;
mod ollama;

use ollama::OllamaClientState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(OllamaClientState::new())
        .invoke_handler(tauri::generate_handler![
            fs_notes::list_notes_tree,
            fs_notes::read_note,
            fs_notes::write_note,
            fs_notes::set_note_status,
            fs_notes::read_active_notes_context,
            fs_notes::delete_note,
            fs_notes::rename_note,
            fs_notes::delete_directory,
            fs_notes::create_directory,
            fs_notes::rename_directory,
            ollama::list_ollama_models,
            ollama::ollama_chat_stream,
            ollama::rewrite_search_query,
            embeddings::ensure_note_embedded,
            embeddings::sync_active_embeddings,
            embeddings::search_active_embeddings,
        ])
        .run(tauri::generate_context!())
        .expect("Erreur lors du lancement de l'application MinMark");
}
