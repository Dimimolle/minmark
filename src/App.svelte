<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import {
    AlertTriangle,
    FileText,
    FolderOpen,
    FolderPlus,
    FolderX,
    Loader2,
    Lock,
    MessageSquare,
    Plus,
    RefreshCw,
    Save,
    Settings,
    X,
  } from "lucide-svelte";
  import SidebarTree from "./lib/components/SidebarTree.svelte";
  import MarkdownEditor from "./lib/components/MarkdownEditor.svelte";
  import ChatPanel from "./lib/components/ChatPanel.svelte";
  import SettingsModal from "./lib/components/SettingsModal.svelte";
  import { workspaceStore } from "./lib/stores/workspace.svelte";

  type PendingConfirm =
    | { type: "closeTab"; path: string }
    | { type: "openFolder" }
    | { type: "closeWorkspace" }
    | { type: "quit" };

  let showChat = $state(true);
  let showSettings = $state(false);
  let isCreatingNote = $state(false);
  let isCreatingDir = $state(false);
  let newNoteName = $state("");
  let newDirName = $state("");
  let pendingConfirm = $state<PendingConfirm | null>(null);
  let unlistenClose: (() => void) | null = null;

  onMount(() => {
    void workspaceStore.init();
    void getCurrentWindow()
      .onCloseRequested((event) => {
        if (workspaceStore.hasDirtyNotes) {
          event.preventDefault();
          pendingConfirm = { type: "quit" };
        }
      })
      .then((unlisten) => {
        unlistenClose = unlisten;
      });
  });

  onDestroy(() => {
    unlistenClose?.();
  });

  function handleGlobalKeydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      if (workspaceStore.activeNotePath) {
        void workspaceStore.flushSave(workspaceStore.activeNotePath);
      }
    }
  }

  async function handleCreateNote() {
    if (!newNoteName.trim()) return;
    await workspaceStore.createNote(newNoteName);
    newNoteName = "";
    isCreatingNote = false;
  }

  async function handleCreateDir() {
    if (!newDirName.trim()) return;
    const ok = await workspaceStore.createDirectory(newDirName);
    if (ok) {
      newDirName = "";
      isCreatingDir = false;
    }
  }

  function requestOpenFolder() {
    if (workspaceStore.hasDirtyNotes) {
      pendingConfirm = { type: "openFolder" };
      return;
    }
    void workspaceStore.openFolder();
  }

  function requestCloseWorkspace() {
    if (workspaceStore.hasDirtyNotes) {
      pendingConfirm = { type: "closeWorkspace" };
      return;
    }
    isCreatingNote = false;
    workspaceStore.closeWorkspace();
  }

  async function requestCloseTab(path: string) {
    if (workspaceStore.isNoteDirty(path)) {
      pendingConfirm = { type: "closeTab", path };
      return;
    }
    await workspaceStore.closeTab(path);
  }

  async function resolvePendingConfirm(action: "save" | "discard" | "cancel") {
    const current = pendingConfirm;
    pendingConfirm = null;
    if (!current || action === "cancel") return;

    if (current.type === "closeTab") {
      if (action === "save") {
        await workspaceStore.flushSave(current.path);
      }
      await workspaceStore.closeTab(current.path);
    } else if (current.type === "openFolder") {
      if (action === "save") {
        await workspaceStore.saveAllDirty();
      }
      await workspaceStore.openFolder();
    } else if (current.type === "closeWorkspace") {
      if (action === "save") {
        await workspaceStore.saveAllDirty();
      }
      isCreatingNote = false;
      workspaceStore.closeWorkspace();
    } else if (current.type === "quit") {
      if (action === "save") {
        await workspaceStore.saveAllDirty();
      }
      await getCurrentWindow().destroy();
    }
  }

  function tabDisplayName(path: string): string {
    const file = path.split("/").pop() ?? path;
    return file.replace(/\.md$/i, "");
  }
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<div class="flex h-screen w-screen overflow-hidden bg-zinc-950 text-zinc-100">
  <!-- Barre latérale gauche : Dossier & Arborescence -->
  <aside class="flex h-full w-64 shrink-0 flex-col border-r border-zinc-800 bg-zinc-950">
    <div class="flex items-center justify-between border-b border-zinc-800 px-3 py-3">
      <span class="text-xs font-bold tracking-wide text-zinc-100">MINMARK</span>
      <div class="flex items-center gap-1">
        {#if workspaceStore.rootPath}
          <button
            type="button"
            title="Nouvelle note"
            onclick={() => {
              isCreatingDir = false;
              isCreatingNote = !isCreatingNote;
            }}
            class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <Plus class="h-4 w-4" />
          </button>
          <button
            type="button"
            title="Nouveau dossier"
            onclick={() => {
              isCreatingNote = false;
              isCreatingDir = !isCreatingDir;
            }}
            class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <FolderPlus class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            title="Actualiser l'arborescence"
            onclick={() => workspaceStore.refreshTree()}
            class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <RefreshCw class="h-3.5 w-3.5 {workspaceStore.isLoadingTree ? 'animate-spin' : ''}" />
          </button>
        {/if}
        <button
          type="button"
          title="Ouvrir un dossier local"
          onclick={requestOpenFolder}
          class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
        >
          <FolderOpen class="h-4 w-4" />
        </button>
        {#if workspaceStore.rootPath}
          <button
            type="button"
            title="Fermer l'espace de travail"
            onclick={requestCloseWorkspace}
            class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-red-300"
          >
            <FolderX class="h-4 w-4" />
          </button>
        {/if}
      </div>
    </div>

    {#if isCreatingNote}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void handleCreateNote();
        }}
        class="border-b border-zinc-800 p-2"
      >
        <input
          type="text"
          bind:value={newNoteName}
          placeholder="nom-de-la-note.md"
          class="w-full rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100 outline-none focus:border-indigo-500"
        />
      </form>
    {/if}

    {#if isCreatingDir}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void handleCreateDir();
        }}
        class="border-b border-zinc-800 p-2"
      >
        <input
          type="text"
          bind:value={newDirName}
          placeholder="nom-du-dossier"
          class="w-full rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100 outline-none focus:border-indigo-500"
        />
      </form>
    {/if}

    <div class="flex-1 overflow-y-auto p-2">
      {#if !workspaceStore.rootPath}
        <div class="flex h-full flex-col items-center justify-center p-4 text-center">
          <p class="mb-3 text-xs text-zinc-500">Aucun dossier de notes ouvert.</p>
          <button
            type="button"
            onclick={requestOpenFolder}
            class="flex items-center gap-1.5 rounded-md bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            Ouvrir un dossier
          </button>
        </div>
      {:else if workspaceStore.tree.length === 0}
        <p class="p-3 text-xs text-zinc-500">Aucune note .md dans ce dossier.</p>
      {:else}
        <SidebarTree nodes={workspaceStore.tree} />
      {/if}
    </div>

    <div class="flex items-center justify-between border-t border-zinc-800 px-3 py-2">
      <button
        type="button"
        onclick={() => (showSettings = true)}
        class="flex items-center gap-1.5 rounded px-2 py-1 text-xs text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
      >
        <Settings class="h-3.5 w-3.5" />
        <span>Paramètres</span>
      </button>

      <button
        type="button"
        onclick={() => (showChat = !showChat)}
        class="flex items-center gap-1.5 rounded px-2 py-1 text-xs transition {showChat
          ? 'bg-indigo-500/15 text-indigo-300'
          : 'text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100'}"
      >
        <MessageSquare class="h-3.5 w-3.5" />
        <span>Chat IA</span>
      </button>
    </div>
  </aside>

  <!-- Zone centrale : Onglets + Éditeur Markdown -->
  <main class="flex min-w-0 flex-1 flex-col bg-zinc-950">
    {#if workspaceStore.openTabs.length > 0}
      <!-- Barre d'onglets façon navigateur / VS Code -->
      <div
        class="flex items-center gap-1 overflow-x-auto border-b border-zinc-800 bg-zinc-900/60 px-2 pt-1.5"
      >
        {#each workspaceStore.openTabs as tabPath (tabPath)}
          {@const isSelected = workspaceStore.activeNotePath === tabPath}
          {@const isLocked = workspaceStore.isNoteLocked(tabPath)}
          {@const isPreview = workspaceStore.previewTabPath === tabPath}
          {@const isDirty = workspaceStore.isNoteDirty(tabPath)}
          <div
            role="tab"
            aria-selected={isSelected}
            tabindex="0"
            title={isPreview ? `${tabPath} (aperçu — double-clic pour épingler)` : tabPath}
            onmousedown={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                void requestCloseTab(tabPath);
              }
            }}
            onclick={() => void workspaceStore.selectNote(tabPath, false)}
            ondblclick={() => workspaceStore.pinTab(tabPath)}
            onkeydown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                void workspaceStore.selectNote(tabPath, false);
              }
            }}
            class="group flex max-w-48 shrink-0 cursor-pointer items-center gap-1.5 rounded-t-md border-x border-t px-2.5 py-1.5 text-xs transition {isSelected
              ? 'border-zinc-800 bg-zinc-950 text-zinc-100'
              : 'border-transparent text-zinc-400 hover:bg-zinc-800/50 hover:text-zinc-200'}"
          >
            {#if isLocked}
              <Lock class="h-3 w-3 shrink-0 animate-pulse text-amber-400" />
            {:else}
              <FileText
                class="h-3 w-3 shrink-0 {isSelected ? 'text-indigo-400' : 'text-zinc-500'}"
              />
            {/if}
            <span class="truncate {isPreview ? 'italic' : ''}">{tabDisplayName(tabPath)}</span>
            {#if isDirty}
              <span
                title="Modifications non enregistrées"
                class="h-1.5 w-1.5 shrink-0 rounded-full bg-amber-400"
              ></span>
            {/if}
            <button
              type="button"
              title="Fermer l'onglet"
              onclick={(e) => {
                e.stopPropagation();
                void requestCloseTab(tabPath);
              }}
              class="rounded p-0.5 text-zinc-500 opacity-70 hover:bg-zinc-800 hover:text-zinc-100 group-hover:opacity-100"
            >
              <X class="h-3 w-3" />
            </button>
          </div>
        {/each}
      </div>
    {/if}

    {#if workspaceStore.activeNotePath}
      {@const currentPath = workspaceStore.activeNotePath}
      {@const isEmbeddingCurrent = workspaceStore.isEmbeddingNote(currentPath)}
      <header class="flex items-center justify-between border-b border-zinc-800/70 px-6 py-2">
        <span class="truncate text-xs font-medium text-zinc-400">
          {currentPath}
        </span>

        <div class="flex items-center gap-2">
          <button
            type="button"
            disabled={!workspaceStore.isActiveNoteDirty || workspaceStore.isSaving}
            title="Enregistrer la note (Ctrl+S)"
            onclick={() => void workspaceStore.flushSave(currentPath)}
            class="flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] transition {workspaceStore.isActiveNoteDirty
              ? 'border-amber-500/40 bg-amber-500/15 text-amber-300 hover:bg-amber-500/25'
              : 'border-zinc-800 bg-zinc-900 text-zinc-500 opacity-60'}"
          >
            <Save class="h-3 w-3" />
            <span>{workspaceStore.isActiveNoteDirty ? "Enregistrer" : "Enregistré"}</span>
          </button>

          {#if workspaceStore.activeNoteStatus === "active"}
            <button
              type="button"
              disabled={isEmbeddingCurrent}
              title="Recalculer les embeddings de cette note"
              onclick={() => void workspaceStore.reindexNote(currentPath)}
              class="flex items-center gap-1 rounded-full border border-zinc-800 bg-zinc-900 px-2.5 py-0.5 text-[11px] text-zinc-300 transition hover:border-zinc-700 hover:bg-zinc-800 disabled:opacity-50"
            >
              <RefreshCw class="h-3 w-3 {isEmbeddingCurrent ? 'animate-spin text-indigo-400' : ''}" />
              <span>Réindexer</span>
            </button>
          {/if}

          <button
            type="button"
            disabled={isEmbeddingCurrent}
            onclick={() =>
              workspaceStore.toggleStatus(currentPath, workspaceStore.activeNoteStatus)}
            class="flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-semibold uppercase tracking-wide transition disabled:opacity-70 {workspaceStore.activeNoteStatus ===
            'active'
              ? 'bg-emerald-500/15 text-emerald-400 hover:bg-emerald-500/25'
              : 'bg-zinc-800 text-zinc-400 hover:bg-zinc-700'}"
          >
            {#if isEmbeddingCurrent}
              <Loader2 class="h-3 w-3 animate-spin" />
              <span>Indexation...</span>
            {:else}
              <span>Statut : {workspaceStore.activeNoteStatus === "active" ? "Active" : "Idle"}</span>
            {/if}
          </button>
        </div>
      </header>

      <div class="min-h-0 flex-1">
        <MarkdownEditor />
      </div>
    {:else}
      <div class="flex h-full flex-col items-center justify-center text-center">
        <h1 class="mb-1 text-lg font-semibold text-zinc-200">MinMark</h1>
        <p class="max-w-sm text-xs text-zinc-500">
          Sélectionnez une note Markdown dans l'explorateur de gauche ou créez-en une nouvelle.
        </p>
      </div>
    {/if}

    {#if workspaceStore.error}
      <div class="border-t border-red-900/50 bg-red-950/40 px-4 py-1.5 text-xs text-red-300">
        {workspaceStore.error}
      </div>
    {/if}
  </main>

  <!-- Panneau droit : Chat / Recherche globale -->
  {#if showChat}
    <ChatPanel />
  {/if}
</div>

{#if showSettings}
  <SettingsModal onClose={() => (showSettings = false)} />
{/if}

{#if pendingConfirm}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
    <div class="w-full max-w-md rounded-xl border border-zinc-800 bg-zinc-950 p-5 shadow-2xl">
      <div class="mb-3 flex items-start gap-3">
        <AlertTriangle class="mt-0.5 h-5 w-5 shrink-0 text-amber-400" />
        <div>
          <h3 class="text-sm font-semibold text-zinc-100">Modifications non enregistrées</h3>
          <p class="mt-1 text-xs leading-relaxed text-zinc-400">
            {#if pendingConfirm.type === "closeTab"}
              La note <span class="font-medium text-zinc-200">{pendingConfirm.path}</span> a été
              modifiée. Voulez-vous enregistrer avant de la fermer ?
            {:else if pendingConfirm.type === "openFolder"}
              Des notes ouvertes contiennent des modifications non enregistrées. Voulez-vous les
              enregistrer avant de changer de dossier ?
            {:else if pendingConfirm.type === "closeWorkspace"}
              Des notes ouvertes contiennent des modifications non enregistrées. Voulez-vous les
              enregistrer avant de fermer l'espace de travail ?
            {:else}
              Des notes ouvertes contiennent des modifications non enregistrées. Voulez-vous les
              enregistrer avant de quitter MinMark ?
            {/if}
          </p>
        </div>
      </div>

      <div class="mt-5 flex justify-end gap-2">
        <button
          type="button"
          onclick={() => void resolvePendingConfirm("cancel")}
          class="rounded-md px-3 py-1.5 text-xs text-zinc-300 hover:bg-zinc-900"
        >
          Annuler
        </button>
        <button
          type="button"
          onclick={() => void resolvePendingConfirm("discard")}
          class="rounded-md border border-red-900/60 bg-red-950/50 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-950"
        >
          Ne pas enregistrer
        </button>
        <button
          type="button"
          onclick={() => void resolvePendingConfirm("save")}
          class="rounded-md bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
        >
          Enregistrer
        </button>
      </div>
    </div>
  </div>
{/if}
