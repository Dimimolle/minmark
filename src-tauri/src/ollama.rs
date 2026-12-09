use futures_util::{future::join_all, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{ipc::Channel, State};

const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

fn normalize_base_url(base_url: Option<String>) -> String {
    match base_url {
        Some(url) if !url.trim().is_empty() => url.trim().trim_end_matches('/').to_string(),
        _ => DEFAULT_OLLAMA_URL.to_string(),
    }
}
const FRENCH_SYSTEM_RULE: &str =
    "Tu dois obligatoirement rédiger toutes tes réponses exclusivement en français.";

pub struct OllamaClientState {
    client: Client,
}

impl OllamaClientState {
    pub fn new() -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .expect("Échec d'initialisation du client HTTP Reqwest");
        Self { client }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "event", content = "data")]
pub enum OllamaStreamEvent {
    Chunk { content: String, done: bool },
    Error { message: String },
}

#[derive(Debug, Deserialize)]
struct OllamaTagEntry {
    name: String,
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    models: Vec<OllamaTagEntry>,
}

#[derive(Debug, Serialize)]
struct OllamaShowRequest<'a> {
    model: &'a str,
}

#[derive(Debug, Deserialize)]
struct OllamaShowResponse {
    capabilities: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaModelInfo {
    pub name: String,
    pub size: Option<u64>,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Serialize)]
struct OllamaChatRequest {
    model: String,
    messages: Vec<OllamaChatMessage>,
    stream: bool,
}

#[derive(Debug, Deserialize)]
struct OllamaChatStreamChunk {
    message: Option<OllamaChatMessageChunk>,
    done: bool,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaChatMessageChunk {
    content: String,
}

#[tauri::command]
pub async fn list_ollama_models(
    state: State<'_, OllamaClientState>,
    base_url: Option<String>,
) -> Result<Vec<OllamaModelInfo>, String> {
    let base = normalize_base_url(base_url);
    let url = format!("{base}/api/tags");
    let resp = state
        .client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Ollama injoignable sur {base} : {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Erreur HTTP Ollama : {}", resp.status()));
    }

    let parsed: OllamaTagsResponse = resp
        .json()
        .await
        .map_err(|e| format!("Réponse JSON Ollama invalide : {e}"))?;

    let show_url = format!("{base}/api/show");
    let client = &state.client;

    let futures = parsed.models.into_iter().map(|m| {
        let show_url = show_url.clone();
        async move {
            let capabilities = match client
                .post(&show_url)
                .json(&OllamaShowRequest { model: &m.name })
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => r
                    .json::<OllamaShowResponse>()
                    .await
                    .ok()
                    .and_then(|s| s.capabilities)
                    .unwrap_or_default(),
                _ => Vec::new(),
            };

            OllamaModelInfo {
                name: m.name,
                size: m.size,
                capabilities,
            }
        }
    });

    Ok(join_all(futures).await)
}

#[tauri::command]
pub async fn ollama_chat_stream(
    state: State<'_, OllamaClientState>,
    base_url: Option<String>,
    model: String,
    system_prompt: Option<String>,
    history: Option<Vec<OllamaChatMessage>>,
    user_prompt: String,
    on_event: Channel<OllamaStreamEvent>,
) -> Result<(), String> {
    let base = normalize_base_url(base_url);
    let full_system = match system_prompt {
        Some(custom) if !custom.trim().is_empty() => {
            format!("{FRENCH_SYSTEM_RULE}\n\n{custom}")
        }
        _ => FRENCH_SYSTEM_RULE.to_string(),
    };

    let mut messages = vec![OllamaChatMessage {
        role: "system".to_string(),
        content: full_system,
    }];
    if let Some(hist) = history {
        for msg in hist {
            if (msg.role == "user" || msg.role == "assistant") && !msg.content.trim().is_empty() {
                messages.push(msg);
            }
        }
    }
    messages.push(OllamaChatMessage {
        role: "user".to_string(),
        content: user_prompt,
    });

    let payload = OllamaChatRequest {
        model,
        messages,
        stream: true,
    };

    let url = format!("{base}/api/chat");
    let response = state
        .client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Impossible de contacter Ollama ({base}) : {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Erreur Ollama ({status}) : {body}"));
    }

    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();

    while let Some(chunk_res) = stream.next().await {
        let bytes = match chunk_res {
            Ok(b) => b,
            Err(e) => {
                let _ = on_event.send(OllamaStreamEvent::Error {
                    message: format!("Erreur de flux réseau : {e}"),
                });
                return Err(format!("Erreur de flux réseau : {e}"));
            }
        };

        buffer.extend_from_slice(&bytes);

        // Ollama renvoie du NDJSON (une ligne JSON terminée par '\n' par token/chunk)
        while let Some(newline_pos) = buffer.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buffer.drain(..=newline_pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            match serde_json::from_str::<OllamaChatStreamChunk>(trimmed) {
                Ok(parsed) => {
                    if let Some(err) = parsed.error {
                        let _ = on_event.send(OllamaStreamEvent::Error {
                            message: err.clone(),
                        });
                        return Err(err);
                    }
                    let text = parsed.message.map(|m| m.content).unwrap_or_default();
                    let _ = on_event.send(OllamaStreamEvent::Chunk {
                        content: text,
                        done: parsed.done,
                    });
                }
                Err(e) => {
                    let _ = on_event.send(OllamaStreamEvent::Error {
                        message: format!("Chunk JSON invalide : {e}"),
                    });
                }
            }
        }
    }

    Ok(())
}

#[derive(Debug, Deserialize)]
struct OllamaSingleChatResponse {
    message: Option<OllamaChatMessageChunk>,
}

#[tauri::command]
pub async fn rewrite_search_query(
    state: State<'_, OllamaClientState>,
    base_url: Option<String>,
    model: String,
    history: Vec<OllamaChatMessage>,
    question: String,
) -> Result<String, String> {
    if history.is_empty() {
        return Ok(question);
    }

    let base = normalize_base_url(base_url);
    let mut context_lines = String::new();
    for msg in history.iter().rev().take(6).rev() {
        let role_label = if msg.role == "user" {
            "Utilisateur"
        } else {
            "Assistant"
        };
        let snippet: String = msg.content.chars().take(280).collect();
        context_lines.push_str(&format!("{role_label} : {snippet}\n"));
    }

    let prompt = format!(
        "À partir de l'historique récent et de la nouvelle question, reformule la nouvelle question \
         en une requête de recherche autonome, concise et riche en mots-clés (en français), \
         sans répondre à la question.\n\n\
         Historique :\n{context_lines}\n\
         Nouvelle question : {question}\n\n\
         Renvoie UNIQUEMENT la requête reformulée sur une seule ligne, sans guillemets ni explication."
    );

    let payload = OllamaChatRequest {
        model,
        messages: vec![OllamaChatMessage {
            role: "user".to_string(),
            content: prompt,
        }],
        stream: false,
    };

    let resp = state
        .client
        .post(format!("{base}/api/chat"))
        .timeout(Duration::from_secs(12))
        .json(&payload)
        .send()
        .await;

    match resp {
        Ok(r) if r.status().is_success() => {
            if let Ok(parsed) = r.json::<OllamaSingleChatResponse>().await {
                if let Some(m) = parsed.message {
                    let rewritten = m.content.trim().trim_matches('"').trim().to_string();
                    if !rewritten.is_empty() {
                        return Ok(rewritten);
                    }
                }
            }
            Ok(question)
        }
        _ => Ok(question),
    }
}
