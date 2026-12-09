use reqwest::Client;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const STATE_DIR: &str = ".minmark";
const STATE_FILE: &str = "state.json";
const RAG_DB_FILE: &str = "rag.db";
const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

const TARGET_CHUNK_CHARS: usize = 550;
const MAX_CHUNK_CHARS: usize = 750;
const CHUNK_OVERLAP_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StoredStatus {
    Active,
    Idle,
}

#[derive(Debug, Deserialize, Default)]
struct StoredWorkspaceState {
    notes: HashMap<String, StoredStatus>,
}

#[derive(Debug, Clone)]
pub struct StructuredChunk {
    pub heading_path: String,
    pub raw_text: String,
    pub embed_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingSearchHit {
    pub path: String,
    pub heading_path: String,
    pub text: String,
    pub expanded_text: String,
    pub score: f32,
    pub match_type: String,
}

#[derive(Debug, Serialize)]
struct OllamaEmbedRequest {
    model: String,
    input: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaEmbedResponse {
    embeddings: Vec<Vec<f32>>,
}

#[derive(Debug, Serialize)]
struct OllamaChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Serialize)]
struct OllamaRerankRequest {
    model: String,
    messages: Vec<OllamaChatMessage>,
    stream: bool,
    format: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaRerankResponse {
    message: Option<OllamaChatMessageResp>,
}

#[derive(Debug, Deserialize)]
struct OllamaChatMessageResp {
    content: String,
}

#[derive(Debug, Deserialize)]
struct RerankItem {
    id: usize,
    score: f32,
}

fn normalize_base_url(base_url: Option<String>) -> String {
    match base_url {
        Some(url) if !url.trim().is_empty() => url.trim().trim_end_matches('/').to_string(),
        _ => DEFAULT_OLLAMA_URL.to_string(),
    }
}

fn normalize_rel_path(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(os_str) => Some(os_str.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn resolve_safe_path(root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    let rel = Path::new(relative_path);
    for component in rel.components() {
        if matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err("Chemin relatif invalide".to_string());
        }
    }
    Ok(root.join(rel))
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Hash FNV-1a 64 bits déterministe pour détecter les modifications de contenu.
fn fnv1a_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn encode_vector(v: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(v.len() * 4);
    for &f in v {
        bytes.extend_from_slice(&f.to_le_bytes());
    }
    bytes
}

fn decode_vector(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn open_rag_db(root: &Path) -> Result<Connection, String> {
    let dir = root.join(STATE_DIR);
    fs::create_dir_all(&dir).map_err(|e| format!("Impossible de créer .minmark : {e}"))?;
    let db_path = dir.join(RAG_DB_FILE);
    let conn = Connection::open(&db_path)
        .map_err(|e| format!("Impossible d'ouvrir rag.db : {e}"))?;

    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         CREATE TABLE IF NOT EXISTS notes_index (
             path TEXT PRIMARY KEY,
             model TEXT NOT NULL,
             content_hash TEXT NOT NULL,
             updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS chunks (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             note_path TEXT NOT NULL,
             chunk_index INTEGER NOT NULL,
             heading_path TEXT NOT NULL,
             raw_text TEXT NOT NULL,
             embed_text TEXT NOT NULL,
             vector BLOB NOT NULL,
             UNIQUE(note_path, chunk_index)
         );
         CREATE INDEX IF NOT EXISTS idx_chunks_note_path ON chunks(note_path);
         CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
             chunk_id UNINDEXED,
             note_path,
             heading_path,
             raw_text,
             tokenize = 'unicode61 remove_diacritics 2'
         );",
    )
    .map_err(|e| format!("Erreur d'initialisation du schéma rag.db : {e}"))?;

    Ok(conn)
}

fn open_rag_db_if_exists(root: &Path) -> Result<Option<Connection>, String> {
    let db_path = root.join(STATE_DIR).join(RAG_DB_FILE);
    if !db_path.exists() {
        return Ok(None);
    }
    open_rag_db(root).map(Some)
}

fn delete_note_from_conn(conn: &mut Connection, note_path: &str) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("Erreur transaction SQLite : {e}"))?;
    tx.execute(
        "DELETE FROM chunks_fts WHERE chunk_id IN (SELECT id FROM chunks WHERE note_path = ?1)",
        params![note_path],
    )
    .map_err(|e| format!("Erreur suppression FTS : {e}"))?;
    tx.execute("DELETE FROM chunks WHERE note_path = ?1", params![note_path])
        .map_err(|e| format!("Erreur suppression chunks : {e}"))?;
    tx.execute("DELETE FROM notes_index WHERE path = ?1", params![note_path])
        .map_err(|e| format!("Erreur suppression notes_index : {e}"))?;
    tx.commit()
        .map_err(|e| format!("Erreur commit SQLite : {e}"))?;
    Ok(())
}

pub fn remove_note_embedding(root: &Path, relative_path: &str) -> Result<(), String> {
    let Some(mut conn) = open_rag_db_if_exists(root)? else {
        return Ok(());
    };
    let rel_norm = normalize_rel_path(Path::new(relative_path));
    delete_note_from_conn(&mut conn, &rel_norm)
}

pub fn rename_note_embedding(root: &Path, old_path: &str, new_path: &str) -> Result<(), String> {
    let Some(mut conn) = open_rag_db_if_exists(root)? else {
        return Ok(());
    };
    let old_norm = normalize_rel_path(Path::new(old_path));
    let new_norm = normalize_rel_path(Path::new(new_path));

    let tx = conn
        .transaction()
        .map_err(|e| format!("Erreur transaction SQLite : {e}"))?;
    tx.execute(
        "UPDATE notes_index SET path = ?2 WHERE path = ?1",
        params![old_norm, new_norm],
    )
    .map_err(|e| format!("Erreur renommage notes_index : {e}"))?;
    tx.execute(
        "UPDATE chunks SET note_path = ?2 WHERE note_path = ?1",
        params![old_norm, new_norm],
    )
    .map_err(|e| format!("Erreur renommage chunks : {e}"))?;
    tx.execute(
        "UPDATE chunks_fts SET note_path = ?2 WHERE note_path = ?1",
        params![old_norm, new_norm],
    )
    .map_err(|e| format!("Erreur renommage FTS : {e}"))?;
    tx.commit()
        .map_err(|e| format!("Erreur commit SQLite : {e}"))?;
    Ok(())
}

pub fn remove_embeddings_for_dir(root: &Path, dir_path: &str) -> Result<(), String> {
    let Some(mut conn) = open_rag_db_if_exists(root)? else {
        return Ok(());
    };
    let dir_norm = normalize_rel_path(Path::new(dir_path));
    let like_pattern = format!("{dir_norm}/%");

    let tx = conn
        .transaction()
        .map_err(|e| format!("Erreur transaction SQLite : {e}"))?;
    tx.execute(
        "DELETE FROM chunks_fts WHERE chunk_id IN (SELECT id FROM chunks WHERE note_path = ?1 OR note_path LIKE ?2)",
        params![dir_norm, like_pattern],
    )
    .map_err(|e| format!("Erreur suppression FTS dossier : {e}"))?;
    tx.execute(
        "DELETE FROM chunks WHERE note_path = ?1 OR note_path LIKE ?2",
        params![dir_norm, like_pattern],
    )
    .map_err(|e| format!("Erreur suppression chunks dossier : {e}"))?;
    tx.execute(
        "DELETE FROM notes_index WHERE path = ?1 OR path LIKE ?2",
        params![dir_norm, like_pattern],
    )
    .map_err(|e| format!("Erreur suppression notes_index dossier : {e}"))?;
    tx.commit()
        .map_err(|e| format!("Erreur commit SQLite : {e}"))?;
    Ok(())
}

pub fn rename_embeddings_for_dir(
    root: &Path,
    old_dir: &str,
    new_dir: &str,
) -> Result<(), String> {
    let Some(mut conn) = open_rag_db_if_exists(root)? else {
        return Ok(());
    };
    let old_norm = normalize_rel_path(Path::new(old_dir));
    let new_norm = normalize_rel_path(Path::new(new_dir));
    let prefix = format!("{old_norm}/");
    let like_pattern = format!("{old_norm}/%");

    let paths: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT path FROM notes_index WHERE path = ?1 OR path LIKE ?2")
            .map_err(|e| format!("Erreur lecture notes_index : {e}"))?;
        let rows = stmt
            .query_map(params![old_norm, like_pattern], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Erreur query_map : {e}"))?;
        rows.filter_map(Result::ok).collect()
    };

    if paths.is_empty() {
        return Ok(());
    }

    let tx = conn
        .transaction()
        .map_err(|e| format!("Erreur transaction SQLite : {e}"))?;
    for old_p in paths {
        let new_p = if let Some(rest) = old_p.strip_prefix(&prefix) {
            format!("{new_norm}/{rest}")
        } else if old_p == old_norm {
            new_norm.clone()
        } else {
            continue;
        };
        tx.execute(
            "UPDATE notes_index SET path = ?2 WHERE path = ?1",
            params![old_p, new_p],
        )
        .map_err(|e| format!("Erreur update notes_index : {e}"))?;
        tx.execute(
            "UPDATE chunks SET note_path = ?2 WHERE note_path = ?1",
            params![old_p, new_p],
        )
        .map_err(|e| format!("Erreur update chunks : {e}"))?;
        tx.execute(
            "UPDATE chunks_fts SET note_path = ?2 WHERE note_path = ?1",
            params![old_p, new_p],
        )
        .map_err(|e| format!("Erreur update FTS : {e}"))?;
    }
    tx.commit()
        .map_err(|e| format!("Erreur commit SQLite : {e}"))?;
    Ok(())
}

/// Extrait un éventuel frontmatter YAML en tête de note (retourne (tags_str, body)).
fn extract_frontmatter(content: &str) -> (Option<String>, &str) {
    let trimmed = content.trim_start_matches('\u{feff}');
    if !trimmed.starts_with("---\n") && !trimmed.starts_with("---\r\n") {
        return (None, content);
    }
    let after_open = if let Some(rest) = trimmed.strip_prefix("---\r\n") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("---\n") {
        rest
    } else {
        return (None, content);
    };

    if let Some(end_idx) = after_open.find("\n---") {
        let yaml_block = &after_open[..end_idx];
        let rest_start = end_idx + 4;
        let body = after_open[rest_start..].trim_start_matches(['\r', '\n']);
        let mut meta_parts = Vec::new();
        for line in yaml_block.lines() {
            let l = line.trim();
            if l.starts_with("tags:") || l.starts_with("title:") || l.starts_with("category:") {
                meta_parts.push(l.to_string());
            }
        }
        let meta = if meta_parts.is_empty() {
            None
        } else {
            Some(meta_parts.join(" | "))
        };
        return (meta, body);
    }
    (None, content)
}

/// Parse un titre Markdown ATX (# Titre) et retourne (niveau, texte).
fn parse_atx_heading(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        return None;
    }
    Some((hashes, title.to_string()))
}

/// Découpe un texte trop long sur des limites de phrases ou de mots.
fn split_oversized_text(text: &str, max_chars: usize, overlap_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return vec![text.trim().to_string()];
    }

    let mut parts = Vec::new();
    let mut start = 0;

    while start < chars.len() {
        let hard_end = (start + max_chars).min(chars.len());
        if hard_end == chars.len() {
            let slice: String = chars[start..hard_end].iter().collect();
            let trimmed = slice.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
            }
            break;
        }

        // Cherche une fin de phrase ou saut de ligne dans la seconde moitié de la fenêtre
        let min_split = start + (max_chars / 2);
        let mut split_at = None;
        for i in (min_split..hard_end).rev() {
            let c = chars[i];
            if c == '\n' {
                split_at = Some(i + 1);
                break;
            }
            if (c == '.' || c == '!' || c == '?')
                && i + 1 < chars.len()
                && chars[i + 1].is_whitespace()
            {
                split_at = Some(i + 1);
                break;
            }
        }
        // Sinon coupe sur un espace
        if split_at.is_none() {
            for i in (min_split..hard_end).rev() {
                if chars[i].is_whitespace() {
                    split_at = Some(i + 1);
                    break;
                }
            }
        }

        let end = split_at.unwrap_or(hard_end);
        let slice: String = chars[start..end].iter().collect();
        let trimmed = slice.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_string());
        }

        if end >= chars.len() {
            break;
        }
        let next_start = end.saturating_sub(overlap_chars);
        // Aligner next_start sur un début de mot
        let mut aligned = next_start;
        while aligned < end && aligned > start && !chars[aligned.saturating_sub(1)].is_whitespace()
        {
            aligned += 1;
        }
        start = if aligned > start && aligned < end {
            aligned
        } else {
            end
        };
    }

    parts
}

fn tail_overlap(text: &str, overlap_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= overlap_chars {
        return text.trim().to_string();
    }
    let mut start = chars.len() - overlap_chars;
    while start < chars.len() && !chars[start.saturating_sub(1)].is_whitespace() {
        start += 1;
    }
    let slice: String = chars[start..].iter().collect();
    slice.trim().to_string()
}

/// Découpe une note Markdown en chunks structurés avec hiérarchie de titres et overlap.
pub fn chunk_markdown_structured(relative_path: &str, content: &str) -> Vec<StructuredChunk> {
    let note_title = Path::new(relative_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| relative_path.to_string());

    let (frontmatter_meta, body) = extract_frontmatter(content);

    // Regroupe le contenu en sections (heading_path, blocks)
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    let mut heading_stack: Vec<(usize, String)> = Vec::new();
    let mut current_block = String::new();
    let mut current_blocks: Vec<String> = Vec::new();
    let mut in_code_fence = false;

    let format_heading_path = |stack: &[(usize, String)]| -> String {
        if stack.is_empty() {
            note_title.clone()
        } else {
            let titles: Vec<&str> = stack.iter().map(|(_, t)| t.as_str()).collect();
            if titles[0].eq_ignore_ascii_case(&note_title) {
                titles.join(" > ")
            } else {
                format!("{note_title} > {}", titles.join(" > "))
            }
        }
    };

    for line in body.lines() {
        let trimmed_start = line.trim_start();
        if trimmed_start.starts_with("```") || trimmed_start.starts_with("~~~") {
            in_code_fence = !in_code_fence;
            if !current_block.is_empty() {
                current_block.push('\n');
            }
            current_block.push_str(line);
            continue;
        }

        if !in_code_fence {
            if let Some((level, title)) = parse_atx_heading(line) {
                if !current_block.trim().is_empty() {
                    current_blocks.push(current_block.trim().to_string());
                    current_block.clear();
                }
                if !current_blocks.is_empty() {
                    sections.push((format_heading_path(&heading_stack), current_blocks));
                    current_blocks = Vec::new();
                }
                while let Some(&(top_lvl, _)) = heading_stack.last() {
                    if top_lvl >= level {
                        heading_stack.pop();
                    } else {
                        break;
                    }
                }
                heading_stack.push((level, title));
                current_block.push_str(line.trim());
                continue;
            }

            if line.trim().is_empty() {
                if !current_block.trim().is_empty() {
                    current_blocks.push(current_block.trim().to_string());
                    current_block.clear();
                }
                continue;
            }
        }

        if !current_block.is_empty() {
            current_block.push('\n');
        }
        current_block.push_str(line);
    }

    if !current_block.trim().is_empty() {
        current_blocks.push(current_block.trim().to_string());
    }
    if !current_blocks.is_empty() {
        sections.push((format_heading_path(&heading_stack), current_blocks));
    }

    let mut result = Vec::new();
    let meta_line = frontmatter_meta
        .as_deref()
        .map(|m| format!("Métadonnées : {m}\n"))
        .unwrap_or_default();

    for (heading_path, blocks) in sections {
        let mut section_chunks: Vec<String> = Vec::new();
        let mut current = String::new();

        for block in blocks {
            let block_chars = block.chars().count();
            if block_chars > MAX_CHUNK_CHARS {
                if !current.trim().is_empty() {
                    section_chunks.push(current.trim().to_string());
                    current.clear();
                }
                let split_parts =
                    split_oversized_text(&block, TARGET_CHUNK_CHARS, CHUNK_OVERLAP_CHARS);
                section_chunks.extend(split_parts);
                continue;
            }

            let current_chars = current.chars().count();
            if !current.is_empty() && current_chars + block_chars + 2 > TARGET_CHUNK_CHARS {
                let finalized = current.trim().to_string();
                let overlap = tail_overlap(&finalized, CHUNK_OVERLAP_CHARS);
                section_chunks.push(finalized);
                current.clear();
                if !overlap.is_empty() && overlap.chars().count() + block_chars + 2 <= MAX_CHUNK_CHARS
                {
                    current.push_str(&overlap);
                }
            }

            if !current.is_empty() {
                current.push_str("\n\n");
            }
            current.push_str(&block);
        }

        if !current.trim().is_empty() {
            section_chunks.push(current.trim().to_string());
        }

        for raw_text in section_chunks {
            let embed_text = format!(
                "Document : {relative_path}\nSection : {heading_path}\n{meta_line}\n{raw_text}"
            );
            result.push(StructuredChunk {
                heading_path: heading_path.clone(),
                raw_text,
                embed_text,
            });
        }
    }

    result
}

fn load_active_note_paths(root: &Path) -> Vec<String> {
    let state_path = root.join(STATE_DIR).join(STATE_FILE);
    let state: StoredWorkspaceState = match fs::read_to_string(state_path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => StoredWorkspaceState::default(),
    };
    state
        .notes
        .into_iter()
        .filter_map(|(path, status)| {
            if status == StoredStatus::Active {
                Some(normalize_rel_path(Path::new(&path)))
            } else {
                None
            }
        })
        .collect()
}

async fn request_ollama_embeddings(
    base_url: &str,
    model: &str,
    inputs: Vec<String>,
) -> Result<Vec<Vec<f32>>, String> {
    if inputs.is_empty() {
        return Ok(Vec::new());
    }

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| format!("Erreur client HTTP : {e}"))?;

    let url = format!("{base_url}/api/embed");
    let resp = client
        .post(&url)
        .json(&OllamaEmbedRequest {
            model: model.to_string(),
            input: inputs,
        })
        .send()
        .await
        .map_err(|e| format!("Ollama injoignable sur {base_url} pour l'embedding : {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Erreur d'embedding Ollama ({status}) : {body}"));
    }

    let parsed: OllamaEmbedResponse = resp
        .json()
        .await
        .map_err(|e| format!("Réponse JSON d'embedding invalide : {e}"))?;

    Ok(parsed.embeddings)
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut norm_a = 0.0f32;
    let mut norm_b = 0.0f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom == 0.0 {
        0.0
    } else {
        dot / denom
    }
}

async fn index_note_if_needed(
    root: &Path,
    rel_norm: &str,
    base_url: &str,
    embedding_model: &str,
    force: bool,
) -> Result<usize, String> {
    let full_path = resolve_safe_path(root, rel_norm)?;
    let content = tokio::fs::read_to_string(&full_path)
        .await
        .map_err(|e| format!("Impossible de lire la note {rel_norm} : {e}"))?;
    let content_hash = fnv1a_hash(&content);

    if !force {
        let conn = open_rag_db(root)?;
        let existing: Option<(String, String)> = conn
            .query_row(
                "SELECT model, content_hash FROM notes_index WHERE path = ?1",
                params![rel_norm],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Erreur lecture notes_index : {e}"))?;

        if let Some((model, hash)) = existing {
            if model == embedding_model && hash == content_hash {
                let count: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM chunks WHERE note_path = ?1",
                        params![rel_norm],
                        |row| row.get(0),
                    )
                    .unwrap_or(0);
                return Ok(count as usize);
            }
        }
    }

    let structured = chunk_markdown_structured(rel_norm, &content);
    let embed_inputs: Vec<String> = structured.iter().map(|c| c.embed_text.clone()).collect();
    let vectors = request_ollama_embeddings(base_url, embedding_model, embed_inputs).await?;

    if vectors.len() != structured.len() {
        return Err("Nombre de vecteurs retournés par Ollama incohérent.".to_string());
    }

    let mut conn = open_rag_db(root)?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Erreur transaction SQLite : {e}"))?;

    tx.execute(
        "DELETE FROM chunks_fts WHERE chunk_id IN (SELECT id FROM chunks WHERE note_path = ?1)",
        params![rel_norm],
    )
    .map_err(|e| format!("Erreur suppression FTS : {e}"))?;
    tx.execute("DELETE FROM chunks WHERE note_path = ?1", params![rel_norm])
        .map_err(|e| format!("Erreur suppression chunks : {e}"))?;

    let count = structured.len();
    for (idx, (chunk, vec)) in structured.into_iter().zip(vectors).enumerate() {
        let blob = encode_vector(&vec);
        tx.execute(
            "INSERT INTO chunks (note_path, chunk_index, heading_path, raw_text, embed_text, vector)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                rel_norm,
                idx as i64,
                chunk.heading_path,
                chunk.raw_text,
                chunk.embed_text,
                blob
            ],
        )
        .map_err(|e| format!("Erreur insertion chunk : {e}"))?;
        let chunk_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO chunks_fts (chunk_id, note_path, heading_path, raw_text)
             VALUES (?1, ?2, ?3, ?4)",
            params![chunk_id, rel_norm, chunk.heading_path, chunk.raw_text],
        )
        .map_err(|e| format!("Erreur insertion FTS : {e}"))?;
    }

    tx.execute(
        "INSERT INTO notes_index (path, model, content_hash, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(path) DO UPDATE SET
             model = excluded.model,
             content_hash = excluded.content_hash,
             updated_at = excluded.updated_at",
        params![rel_norm, embedding_model, content_hash, now_unix_secs()],
    )
    .map_err(|e| format!("Erreur mise à jour notes_index : {e}"))?;

    tx.commit()
        .map_err(|e| format!("Erreur commit SQLite : {e}"))?;

    Ok(count)
}

#[tauri::command]
pub async fn ensure_note_embedded(
    root_path: String,
    relative_path: String,
    base_url: Option<String>,
    embedding_model: String,
    force_reindex: Option<bool>,
) -> Result<usize, String> {
    let root = PathBuf::from(&root_path);
    let rel_norm = normalize_rel_path(Path::new(&relative_path));
    let base = normalize_base_url(base_url);
    index_note_if_needed(
        &root,
        &rel_norm,
        &base,
        &embedding_model,
        force_reindex.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn sync_active_embeddings(
    root_path: String,
    base_url: Option<String>,
    embedding_model: String,
) -> Result<usize, String> {
    let root = PathBuf::from(&root_path);
    let active_paths = load_active_note_paths(&root);
    let base = normalize_base_url(base_url);
    let mut synced = 0usize;
    for rel_path in active_paths {
        if resolve_safe_path(&root, &rel_path)
            .map(|p| p.exists())
            .unwrap_or(false)
        {
            index_note_if_needed(&root, &rel_path, &base, &embedding_model, false).await?;
            synced += 1;
        }
    }
    Ok(synced)
}

/// Construit une requête FTS5 sûre (mots séparés par OR) à partir de la question utilisateur.
fn build_fts_query(query: &str) -> Option<String> {
    const STOPWORDS: &[&str] = &[
        "le", "la", "les", "un", "une", "des", "du", "de", "d", "et", "ou", "en", "dans", "sur",
        "pour", "par", "avec", "sans", "ce", "cet", "cette", "ces", "qui", "que", "quoi", "dont",
        "où", "est", "sont", "être", "avoir", "ai", "as", "a", "avons", "avez", "ont", "fait",
        "faire", "plus", "moins", "très", "tout", "tous", "toute", "toutes", "mon", "ma", "mes",
        "ton", "ta", "tes", "son", "sa", "ses", "nos", "vos", "leur", "leurs", "je", "tu", "il",
        "elle", "on", "nous", "vous", "ils", "elles", "me", "te", "se", "ne", "pas", "comment",
        "pourquoi", "quand", "quel", "quelle", "quels", "quelles", "the", "and", "for", "with",
    ];

    let mut terms = Vec::new();
    let mut seen = HashSet::new();

    for token in query.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-') {
        let cleaned = token.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if cleaned.chars().count() < 2 {
            continue;
        }
        if STOPWORDS.contains(&cleaned.as_str()) {
            continue;
        }
        if seen.insert(cleaned.clone()) {
            // Échappe les guillemets et entoure pour éviter les erreurs de syntaxe FTS5 (ex: "-")
            let escaped = cleaned.replace('"', "");
            terms.push(format!("\"{escaped}\""));
        }
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" OR "))
    }
}

struct LoadedChunk {
    id: i64,
    note_path: String,
    chunk_index: i64,
    heading_path: String,
    raw_text: String,
    vector: Vec<f32>,
}

struct RankedCandidate {
    idx: usize,
    vec_score: f32,
    vec_rank: Option<usize>,
    lex_rank: Option<usize>,
    rrf_score: f32,
    final_score: f32,
}

async fn llm_rerank_candidates(
    base_url: &str,
    chat_model: &str,
    query: &str,
    candidates: &[(&LoadedChunk, f32)],
) -> Option<HashMap<usize, f32>> {
    if candidates.is_empty() {
        return None;
    }

    let mut passages = String::new();
    for (i, (chunk, _)) in candidates.iter().enumerate() {
        let snippet: String = chunk.raw_text.chars().take(380).collect();
        passages.push_str(&format!(
            "[ID {i}] ({} > {})\n{}\n\n",
            chunk.note_path, chunk.heading_path, snippet
        ));
    }

    let prompt = format!(
        "Évalue la pertinence de chaque extrait par rapport à la question.\n\
         Question : {query}\n\n\
         Extraits :\n{passages}\
         Réponds UNIQUEMENT avec un tableau JSON valide de la forme \
         [{{\"id\": 0, \"score\": 8}}, ...] avec un score entier de 0 (hors-sujet) à 10 (réponse directe)."
    );

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;

    let resp = client
        .post(format!("{base_url}/api/chat"))
        .json(&OllamaRerankRequest {
            model: chat_model.to_string(),
            messages: vec![OllamaChatMessage {
                role: "user".to_string(),
                content: prompt,
            }],
            stream: false,
            format: Some("json".to_string()),
        })
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let parsed: OllamaRerankResponse = resp.json().await.ok()?;
    let content = parsed.message?.content;

    // Essaie de parser directement ou d'extraire [...]
    let items: Vec<RerankItem> = serde_json::from_str::<Vec<RerankItem>>(&content)
        .ok()
        .or_else(|| {
            let start = content.find('[')?;
            let end = content.rfind(']')?;
            serde_json::from_str::<Vec<RerankItem>>(&content[start..=end]).ok()
        })?;

    let mut map = HashMap::new();
    for item in items {
        map.insert(item.id, item.score.clamp(0.0, 10.0) / 10.0);
    }
    if map.is_empty() {
        None
    } else {
        Some(map)
    }
}

fn fetch_expanded_context(conn: &Connection, note_path: &str, chunk_index: i64, center_raw: &str) -> String {
    let prev: Option<String> = conn
        .query_row(
            "SELECT raw_text FROM chunks WHERE note_path = ?1 AND chunk_index = ?2",
            params![note_path, chunk_index - 1],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);

    let next: Option<String> = conn
        .query_row(
            "SELECT raw_text FROM chunks WHERE note_path = ?1 AND chunk_index = ?2",
            params![note_path, chunk_index + 1],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);

    let mut parts = Vec::new();
    if let Some(p) = prev {
        let p_trimmed = p.trim();
        if !p_trimmed.is_empty() {
            parts.push(p_trimmed.to_string());
        }
    }
    parts.push(center_raw.trim().to_string());
    if let Some(n) = next {
        let n_trimmed = n.trim();
        if !n_trimmed.is_empty() {
            parts.push(n_trimmed.to_string());
        }
    }
    parts.join("\n\n")
}

#[tauri::command]
pub async fn search_active_embeddings(
    root_path: String,
    query: String,
    base_url: Option<String>,
    embedding_model: String,
    chat_model: Option<String>,
    enable_rerank: Option<bool>,
    top_k: Option<usize>,
    min_score: Option<f32>,
    path_prefix: Option<String>,
) -> Result<Vec<EmbeddingSearchHit>, String> {
    let root = PathBuf::from(&root_path);
    let mut active_paths = load_active_note_paths(&root);

    if let Some(prefix_raw) = path_prefix.as_deref() {
        let prefix = normalize_rel_path(Path::new(prefix_raw));
        if !prefix.is_empty() {
            let folder_prefix = format!("{prefix}/");
            active_paths.retain(|p| p == &prefix || p.starts_with(&folder_prefix));
        }
    }

    if active_paths.is_empty() {
        return Ok(Vec::new());
    }

    let base = normalize_base_url(base_url);

    // Synchronisation incrémentale : garantit que toutes les notes Active ciblées sont à jour pour ce modèle
    for rel_path in &active_paths {
        if resolve_safe_path(&root, rel_path)
            .map(|p| p.exists())
            .unwrap_or(false)
        {
            index_note_if_needed(&root, rel_path, &base, &embedding_model, false).await?;
        }
    }

    let active_set: HashSet<String> = active_paths.iter().cloned().collect();

    // 1. Embedding de la requête
    let query_vectors =
        request_ollama_embeddings(&base, &embedding_model, vec![query.clone()]).await?;
    let query_vec = match query_vectors.into_iter().next() {
        Some(v) => v,
        None => return Ok(Vec::new()),
    };

    // 2. Chargement des chunks actifs depuis SQLite + recherche FTS5
    let (chunks, lex_ranks) = {
        let conn = open_rag_db(&root)?;
        let mut loaded = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT c.id, c.note_path, c.chunk_index, c.heading_path, c.raw_text, c.vector
                     FROM chunks c
                     JOIN notes_index n ON n.path = c.note_path
                     WHERE n.model = ?1",
                )
                .map_err(|e| format!("Erreur requête chunks : {e}"))?;
            let rows = stmt
                .query_map(params![embedding_model], |row| {
                    let blob: Vec<u8> = row.get(5)?;
                    Ok(LoadedChunk {
                        id: row.get(0)?,
                        note_path: row.get(1)?,
                        chunk_index: row.get(2)?,
                        heading_path: row.get(3)?,
                        raw_text: row.get(4)?,
                        vector: decode_vector(&blob),
                    })
                })
                .map_err(|e| format!("Erreur lecture chunks : {e}"))?;

            for r in rows.flatten() {
                if active_set.contains(&r.note_path) {
                    loaded.push(r);
                }
            }
        }

        let mut fts_ranks: HashMap<i64, usize> = HashMap::new();
        if let Some(fts_q) = build_fts_query(&query) {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT chunk_id, note_path, bm25(chunks_fts) AS rank_score
                 FROM chunks_fts
                 WHERE chunks_fts MATCH ?1
                 ORDER BY rank_score
                 LIMIT 50",
            ) {
                if let Ok(rows) = stmt.query_map(params![fts_q], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                }) {
                    let mut rank = 0usize;
                    for row in rows.flatten() {
                        if active_set.contains(&row.1) {
                            fts_ranks.insert(row.0, rank);
                            rank += 1;
                        }
                    }
                }
            }
        }

        (loaded, fts_ranks)
    };

    if chunks.is_empty() {
        return Ok(Vec::new());
    }

    // 3. Classement vectoriel
    let mut vec_scored: Vec<(usize, f32)> = chunks
        .iter()
        .enumerate()
        .map(|(i, c)| (i, cosine_similarity(&query_vec, &c.vector)))
        .collect();
    vec_scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let mut vec_ranks: HashMap<usize, usize> = HashMap::new();
    for (rank, &(idx, _)) in vec_scored.iter().take(40).enumerate() {
        vec_ranks.insert(idx, rank);
    }

    // 4. Fusion hybride RRF (Reciprocal Rank Fusion) + seuil minimum
    let score_threshold = min_score.unwrap_or(0.25);
    let mut candidates: Vec<RankedCandidate> = Vec::new();
    const RRF_K: f32 = 60.0;

    for (idx, chunk) in chunks.iter().enumerate() {
        let vec_rank = vec_ranks.get(&idx).copied();
        let lex_rank = lex_ranks.get(&chunk.id).copied();
        if vec_rank.is_none() && lex_rank.is_none() {
            continue;
        }

        let vec_score = cosine_similarity(&query_vec, &chunk.vector);
        let passes_threshold =
            vec_score >= score_threshold || (lex_rank.is_some() && vec_score >= 0.12);
        if !passes_threshold {
            continue;
        }

        let rrf_vec = vec_rank.map(|r| 1.0 / (RRF_K + r as f32)).unwrap_or(0.0);
        let rrf_lex = lex_rank.map(|r| 0.85 / (RRF_K + r as f32)).unwrap_or(0.0);
        let rrf_score = rrf_vec + rrf_lex;

        candidates.push(RankedCandidate {
            idx,
            vec_score,
            vec_rank,
            lex_rank,
            rrf_score,
            final_score: rrf_score,
        });
    }

    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    candidates.sort_by(|a, b| {
        b.rrf_score
            .partial_cmp(&a.rrf_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // 5. Reranking LLM optionnel sur les top 12 candidats
    let rerank_enabled = enable_rerank.unwrap_or(false);
    if rerank_enabled {
        if let Some(model) = chat_model.as_deref().filter(|m| !m.trim().is_empty()) {
            let rerank_pool_len = candidates.len().min(12);
            if rerank_pool_len > 1 {
                let pool: Vec<(&LoadedChunk, f32)> = candidates[..rerank_pool_len]
                    .iter()
                    .map(|c| (&chunks[c.idx], c.rrf_score))
                    .collect();

                if let Some(llm_scores) = llm_rerank_candidates(&base, model, &query, &pool).await {
                    let max_rrf = candidates[0].rrf_score.max(1e-6);
                    for (pos, cand) in candidates[..rerank_pool_len].iter_mut().enumerate() {
                        if let Some(&llm_s) = llm_scores.get(&pos) {
                            let norm_rrf = cand.rrf_score / max_rrf;
                            cand.final_score = 0.65 * llm_s + 0.35 * norm_rrf;
                        }
                    }
                    candidates[..rerank_pool_len].sort_by(|a, b| {
                        b.final_score
                            .partial_cmp(&a.final_score)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                }
            }
        }
    }

    // Normalisation du score pour MMR & affichage
    let max_final = candidates
        .iter()
        .map(|c| c.final_score)
        .fold(0.0f32, f32::max)
        .max(1e-6);

    // 6. Diversification MMR (Maximal Marginal Relevance) + limite douce par note
    let k = top_k.unwrap_or(6).max(1);
    let lambda = 0.78f32;
    let mut selected: Vec<usize> = Vec::new();
    let mut per_note_counts: HashMap<&str, usize> = HashMap::new();
    let mut remaining: Vec<usize> = (0..candidates.len()).collect();

    while selected.len() < k && !remaining.is_empty() {
        let mut best_pos_in_remaining = 0;
        let mut best_mmr = f32::NEG_INFINITY;

        for (rem_pos, &cand_pos) in remaining.iter().enumerate() {
            let cand = &candidates[cand_pos];
            let note_path = chunks[cand.idx].note_path.as_str();
            let note_count = per_note_counts.get(note_path).copied().unwrap_or(0);

            let rel = cand.final_score / max_final;
            let max_sim = selected
                .iter()
                .map(|&sel_cand_pos| {
                    let sel_idx = candidates[sel_cand_pos].idx;
                    cosine_similarity(&chunks[cand.idx].vector, &chunks[sel_idx].vector)
                })
                .fold(0.0f32, f32::max);

            let note_penalty = if note_count >= 3 { 0.25 } else { 0.0 };
            let mmr = lambda * rel - (1.0 - lambda) * max_sim - note_penalty;

            if mmr > best_mmr {
                best_mmr = mmr;
                best_pos_in_remaining = rem_pos;
            }
        }

        let chosen_cand_pos = remaining.remove(best_pos_in_remaining);
        let chosen_note = chunks[candidates[chosen_cand_pos].idx].note_path.as_str();
        *per_note_counts.entry(chosen_note).or_insert(0) += 1;
        selected.push(chosen_cand_pos);
    }

    // 7. Expansion de fenêtre (chunks voisins) + construction des résultats
    let conn = open_rag_db(&root)?;
    let mut hits = Vec::with_capacity(selected.len());

    for cand_pos in selected {
        let cand = &candidates[cand_pos];
        let chunk = &chunks[cand.idx];
        let expanded_text =
            fetch_expanded_context(&conn, &chunk.note_path, chunk.chunk_index, &chunk.raw_text);

        let match_type = match (cand.vec_rank.is_some(), cand.lex_rank.is_some()) {
            (true, true) => "hybride",
            (true, false) => "sémantique",
            (false, true) => "mots-clés",
            (false, false) => "hybride",
        }
        .to_string();

        // Score affiché : combinaison lisible basée sur le cosinus et le boost hybride/rerank
        let display_score = if cand.lex_rank.is_some() {
            (cand.vec_score.max(0.35) + 0.15).min(0.99)
        } else {
            cand.vec_score.clamp(0.0, 0.99)
        };

        hits.push(EmbeddingSearchHit {
            path: chunk.note_path.clone(),
            heading_path: chunk.heading_path.clone(),
            text: chunk.raw_text.clone(),
            expanded_text,
            score: display_score,
            match_type,
        });
    }

    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chunk_markdown_structured_preserves_headings_and_frontmatter() {
        let md = "---\ntags: [rust, rag]\n---\n# Mon Projet\n\nIntro courte.\n\n## Architecture\n\nDétails techniques importants.";
        let chunks = chunk_markdown_structured("projets/alpha.md", md);
        assert!(chunks.len() >= 1);
        assert!(chunks.iter().any(|c| c.heading_path.contains("Architecture")));
        assert!(chunks[0].embed_text.contains("Document : projets/alpha.md"));
        assert!(chunks[0].embed_text.contains("tags: [rust, rag]"));
        assert!(!chunks[0].raw_text.contains("Document :"));
    }

    #[test]
    fn test_build_fts_query_filters_stopwords() {
        let q = build_fts_query("Quel est le budget du projet Alpha ?").unwrap();
        assert!(q.contains("\"budget\""));
        assert!(q.contains("\"projet\""));
        assert!(q.contains("\"alpha\""));
        assert!(!q.contains("\"le\""));
    }

    #[test]
    fn test_vector_roundtrip() {
        let orig = vec![0.125f32, -0.5, 1.0, 0.0];
        let encoded = encode_vector(&orig);
        let decoded = decode_vector(&encoded);
        assert_eq!(orig, decoded);
    }
}
