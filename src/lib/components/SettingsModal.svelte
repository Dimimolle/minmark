<script lang="ts">
  import { onMount } from "svelte";
  import { Plus, RefreshCw, RotateCcw, Trash2, X } from "lucide-svelte";
  import { listOllamaModels, type OllamaModelInfo } from "../api/tauri";
  import {
    DEFAULT_PROMPTS,
    promptsStore,
    type PromptSettings,
  } from "../stores/prompts.svelte";

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();

  function cloneSettings(src: PromptSettings): PromptSettings {
    return {
      ...src,
      formatAllButton: { ...src.formatAllButton },
      summarizeNoteButton: { ...src.summarizeNoteButton },
      selectionActions: src.selectionActions.map((a) => ({ ...a })),
    };
  }

  let draft = $state<PromptSettings>(cloneSettings(promptsStore.settings));
  let models = $state<OllamaModelInfo[]>([]);
  let isLoadingModels = $state(false);
  let modelError = $state<string | null>(null);

  const chatModels = $derived(
    models.filter(
      (m) => !m.capabilities || m.capabilities.length === 0 || m.capabilities.includes("completion")
    )
  );
  const embeddingModels = $derived(
    models.filter((m) => m.capabilities?.includes("embedding"))
  );

  async function fetchModels() {
    isLoadingModels = true;
    modelError = null;
    try {
      models = await listOllamaModels(draft.ollamaUrl);
      const nextChat = models.filter(
        (m) =>
          !m.capabilities || m.capabilities.length === 0 || m.capabilities.includes("completion")
      );
      const nextEmbed = models.filter((m) => m.capabilities?.includes("embedding"));
      if (nextChat.length > 0 && !nextChat.some((m) => m.name === draft.model)) {
        draft.model = nextChat[0].name;
      }
      if (nextEmbed.length > 0 && !nextEmbed.some((m) => m.name === draft.embeddingModel)) {
        draft.embeddingModel = nextEmbed[0].name;
      }
    } catch (e) {
      models = [];
      modelError = String(e);
    } finally {
      isLoadingModels = false;
    }
  }

  onMount(() => {
    void fetchModels();
  });

  function addSelectionAction() {
    draft.selectionActions = [
      ...draft.selectionActions,
      {
        id: `custom_${Date.now()}`,
        label: "Nouvelle action",
        prompt: "Applique cette transformation en français et renvoie uniquement le résultat.",
      },
    ];
  }

  function removeSelectionAction(id: string) {
    draft.selectionActions = draft.selectionActions.filter((a) => a.id !== id);
  }

  type RagMode = "fast" | "balanced" | "deep";
  type RagTolerance = "strict" | "normal" | "broad";

  const ragMode = $derived<RagMode>(
    !draft.ragEnableRerank && draft.ragTopK <= 4
      ? "fast"
      : draft.ragTopK >= 9
        ? "deep"
        : "balanced"
  );

  const ragTolerance = $derived<RagTolerance>(
    draft.ragMinScore >= 0.32 ? "strict" : draft.ragMinScore <= 0.18 ? "broad" : "normal"
  );

  function setRagMode(mode: RagMode) {
    if (mode === "fast") {
      draft.ragTopK = 4;
      draft.ragEnableRerank = false;
    } else if (mode === "balanced") {
      draft.ragTopK = 6;
      draft.ragEnableRerank = true;
    } else {
      draft.ragTopK = 10;
      draft.ragEnableRerank = true;
    }
  }

  function setRagTolerance(tol: RagTolerance) {
    if (tol === "strict") {
      draft.ragMinScore = 0.35;
    } else if (tol === "normal") {
      draft.ragMinScore = 0.25;
    } else {
      draft.ragMinScore = 0.15;
    }
  }

  function handleSave() {
    promptsStore.save(draft);
    onClose();
  }

  function handleReset() {
    promptsStore.reset();
    draft = cloneSettings(DEFAULT_PROMPTS);
    void fetchModels();
  }
</script>

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
  <div
    class="flex max-h-[90vh] w-full max-w-2xl flex-col rounded-xl border border-zinc-800 bg-zinc-950 shadow-2xl"
  >
    <div class="flex items-center justify-between border-b border-zinc-800 px-5 py-3.5">
      <h2 class="text-sm font-semibold text-zinc-100">Paramètres IA Locale (Ollama)</h2>
      <button
        type="button"
        onclick={onClose}
        class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <div class="flex-1 space-y-5 overflow-y-auto p-5 text-xs">
      <!-- Serveur Ollama & Modèles -->
      <div class="grid gap-3 sm:grid-cols-3">
        <label class="block">
          <span class="mb-1.5 block font-medium text-zinc-200">
            Serveur Ollama (URL & port)
          </span>
          <input
            type="text"
            bind:value={draft.ollamaUrl}
            placeholder="http://127.0.0.1:11434"
            class="w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-2 text-zinc-100 outline-none focus:border-indigo-500"
          />
        </label>

        <div>
          <div class="mb-1.5 flex items-center justify-between">
            <label for="ollama-model" class="font-medium text-zinc-200">Modèle Chat / Édition</label>
            <button
              type="button"
              onclick={fetchModels}
              class="flex items-center gap-1 text-[11px] text-indigo-400 hover:text-indigo-300"
            >
              <RefreshCw class="h-3 w-3 {isLoadingModels ? 'animate-spin' : ''}" />
              Actualiser
            </button>
          </div>

          {#if chatModels.length > 0}
            <select
              id="ollama-model"
              bind:value={draft.model}
              class="w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-2 text-zinc-100 outline-none focus:border-indigo-500"
            >
              {#each chatModels as m (m.name)}
                <option value={m.name}>{m.name}</option>
              {/each}
            </select>
          {:else}
            <input
              id="ollama-model"
              type="text"
              bind:value={draft.model}
              placeholder="Ex: llama3.2, mistral..."
              class="w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-2 text-zinc-100 outline-none focus:border-indigo-500"
            />
            {#if !isLoadingModels && !modelError}
              <p class="mt-1 text-[11px] text-zinc-400">
                Aucun modèle de chat détecté. Conseil : <code class="text-indigo-300">llama3.2</code>
                ou <code class="text-indigo-300">qwen2.5</code> fonctionne très bien pour l'édition et le chat.
              </p>
            {/if}
          {/if}
        </div>

        <div>
          <label for="embedding-model" class="mb-1.5 block font-medium text-zinc-200">
            Modèle Embedding (RAG)
          </label>
          {#if embeddingModels.length > 0}
            <select
              id="embedding-model"
              bind:value={draft.embeddingModel}
              class="w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-2 text-zinc-100 outline-none focus:border-indigo-500"
            >
              {#each embeddingModels as m (m.name)}
                <option value={m.name}>{m.name}</option>
              {/each}
            </select>
          {:else}
            <input
              id="embedding-model"
              type="text"
              bind:value={draft.embeddingModel}
              placeholder="Ex: bge-m3:latest"
              class="w-full rounded-md border border-zinc-800 bg-zinc-900 px-3 py-2 text-zinc-100 outline-none focus:border-indigo-500"
            />
            {#if !isLoadingModels && !modelError}
              <p class="mt-1 text-[11px] text-zinc-400">
                Aucun modèle d'embedding détecté. Conseil : <code class="text-emerald-300">bge-m3:latest</code>
                (<code class="text-zinc-300">ollama pull bge-m3</code>) fonctionne très bien en français.
              </p>
            {/if}
          {/if}
        </div>
      </div>

      {#if modelError}
        <p class="-mt-2 text-[11px] text-amber-400/90">{modelError}</p>
      {/if}

      <!-- Sauvegarde automatique -->
      <div class="flex items-center justify-between rounded-lg border border-zinc-800/80 bg-zinc-900/40 px-3.5 py-2.5">
        <div>
          <span class="block font-medium text-zinc-200">Sauvegarde automatique</span>
          <span class="text-[11px] text-zinc-500">
            Si désactivée, utilisez Ctrl+S ou le bouton Enregistrer. Une alerte s'affichera à la
            fermeture d'une note modifiée.
          </span>
        </div>
        <input
          type="checkbox"
          bind:checked={draft.autoSave}
          class="h-4 w-4 accent-indigo-600"
        />
      </div>

      <!-- Options simples de recherche dans les notes (RAG) -->
      <section class="space-y-3 rounded-lg border border-zinc-800/80 bg-zinc-900/40 p-3.5">
        <div>
          <h3 class="text-xs font-semibold uppercase tracking-wider text-zinc-300">
            Recherche dans les notes
          </h3>
          <p class="mt-0.5 text-[11px] text-zinc-500">
            Réglez facilement le comportement de l'assistant lorsqu'il cherche dans vos notes.
          </p>
        </div>

        <div class="space-y-1.5">
          <span class="block font-medium text-zinc-200">Profondeur de recherche</span>
          <div class="grid grid-cols-3 gap-1.5">
            <button
              type="button"
              onclick={() => setRagMode("fast")}
              class="rounded-md border px-2.5 py-2 text-left transition {ragMode === 'fast'
                ? 'border-indigo-500 bg-indigo-600/20 text-indigo-100'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'}"
            >
              <div class="font-medium">Rapide</div>
              <div class="text-[10px] opacity-75">Réponses directes</div>
            </button>
            <button
              type="button"
              onclick={() => setRagMode("balanced")}
              class="rounded-md border px-2.5 py-2 text-left transition {ragMode === 'balanced'
                ? 'border-indigo-500 bg-indigo-600/20 text-indigo-100'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'}"
            >
              <div class="font-medium">Équilibré</div>
              <div class="text-[10px] opacity-75">Recommandé</div>
            </button>
            <button
              type="button"
              onclick={() => setRagMode("deep")}
              class="rounded-md border px-2.5 py-2 text-left transition {ragMode === 'deep'
                ? 'border-indigo-500 bg-indigo-600/20 text-indigo-100'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'}"
            >
              <div class="font-medium">Approfondi</div>
              <div class="text-[10px] opacity-75">Plus de contexte</div>
            </button>
          </div>
        </div>

        <div class="space-y-1.5">
          <span class="block font-medium text-zinc-200">Sélection des passages</span>
          <div class="grid grid-cols-3 gap-1.5">
            <button
              type="button"
              onclick={() => setRagTolerance("strict")}
              class="rounded-md border px-2.5 py-1.5 text-center transition {ragTolerance === 'strict'
                ? 'border-indigo-500 bg-indigo-600/20 text-indigo-100'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'}"
            >
              Stricte
            </button>
            <button
              type="button"
              onclick={() => setRagTolerance("normal")}
              class="rounded-md border px-2.5 py-1.5 text-center transition {ragTolerance === 'normal'
                ? 'border-indigo-500 bg-indigo-600/20 text-indigo-100'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'}"
            >
              Normale
            </button>
            <button
              type="button"
              onclick={() => setRagTolerance("broad")}
              class="rounded-md border px-2.5 py-1.5 text-center transition {ragTolerance === 'broad'
                ? 'border-indigo-500 bg-indigo-600/20 text-indigo-100'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'}"
            >
              Large
            </button>
          </div>
        </div>

        <label class="flex items-center justify-between gap-3 pt-1">
          <div>
            <span class="block font-medium text-zinc-200">Comprendre les questions de suivi</span>
            <span class="text-[11px] text-zinc-500">
              Utilise le fil de discussion pour préciser vos questions suivantes.
            </span>
          </div>
          <input
            type="checkbox"
            bind:checked={draft.ragEnableRewrite}
            class="h-4 w-4 accent-indigo-600"
          />
        </label>
      </section>

      <!-- Zone 1 : Boutons de bas de note (renommables uniquement) -->
      <section class="space-y-3 border-t border-zinc-800 pt-4">
        <div>
          <h3 class="text-xs font-semibold uppercase tracking-wider text-zinc-300">
            Zone Boutons (bas de note)
          </h3>
          <p class="mt-0.5 text-[11px] text-zinc-500">
            Vous pouvez renommer ces boutons (ex. pour les passer en anglais) et ajuster leurs
            prompts.
          </p>
        </div>

        <div class="space-y-3 rounded-lg border border-zinc-800/80 bg-zinc-900/40 p-3">
          <div class="space-y-1.5">
            <input
              type="text"
              bind:value={draft.formatAllButton.label}
              placeholder="Nom du bouton"
              class="w-full rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 font-medium text-zinc-100 outline-none focus:border-indigo-500"
            />
            <textarea
              rows="2"
              bind:value={draft.formatAllButton.prompt}
              class="w-full rounded border border-zinc-800 bg-zinc-950 p-2 text-zinc-200 outline-none focus:border-indigo-500"
            ></textarea>
          </div>

          <div class="space-y-1.5 border-t border-zinc-800 pt-3">
            <input
              type="text"
              bind:value={draft.summarizeNoteButton.label}
              placeholder="Nom du bouton"
              class="w-full rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 font-medium text-zinc-100 outline-none focus:border-indigo-500"
            />
            <textarea
              rows="2"
              bind:value={draft.summarizeNoteButton.prompt}
              class="w-full rounded border border-zinc-800 bg-zinc-950 p-2 text-zinc-200 outline-none focus:border-indigo-500"
            ></textarea>
          </div>
        </div>
      </section>

      <!-- Zone 2 : Sélections (renommables, supprimables, ajoutables) -->
      <section class="space-y-3 border-t border-zinc-800 pt-4">
        <div class="flex items-center justify-between">
          <div>
            <h3 class="text-xs font-semibold uppercase tracking-wider text-zinc-300">
              Zone Sélections (menu contextuel IA)
            </h3>
            <p class="mt-0.5 text-[11px] text-zinc-500">
              Renommez, modifiez, supprimez ou ajoutez vos propres actions sur texte sélectionné.
            </p>
          </div>
          <button
            type="button"
            onclick={addSelectionAction}
            class="flex items-center gap-1 rounded-md bg-indigo-600/20 px-2.5 py-1.5 text-[11px] font-medium text-indigo-300 hover:bg-indigo-600/30"
          >
            <Plus class="h-3.5 w-3.5" />
            Ajouter
          </button>
        </div>

        <div class="space-y-3">
          {#each draft.selectionActions as action (action.id)}
            <div class="space-y-2 rounded-lg border border-zinc-800/80 bg-zinc-900/40 p-3">
              <div class="flex items-center gap-2">
                <input
                  type="text"
                  bind:value={action.label}
                  placeholder="Libellé de l'action"
                  class="flex-1 rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 font-medium text-zinc-100 outline-none focus:border-indigo-500"
                />
                <button
                  type="button"
                  title="Supprimer cette action"
                  onclick={() => removeSelectionAction(action.id)}
                  class="rounded p-1.5 text-zinc-500 hover:bg-red-950/60 hover:text-red-400"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                </button>
              </div>
              <textarea
                rows="2"
                bind:value={action.prompt}
                placeholder="Prompt envoyé à Ollama pour cette sélection..."
                class="w-full rounded border border-zinc-800 bg-zinc-950 p-2 text-zinc-200 outline-none focus:border-indigo-500"
              ></textarea>
            </div>
          {/each}
        </div>
      </section>

      <!-- Autres prompts système -->
      <section class="space-y-3 border-t border-zinc-800 pt-4">
        <label class="block">
          <span class="mb-1 block font-medium text-zinc-300">
            Préfixe « Consigne sur mesure » (sélection)
          </span>
          <textarea
            rows="2"
            bind:value={draft.customSelectionPrefix}
            class="w-full rounded-md border border-zinc-800 bg-zinc-900 p-2 text-zinc-100 outline-none focus:border-indigo-500"
          ></textarea>
        </label>

        <label class="block">
          <span class="mb-1 block font-medium text-zinc-300">Chat & Recherche globale (système)</span>
          <textarea
            rows="2"
            bind:value={draft.chatSystem}
            class="w-full rounded-md border border-zinc-800 bg-zinc-900 p-2 text-zinc-100 outline-none focus:border-indigo-500"
          ></textarea>
        </label>
      </section>
    </div>

    <div class="flex items-center justify-between border-t border-zinc-800 px-5 py-3">
      <button
        type="button"
        onclick={handleReset}
        class="flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
      >
        <RotateCcw class="h-3.5 w-3.5" />
        Réinitialiser
      </button>

      <div class="flex items-center gap-2">
        <button
          type="button"
          onclick={onClose}
          class="rounded-md px-3 py-1.5 text-xs text-zinc-300 hover:bg-zinc-900"
        >
          Annuler
        </button>
        <button
          type="button"
          onclick={handleSave}
          class="rounded-md bg-indigo-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
        >
          Enregistrer
        </button>
      </div>
    </div>
  </div>
</div>
