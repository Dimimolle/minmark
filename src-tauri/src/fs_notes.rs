use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

const STATE_DIR: &str = ".minmark";
const STATE_FILE: &str = "state.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoteStatus {
    Active,
    #[default]
    Idle,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkspaceState {
    /// Clé : chemin relatif normalisé avec '/' (portable Windows/Linux)
    pub notes: HashMap<String, NoteStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub status: Option<NoteStatus>,
    pub children: Vec<FileNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteContext {
    pub path: String,
    pub content: String,
}

/// Normalise un chemin relatif avec '/' pour garantir la portabilité de state.json entre Windows et Linux.
fn normalize_rel_path(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(os_str) => Some(os_str.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Résout un chemin relatif dans le dossier racine tout en bloquant toute évasion ('..').
fn resolve_safe_path(root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    let rel = Path::new(relative_path);
    for component in rel.components() {
        if matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err("Chemin relatif invalide".to_string());
        }
    }
    Ok(root.join(rel))
}

fn load_workspace_state(root: &Path) -> WorkspaceState {
    let state_path = root.join(STATE_DIR).join(STATE_FILE);
    match fs::read_to_string(state_path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => WorkspaceState::default(),
    }
}

fn save_workspace_state(root: &Path, state: &WorkspaceState) -> Result<(), String> {
    let state_dir = root.join(STATE_DIR);
    fs::create_dir_all(&state_dir).map_err(|e| format!("Impossible de créer .minmark : {e}"))?;
    let state_path = state_dir.join(STATE_FILE);
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Erreur de sérialisation state.json : {e}"))?;
    fs::write(state_path, json).map_err(|e| format!("Impossible d'écrire state.json : {e}"))
}

fn build_tree(dir: &Path, root: &Path, state: &WorkspaceState) -> Result<Vec<FileNode>, String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Impossible de lire le dossier {}: {e}", dir.display()))?;

    let mut dirs = Vec::new();
    let mut files = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();

        // Ignorer les dossiers cachés (.minmark, .git, etc.)
        if file_name.starts_with('.') {
            continue;
        }

        let rel = path
            .strip_prefix(root)
            .map_err(|e| format!("Erreur de chemin relatif : {e}"))?;
        let rel_norm = normalize_rel_path(rel);

        if path.is_dir() {
            let children = build_tree(&path, root, state)?;
            dirs.push(FileNode {
                name: file_name,
                path: rel_norm,
                is_dir: true,
                status: None,
                children,
            });
        } else if path.extension().and_then(|s| s.to_str()) == Some("md") {
            let status = state.notes.get(&rel_norm).copied().unwrap_or_default();
            files.push(FileNode {
                name: file_name,
                path: rel_norm,
                is_dir: false,
                status: Some(status),
                children: Vec::new(),
            });
        }
    }

    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs.extend(files);
    Ok(dirs)
}

#[tauri::command]
pub async fn list_notes_tree(root_path: String) -> Result<Vec<FileNode>, String> {
    let root = PathBuf::from(&root_path);
    if !root.is_dir() {
        return Err("Le chemin racine sélectionné n'est pas un dossier valide.".to_string());
    }
    let state = load_workspace_state(&root);
    build_tree(&root, &root, &state)
}

#[tauri::command]
pub async fn read_note(root_path: String, relative_path: String) -> Result<String, String> {
    let full_path = resolve_safe_path(Path::new(&root_path), &relative_path)?;
    tokio::fs::read_to_string(&full_path)
        .await
        .map_err(|e| format!("Impossible de lire la note : {e}"))
}

#[tauri::command]
pub async fn write_note(
    root_path: String,
    relative_path: String,
    content: String,
) -> Result<(), String> {
    let full_path = resolve_safe_path(Path::new(&root_path), &relative_path)?;
    if let Some(parent) = full_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Impossible de créer le dossier parent : {e}"))?;
    }
    tokio::fs::write(&full_path, content)
        .await
        .map_err(|e| format!("Impossible d'enregistrer la note : {e}"))
}

#[tauri::command]
pub async fn set_note_status(
    root_path: String,
    relative_path: String,
    status: NoteStatus,
) -> Result<(), String> {
    let root = PathBuf::from(&root_path);
    let _ = resolve_safe_path(&root, &relative_path)?;
    let normalized = normalize_rel_path(Path::new(&relative_path));

    let mut state = load_workspace_state(&root);
    state.notes.insert(normalized, status);
    save_workspace_state(&root, &state)
}

#[tauri::command]
pub async fn read_active_notes_context(root_path: String) -> Result<Vec<NoteContext>, String> {
    let root = PathBuf::from(&root_path);
    let state = load_workspace_state(&root);
    let tree = build_tree(&root, &root, &state)?;

    let mut active_paths = Vec::new();
    collect_active_paths(&tree, &mut active_paths);

    let mut contexts = Vec::with_capacity(active_paths.len());
    for rel_path in active_paths {
        let full_path = resolve_safe_path(&root, &rel_path)?;
        if let Ok(content) = tokio::fs::read_to_string(&full_path).await {
            contexts.push(NoteContext {
                path: rel_path,
                content,
            });
        }
    }
    Ok(contexts)
}

fn collect_active_paths(nodes: &[FileNode], out: &mut Vec<String>) {
    for node in nodes {
        if node.is_dir {
            collect_active_paths(&node.children, out);
        } else if node.status == Some(NoteStatus::Active) {
            out.push(node.path.clone());
        }
    }
}

#[tauri::command]
pub async fn delete_note(root_path: String, relative_path: String) -> Result<(), String> {
    let root = PathBuf::from(&root_path);
    let full_path = resolve_safe_path(&root, &relative_path)?;
    if full_path.exists() {
        if !full_path.is_file() {
            return Err("La cible n'est pas un fichier valide.".to_string());
        }
        let path_to_trash = full_path.clone();
        tokio::task::spawn_blocking(move || trash::delete(&path_to_trash))
            .await
            .map_err(|e| format!("Erreur interne lors de la mise à la corbeille : {e}"))?
            .map_err(|e| format!("Impossible de déplacer la note vers la corbeille : {e}"))?;
    }

    let normalized = normalize_rel_path(Path::new(&relative_path));
    let mut state = load_workspace_state(&root);
    if state.notes.remove(&normalized).is_some() {
        save_workspace_state(&root, &state)?;
    }
    crate::embeddings::remove_note_embedding(&root, &normalized)?;
    Ok(())
}

#[tauri::command]
pub async fn rename_note(
    root_path: String,
    old_relative_path: String,
    new_relative_path: String,
) -> Result<String, String> {
    let root = PathBuf::from(&root_path);
    let old_full = resolve_safe_path(&root, &old_relative_path)?;
    let new_full = resolve_safe_path(&root, &new_relative_path)?;

    if !old_full.is_file() {
        return Err("La note source est introuvable.".to_string());
    }
    if old_full == new_full {
        return Ok(normalize_rel_path(Path::new(&new_relative_path)));
    }
    if new_full.exists() {
        return Err("Une note avec ce nom existe déjà.".to_string());
    }
    if let Some(parent) = new_full.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Impossible de créer le dossier parent : {e}"))?;
    }

    tokio::fs::rename(&old_full, &new_full)
        .await
        .map_err(|e| format!("Impossible de renommer la note : {e}"))?;

    let old_norm = normalize_rel_path(Path::new(&old_relative_path));
    let new_norm = normalize_rel_path(Path::new(&new_relative_path));

    let mut state = load_workspace_state(&root);
    if let Some(status) = state.notes.remove(&old_norm) {
        state.notes.insert(new_norm.clone(), status);
        save_workspace_state(&root, &state)?;
    }
    crate::embeddings::rename_note_embedding(&root, &old_norm, &new_norm)?;
    Ok(new_norm)
}

#[tauri::command]
pub async fn delete_directory(root_path: String, relative_path: String) -> Result<(), String> {
    let root = PathBuf::from(&root_path);
    let normalized = normalize_rel_path(Path::new(&relative_path));
    if normalized.is_empty() {
        return Err("Impossible de supprimer le dossier racine.".to_string());
    }
    let full_path = resolve_safe_path(&root, &normalized)?;
    if full_path.exists() {
        if !full_path.is_dir() {
            return Err("La cible n'est pas un dossier valide.".to_string());
        }
        let path_to_trash = full_path.clone();
        tokio::task::spawn_blocking(move || trash::delete(&path_to_trash))
            .await
            .map_err(|e| format!("Erreur interne lors de la mise à la corbeille : {e}"))?
            .map_err(|e| format!("Impossible de déplacer le dossier vers la corbeille : {e}"))?;
    }

    let prefix = format!("{normalized}/");
    let mut state = load_workspace_state(&root);
    let before = state.notes.len();
    state
        .notes
        .retain(|k, _| k != &normalized && !k.starts_with(&prefix));
    if state.notes.len() != before {
        save_workspace_state(&root, &state)?;
    }
    crate::embeddings::remove_embeddings_for_dir(&root, &normalized)?;
    Ok(())
}

#[tauri::command]
pub async fn create_directory(root_path: String, relative_path: String) -> Result<String, String> {
    let root = PathBuf::from(&root_path);
    let normalized = normalize_rel_path(Path::new(&relative_path));
    if normalized.is_empty() {
        return Err("Nom de dossier invalide.".to_string());
    }
    let full_path = resolve_safe_path(&root, &normalized)?;
    if full_path.exists() {
        return Err("Un fichier ou dossier avec ce nom existe déjà.".to_string());
    }
    tokio::fs::create_dir_all(&full_path)
        .await
        .map_err(|e| format!("Impossible de créer le dossier : {e}"))?;
    Ok(normalized)
}

#[tauri::command]
pub async fn rename_directory(
    root_path: String,
    old_relative_path: String,
    new_relative_path: String,
) -> Result<String, String> {
    let root = PathBuf::from(&root_path);
    let old_norm = normalize_rel_path(Path::new(&old_relative_path));
    let new_norm = normalize_rel_path(Path::new(&new_relative_path));
    if old_norm.is_empty() || new_norm.is_empty() {
        return Err("Chemin de dossier invalide.".to_string());
    }

    let old_full = resolve_safe_path(&root, &old_norm)?;
    let new_full = resolve_safe_path(&root, &new_norm)?;
    if !old_full.is_dir() {
        return Err("Le dossier source est introuvable.".to_string());
    }
    if old_full == new_full {
        return Ok(new_norm);
    }
    if new_full.exists() {
        return Err("Un fichier ou dossier avec ce nom existe déjà.".to_string());
    }

    tokio::fs::rename(&old_full, &new_full)
        .await
        .map_err(|e| format!("Impossible de renommer le dossier : {e}"))?;

    let prefix = format!("{old_norm}/");
    let mut state = load_workspace_state(&root);
    let mut next_notes = HashMap::new();
    let mut changed = false;
    for (k, v) in state.notes.drain() {
        if let Some(rest) = k.strip_prefix(&prefix) {
            next_notes.insert(format!("{new_norm}/{rest}"), v);
            changed = true;
        } else if k == old_norm {
            next_notes.insert(new_norm.clone(), v);
            changed = true;
        } else {
            next_notes.insert(k, v);
        }
    }
    state.notes = next_notes;
    if changed {
        save_workspace_state(&root, &state)?;
    }

    crate::embeddings::rename_embeddings_for_dir(&root, &old_norm, &new_norm)?;
    Ok(new_norm)
}
