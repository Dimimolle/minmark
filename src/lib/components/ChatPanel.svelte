<script lang="ts">
  import { FileText, FolderOpen, Loader2, MessageSquare, Send, Trash2 } from "lucide-svelte";
  import {
    rewriteSearchQuery,
    searchActiveEmbeddings,
    streamOllamaChat,
    type EmbeddingSearchHit,
    type OllamaChatMessage,
  } from "../api/tauri";
  import { promptsStore } from "../stores/prompts.svelte";
  import { workspaceStore } from "../stores/workspace.svelte";

  interface ChatMessage {
    role: "user" | "assistant";
    content: string;
    scopeLabel?: string;
    rewrittenQuery?: string;
    sources?: EmbeddingSearchHit[];
  }

  let scope = $state<"current" | "active">("active");
  let selectedFolder = $state<string>("");
  let question = $state("");
  let messages = $state<ChatMessage[]>([]);
  let isStreaming = $state(false);
  let errorMsg = $state<string | null>(null);

  $effect(() => {
    const folders = workspaceStore.activeFolders;
    if (selectedFolder && !folders.includes(selectedFolder)) {
      selectedFolder = "";
    }
  });

  async function sendQuestion() {
    const q = question.trim();
    if (!q || isStreaming) return;
    if (!workspaceStore.rootPath) {
      errorMsg = "Ouvrez d'abord un dossier de notes.";
      return;
    }

    errorMsg = null;
    let contextBlock = "";
    let scopeLabel = "";
    let rewrittenQuery: string | undefined = undefined;
    let sources: EmbeddingSearchHit[] | undefined = undefined;

    const historyPayload: OllamaChatMessage[] = messages
      .filter((m) => m.content.trim().length > 0)
      .slice(-6)
      .map((m) => ({ role: m.role, content: m.content }));

    try {
      isStreaming = true;

      if (scope === "current") {
        if (!workspaceStore.activeNotePath) {
          errorMsg = "Aucune note n'est ouverte actuellement.";
          isStreaming = false;
          return;
        }
        scopeLabel = `Note : ${workspaceStore.activeNotePath}`;
        contextBlock = `=== NOTE : ${workspaceStore.activeNotePath} ===\n${workspaceStore.activeNoteContent}`;
      } else {
        let searchQuery = q;
        if (promptsStore.settings.ragEnableRewrite && historyPayload.length > 0) {
          const rewritten = await rewriteSearchQuery({
            baseUrl: promptsStore.settings.ollamaUrl,
            model: promptsStore.settings.model,
            history: historyPayload,
            question: q,
          });
          if (rewritten && rewritten !== q) {
            searchQuery = rewritten;
            rewrittenQuery = rewritten;
          }
        }

        const hits = await searchActiveEmbeddings({
          rootPath: workspaceStore.rootPath,
          query: searchQuery,
          baseUrl: promptsStore.settings.ollamaUrl,
          embeddingModel: promptsStore.settings.embeddingModel,
          chatModel: promptsStore.settings.model,
          enableRerank: promptsStore.settings.ragEnableRerank,
          topK: promptsStore.settings.ragTopK,
          minScore: promptsStore.settings.ragMinScore,
          pathPrefix: selectedFolder || undefined,
        });
        if (hits.length === 0) {
          errorMsg =
            "Aucun extrait pertinent trouvé dans les notes « Active » (vérifiez qu'au moins une note est Active ou abaissez le seuil de pertinence).";
          isStreaming = false;
          return;
        }
        sources = hits;
        const folderTag = selectedFolder ? ` · ${selectedFolder}/` : "";
        scopeLabel = `RAG Hybride${folderTag} · ${hits.length} extrait(s)`;
        contextBlock = hits
          .map(
            (h, idx) =>
              `=== EXTRAIT ${idx + 1} (${h.path} > ${h.headingPath} — ${h.matchType}, pertinence ${(h.score * 100).toFixed(0)}%) ===\n${h.expandedText}`
          )
          .join("\n\n");
      }

      messages = [
        ...messages,
        { role: "user", content: q, scopeLabel, rewrittenQuery },
        { role: "assistant", content: "", sources },
      ];
      const assistantIdx = messages.length - 1;
      question = "";

      const fullPrompt = `Voici le contexte des notes :\n\n${contextBlock}\n\nQuestion de l'utilisateur :\n${q}`;

      await streamOllamaChat({
        baseUrl: promptsStore.settings.ollamaUrl,
        model: promptsStore.settings.model,
        systemPrompt: promptsStore.settings.chatSystem,
        history: historyPayload,
        userPrompt: fullPrompt,
        onChunk: (chunk) => {
          messages[assistantIdx].content += chunk;
        },
        onError: (msg) => {
          errorMsg = msg;
        },
      });
    } catch (e) {
      errorMsg = String(e);
    } finally {
      isStreaming = false;
    }
  }
</script>

<aside class="flex h-full w-80 shrink-0 flex-col border-l border-zinc-800 bg-zinc-950">
  <div class="flex items-center justify-between border-b border-zinc-800 px-4 py-3">
    <div class="flex items-center gap-2 text-xs font-semibold text-zinc-200">
      <MessageSquare class="h-4 w-4 text-indigo-400" />
      <span>Recherche & Chat IA</span>
    </div>
    {#if messages.length > 0}
      <button
        type="button"
        title="Effacer la conversation"
        onclick={() => (messages = [])}
        class="rounded p-1 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-300"
      >
        <Trash2 class="h-3.5 w-3.5" />
      </button>
    {/if}
  </div>

  <!-- Sélecteur de portée du contexte -->
  <div class="border-b border-zinc-800/80 bg-zinc-900/40 px-3 py-2">
    <div class="grid grid-cols-2 gap-1 rounded-md bg-zinc-900 p-0.5 text-[11px]">
      <button
        type="button"
        onclick={() => (scope = "current")}
        class="rounded py-1 font-medium transition {scope === 'current'
          ? 'bg-zinc-800 text-zinc-100 shadow-sm'
          : 'text-zinc-400 hover:text-zinc-200'}"
      >
        Note ouverte
      </button>
      <button
        type="button"
        onclick={() => (scope = "active")}
        class="rounded py-1 font-medium transition {scope === 'active'
          ? 'bg-emerald-500/20 text-emerald-300 shadow-sm'
          : 'text-zinc-400 hover:text-zinc-200'}"
      >
        Notes Active (RAG)
      </button>
    </div>

    {#if scope === "active" && workspaceStore.activeFolders.length > 0}
      <div class="mt-2 flex items-center gap-1.5">
        <FolderOpen class="h-3.5 w-3.5 shrink-0 text-zinc-500" />
        <select
          bind:value={selectedFolder}
          class="w-full rounded border border-zinc-800 bg-zinc-900 px-2 py-1 text-[11px] text-zinc-300 outline-none focus:border-indigo-500"
        >
          <option value="">Tous les dossiers actifs</option>
          {#each workspaceStore.activeFolders as folder (folder)}
            <option value={folder}>{folder}/</option>
          {/each}
        </select>
      </div>
    {/if}

    <p class="mt-1.5 text-[10px] text-zinc-500">
      {scope === "current"
        ? "Interroge uniquement la note affichée."
        : `RAG hybride (${promptsStore.settings.embeddingModel}) sur les notes Active.`}
    </p>
  </div>

  <!-- Fil de messages -->
  <div class="flex-1 space-y-3 overflow-y-auto p-3">
    {#if messages.length === 0}
      <div class="rounded-lg border border-dashed border-zinc-800 p-4 text-center text-xs text-zinc-500">
        Posez une question en français sur vos notes. Le LLM local Ollama répondra en français.
      </div>
    {/if}

    {#each messages as msg, i (i)}
      <div
        class="rounded-lg px-3 py-2 text-xs leading-relaxed {msg.role === 'user'
          ? 'ml-4 bg-indigo-600/20 text-indigo-100'
          : 'mr-2 border border-zinc-800 bg-zinc-900 text-zinc-200'}"
      >
        {#if msg.scopeLabel}
          <div class="mb-1 text-[10px] font-medium text-indigo-300/80">{msg.scopeLabel}</div>
        {/if}
        {#if msg.rewrittenQuery}
          <div class="mb-1 text-[10px] italic text-zinc-400">
            Recherche : « {msg.rewrittenQuery} »
          </div>
        {/if}
        <div class="whitespace-pre-wrap">{msg.content || "..."}</div>

        {#if msg.sources && msg.sources.length > 0}
          <details class="mt-2.5 border-t border-zinc-800 pt-2">
            <summary
              class="cursor-pointer text-[10px] font-semibold uppercase tracking-wide text-zinc-400 hover:text-zinc-200"
            >
              Sources ({msg.sources.length})
            </summary>
            <ul class="mt-1.5 space-y-1.5">
              {#each msg.sources as src, idx (idx)}
                <li>
                  <button
                    type="button"
                    title="Ouvrir la note à cet extrait"
                    onclick={() => void workspaceStore.jumpToNoteSnippet(src.path, src.text)}
                    class="w-full cursor-pointer rounded border border-zinc-800/80 bg-zinc-950 p-2 text-left text-[11px] transition hover:border-indigo-500/60 hover:bg-zinc-900"
                  >
                    <div class="mb-0.5 flex items-center justify-between gap-2 text-indigo-300">
                      <span class="flex items-center gap-1 truncate font-medium">
                        <FileText class="h-3 w-3 shrink-0" />
                        {src.path}
                      </span>
                      <span class="shrink-0 text-[10px] text-emerald-400">
                        {src.matchType} · {(src.score * 100).toFixed(0)}%
                      </span>
                    </div>
                    {#if src.headingPath}
                      <div class="mb-1 truncate text-[10px] text-zinc-500">
                        {src.headingPath}
                      </div>
                    {/if}
                    <p class="line-clamp-3 text-[10px] text-zinc-400">{src.text}</p>
                  </button>
                </li>
              {/each}
            </ul>
          </details>
        {/if}
      </div>
    {/each}

    {#if errorMsg}
      <div class="rounded-md border border-red-900/50 bg-red-950/40 p-2.5 text-[11px] text-red-300">
        {errorMsg}
      </div>
    {/if}
  </div>

  <!-- Zone de saisie -->
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void sendQuestion();
    }}
    class="border-t border-zinc-800 p-3"
  >
    <div class="flex items-end gap-2">
      <textarea
        rows="2"
        bind:value={question}
        onkeydown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            void sendQuestion();
          }
        }}
        placeholder="Poser une question sur vos notes..."
        class="flex-1 resize-none rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-2 text-xs text-zinc-100 placeholder-zinc-500 outline-none focus:border-indigo-500"
      ></textarea>
      <button
        type="submit"
        disabled={isStreaming || !question.trim()}
        class="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-indigo-600 text-white transition hover:bg-indigo-500 disabled:opacity-40"
      >
        {#if isStreaming}
          <Loader2 class="h-4 w-4 animate-spin" />
        {:else}
          <Send class="h-4 w-4" />
        {/if}
      </button>
    </div>
  </form>
</aside>
