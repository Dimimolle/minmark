import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

export type NoteStatus = "active" | "idle";

export interface FileNode {
  name: string;
  path: string;
  isDir: boolean;
  status: NoteStatus | null;
  children: FileNode[];
}

export interface NoteContext {
  path: string;
  content: string;
}

export interface OllamaModelInfo {
  name: string;
  size?: number;
  capabilities?: string[];
}

export interface EmbeddingSearchHit {
  path: string;
  headingPath: string;
  text: string;
  expandedText: string;
  score: number;
  matchType: string;
}

export interface OllamaChatMessage {
  role: "user" | "assistant";
  content: string;
}

export type OllamaStreamEvent =
  | { event: "chunk"; data: { content: string; done: boolean } }
  | { event: "error"; data: { message: string } };

export async function pickRootDirectory(): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    title: "Ouvrir un dossier de notes Markdown",
  });
  return typeof selected === "string" ? selected : null;
}

export async function listNotesTree(rootPath: string): Promise<FileNode[]> {
  return invoke<FileNode[]>("list_notes_tree", { rootPath });
}

export async function readNote(rootPath: string, relativePath: string): Promise<string> {
  return invoke<string>("read_note", { rootPath, relativePath });
}

export async function writeNote(
  rootPath: string,
  relativePath: string,
  content: string
): Promise<void> {
  return invoke<void>("write_note", { rootPath, relativePath, content });
}

export async function setNoteStatus(
  rootPath: string,
  relativePath: string,
  status: NoteStatus
): Promise<void> {
  return invoke<void>("set_note_status", { rootPath, relativePath, status });
}

export async function deleteNote(rootPath: string, relativePath: string): Promise<void> {
  return invoke<void>("delete_note", { rootPath, relativePath });
}

export async function renameNote(
  rootPath: string,
  oldRelativePath: string,
  newRelativePath: string
): Promise<string> {
  return invoke<string>("rename_note", {
    rootPath,
    oldRelativePath,
    newRelativePath,
  });
}

export async function deleteDirectory(rootPath: string, relativePath: string): Promise<void> {
  return invoke<void>("delete_directory", { rootPath, relativePath });
}

export async function createDirectory(rootPath: string, relativePath: string): Promise<string> {
  return invoke<string>("create_directory", { rootPath, relativePath });
}

export async function renameDirectory(
  rootPath: string,
  oldRelativePath: string,
  newRelativePath: string
): Promise<string> {
  return invoke<string>("rename_directory", {
    rootPath,
    oldRelativePath,
    newRelativePath,
  });
}

export async function readActiveNotesContext(rootPath: string): Promise<NoteContext[]> {
  return invoke<NoteContext[]>("read_active_notes_context", { rootPath });
}

export async function listOllamaModels(baseUrl?: string): Promise<OllamaModelInfo[]> {
  return invoke<OllamaModelInfo[]>("list_ollama_models", { baseUrl: baseUrl ?? null });
}

export async function streamOllamaChat(params: {
  baseUrl?: string;
  model: string;
  systemPrompt?: string;
  history?: OllamaChatMessage[];
  userPrompt: string;
  onChunk: (chunk: string, done: boolean) => void;
  onError?: (message: string) => void;
}): Promise<string> {
  const onEvent = new Channel<OllamaStreamEvent>();
  let fullText = "";

  onEvent.onmessage = (msg) => {
    if (msg.event === "chunk") {
      fullText += msg.data.content;
      params.onChunk(msg.data.content, msg.data.done);
    } else if (msg.event === "error") {
      params.onError?.(msg.data.message);
    }
  };

  await invoke<void>("ollama_chat_stream", {
    baseUrl: params.baseUrl ?? null,
    model: params.model,
    systemPrompt: params.systemPrompt ?? null,
    history: params.history ?? null,
    userPrompt: params.userPrompt,
    onEvent,
  });

  return fullText;
}

export async function rewriteSearchQuery(params: {
  baseUrl?: string;
  model: string;
  history: OllamaChatMessage[];
  question: string;
}): Promise<string> {
  return invoke<string>("rewrite_search_query", {
    baseUrl: params.baseUrl ?? null,
    model: params.model,
    history: params.history,
    question: params.question,
  });
}

export async function ensureNoteEmbedded(params: {
  rootPath: string;
  relativePath: string;
  baseUrl?: string;
  embeddingModel: string;
  forceReindex?: boolean;
}): Promise<number> {
  return invoke<number>("ensure_note_embedded", {
    rootPath: params.rootPath,
    relativePath: params.relativePath,
    baseUrl: params.baseUrl ?? null,
    embeddingModel: params.embeddingModel,
    forceReindex: params.forceReindex ?? false,
  });
}

export async function syncActiveEmbeddings(params: {
  rootPath: string;
  baseUrl?: string;
  embeddingModel: string;
}): Promise<number> {
  return invoke<number>("sync_active_embeddings", {
    rootPath: params.rootPath,
    baseUrl: params.baseUrl ?? null,
    embeddingModel: params.embeddingModel,
  });
}

export async function searchActiveEmbeddings(params: {
  rootPath: string;
  query: string;
  baseUrl?: string;
  embeddingModel: string;
  chatModel?: string;
  enableRerank?: boolean;
  topK?: number;
  minScore?: number;
  pathPrefix?: string;
}): Promise<EmbeddingSearchHit[]> {
  return invoke<EmbeddingSearchHit[]>("search_active_embeddings", {
    rootPath: params.rootPath,
    query: params.query,
    baseUrl: params.baseUrl ?? null,
    embeddingModel: params.embeddingModel,
    chatModel: params.chatModel ?? null,
    enableRerank: params.enableRerank ?? false,
    topK: params.topK ?? 6,
    minScore: params.minScore ?? 0.25,
    pathPrefix: params.pathPrefix ?? null,
  });
}
