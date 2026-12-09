<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    ChevronDown,
    ChevronRight,
    CircleOff,
    FilePlus,
    FileText,
    Folder,
    FolderInput,
    FolderPlus,
    Loader2,
    Pencil,
    Trash2,
  } from "lucide-svelte";
  import type { FileNode } from "../api/tauri";
  import { collectNotesInDir, workspaceStore } from "../stores/workspace.svelte";
  import SidebarTree from "./SidebarTree.svelte";

  type ContextMenuState =
    | {
        kind: "dir";
        x: number;
        y: number;
        node: FileNode;
        hasActive: boolean;
        hasIdle: boolean;
        totalNotes: number;
      }
    | {
        kind: "note";
        x: number;
        y: number;
        node: FileNode;
      };

  type PendingDeleteState =
    | { kind: "dir"; node: FileNode; totalNotes: number }
    | { kind: "note"; node: FileNode };

  type CreateKind = "note" | "dir";

  interface TreeController {
    openDirMenu: (e: MouseEvent, node: FileNode) => void;
    openNoteMenu: (e: MouseEvent, node: FileNode) => void;
    selectDir: (path: string) => void;
    selectNote: (path: string, pin: boolean) => void;
    getRenamingTarget: () => { kind: "note" | "dir"; path: string } | null;
    getRenameValue: () => string;
    setRenameValue: (v: string) => void;
    commitRename: () => void;
    cancelRename: () => void;
    getCreatingTarget: () => { kind: CreateKind; dirPath: string } | null;
    getCreateName: () => string;
    setCreateName: (v: string) => void;
    commitCreate: () => void;
    cancelCreate: () => void;
    getDraggedNotePath: () => string | null;
    setDraggedNotePath: (path: string | null) => void;
    getDragOverDir: () => string | null;
    setDragOverDir: (dirPath: string | null) => void;
    dropNoteToDir: (dirPath: string) => void;
  }

  interface Props {
    nodes: FileNode[];
    depth?: number;
    controller?: TreeController;
  }

  let { nodes, depth = 0, controller }: Props = $props();
  let expanded = $state<Record<string, boolean>>({});
  let contextMenu = $state<ContextMenuState | null>(null);
  let pendingDelete = $state<PendingDeleteState | null>(null);
  let movingNote = $state<FileNode | null>(null);

  let lastSelected = $state<{ kind: "note" | "dir"; path: string } | null>(null);
  let renamingTarget = $state<{ kind: "note" | "dir"; path: string } | null>(null);
  let renameValue = $state("");
  let creatingTarget = $state<{ kind: CreateKind; dirPath: string } | null>(null);
  let createName = $state("");

  let draggedNotePath = $state<string | null>(null);
  let dragOverDir = $state<string | null>(null);

  function collectAllDirs(list: FileNode[]): FileNode[] {
    const out: FileNode[] = [];
    for (const item of list) {
      if (item.isDir) {
        out.push(item);
        out.push(...collectAllDirs(item.children));
      }
    }
    return out;
  }

  function toggleDir(path: string) {
    expanded[path] = !(expanded[path] ?? true);
  }

  function focusAndSelect(node: HTMLInputElement) {
    queueMicrotask(() => {
      node.focus();
      node.select();
    });
  }

  function clampMenuPos(e: MouseEvent, width = 240, height = 220) {
    return {
      x: Math.min(e.clientX, Math.max(8, window.innerWidth - width)),
      y: Math.min(e.clientY, Math.max(8, window.innerHeight - height)),
    };
  }

  function startRename(kind: "note" | "dir", path: string) {
    const base = path.split("/").pop() ?? path;
    creatingTarget = null;
    renamingTarget = { kind, path };
    renameValue = kind === "note" ? base.replace(/\.md$/i, "") : base;
  }

  async function commitRename() {
    const target = renamingTarget;
    const nextName = renameValue;
    renamingTarget = null;
    if (!target) return;
    if (target.kind === "note") {
      await workspaceStore.renameNote(target.path, nextName);
    } else {
      await workspaceStore.renameDirectory(target.path, nextName);
    }
  }

  function cancelRename() {
    renamingTarget = null;
    renameValue = "";
  }

  function startCreateInDir(kind: CreateKind, dirPath: string) {
    renamingTarget = null;
    expanded[dirPath] = true;
    creatingTarget = { kind, dirPath };
    createName = "";
  }

  async function commitCreate() {
    const target = creatingTarget;
    const name = createName.trim();
    creatingTarget = null;
    createName = "";
    if (!target || !name) return;
    if (target.kind === "note") {
      await workspaceStore.createNote(name, target.dirPath);
    } else {
      await workspaceStore.createDirectory(name, target.dirPath);
    }
  }

  function cancelCreate() {
    creatingTarget = null;
    createName = "";
  }

  const rootController: TreeController = {
    openDirMenu: (e, node) => {
      e.preventDefault();
      e.stopPropagation();
      lastSelected = { kind: "dir", path: node.path };
      const notes = collectNotesInDir(node);
      const { x, y } = clampMenuPos(e);
      contextMenu = {
        kind: "dir",
        x,
        y,
        node,
        hasActive: notes.some((n) => n.status === "active"),
        hasIdle: notes.some((n) => n.status === "idle"),
        totalNotes: notes.length,
      };
    },
    openNoteMenu: (e, node) => {
      e.preventDefault();
      e.stopPropagation();
      lastSelected = { kind: "note", path: node.path };
      const { x, y } = clampMenuPos(e, 220, 140);
      contextMenu = {
        kind: "note",
        x,
        y,
        node,
      };
    },
    selectDir: (path) => {
      lastSelected = { kind: "dir", path };
      toggleDir(path);
    },
    selectNote: (path, pin) => {
      lastSelected = { kind: "note", path };
      void workspaceStore.selectNote(path, pin);
    },
    getRenamingTarget: () => renamingTarget,
    getRenameValue: () => renameValue,
    setRenameValue: (v) => {
      renameValue = v;
    },
    commitRename: () => void commitRename(),
    cancelRename,
    getCreatingTarget: () => creatingTarget,
    getCreateName: () => createName,
    setCreateName: (v) => {
      createName = v;
    },
    commitCreate: () => void commitCreate(),
    cancelCreate,
    getDraggedNotePath: () => draggedNotePath,
    setDraggedNotePath: (path) => {
      draggedNotePath = path;
      if (!path) dragOverDir = null;
    },
    getDragOverDir: () => dragOverDir,
    setDragOverDir: (dirPath) => {
      dragOverDir = dirPath;
    },
    dropNoteToDir: (dirPath) => {
      const source = draggedNotePath;
      draggedNotePath = null;
      dragOverDir = null;
      if (source) {
        expanded[dirPath] = true;
        void workspaceStore.moveNote(source, dirPath);
      }
    },
  };

  const activeCtrl = $derived(controller ?? rootController);
  const allDirs = $derived(depth === 0 ? collectAllDirs(workspaceStore.tree) : []);
</script>

<svelte:window
  onclick={() => {
    if (depth === 0 && contextMenu) contextMenu = null;
  }}
  onkeydown={(e) => {
    if (depth !== 0) return;
    if (e.key === "Escape") {
      if (contextMenu) contextMenu = null;
      if (pendingDelete) pendingDelete = null;
      if (movingNote) movingNote = null;
      return;
    }
    if (e.key === "F2" && !pendingDelete && !movingNote && !renamingTarget) {
      const target = e.target as HTMLElement | null;
      const isTyping =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.isContentEditable;
      if (isTyping) return;

      const renameTarget =
        lastSelected ??
        (workspaceStore.activeNotePath
          ? { kind: "note" as const, path: workspaceStore.activeNotePath }
          : null);
      if (renameTarget) {
        e.preventDefault();
        contextMenu = null;
        startRename(renameTarget.kind, renameTarget.path);
      }
    }
  }}
/>

{#if depth === 0 && activeCtrl.getDraggedNotePath()?.includes("/")}
  <div
    role="region"
    aria-label="Déposer à la racine"
    ondragover={(e) => {
      e.preventDefault();
      activeCtrl.setDragOverDir("");
    }}
    ondragleave={() => {
      if (activeCtrl.getDragOverDir() === "") activeCtrl.setDragOverDir(null);
    }}
    ondrop={(e) => {
      e.preventDefault();
      activeCtrl.dropNoteToDir("");
    }}
    class="mb-1.5 rounded-md border border-dashed px-2 py-1 text-center text-[11px] transition {activeCtrl.getDragOverDir() ===
    ''
      ? 'border-indigo-400 bg-indigo-500/15 text-indigo-200'
      : 'border-zinc-700 text-zinc-400'}"
  >
    Déposer ici pour déplacer à la racine
  </div>
{/if}

<ul class="space-y-0.5">
  {#each nodes as node (node.path)}
    <li>
      {#if node.isDir}
        {@const isRenamingDir =
          activeCtrl.getRenamingTarget()?.kind === "dir" &&
          activeCtrl.getRenamingTarget()?.path === node.path}
        {@const isDragOver = activeCtrl.getDragOverDir() === node.path}
        {#if isRenamingDir}
          <form
            onsubmit={(e) => {
              e.preventDefault();
              activeCtrl.commitRename();
            }}
            style="padding-left: {depth * 12 + 8}px"
            class="flex items-center gap-1.5 py-1 pr-1.5"
          >
            <Folder class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
            <input
              type="text"
              use:focusAndSelect
              value={activeCtrl.getRenameValue()}
              oninput={(e) => activeCtrl.setRenameValue(e.currentTarget.value)}
              onkeydown={(e) => {
                if (e.key === "Escape") {
                  e.stopPropagation();
                  activeCtrl.cancelRename();
                }
              }}
              onblur={() => activeCtrl.commitRename()}
              class="min-w-0 flex-1 rounded border border-indigo-500 bg-zinc-900 px-1.5 py-0.5 text-xs text-zinc-100 outline-none"
            />
          </form>
        {:else}
          <button
            type="button"
            onclick={() => activeCtrl.selectDir(node.path)}
            oncontextmenu={(e) => activeCtrl.openDirMenu(e, node)}
            ondragover={(e) => {
              if (!activeCtrl.getDraggedNotePath()) return;
              e.preventDefault();
              activeCtrl.setDragOverDir(node.path);
            }}
            ondragleave={() => {
              if (activeCtrl.getDragOverDir() === node.path) {
                activeCtrl.setDragOverDir(null);
              }
            }}
            ondrop={(e) => {
              e.preventDefault();
              activeCtrl.dropNoteToDir(node.path);
            }}
            style="padding-left: {depth * 12 + 8}px"
            class="flex w-full items-center gap-1.5 rounded-md py-1.5 pr-2 text-left text-xs font-medium transition {isDragOver
              ? 'bg-indigo-500/20 text-indigo-200 ring-1 ring-indigo-500/60'
              : 'text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200'}"
          >
            {#if expanded[node.path] ?? true}
              <ChevronDown class="h-3.5 w-3.5 shrink-0 text-zinc-500" />
            {:else}
              <ChevronRight class="h-3.5 w-3.5 shrink-0 text-zinc-500" />
            {/if}
            <Folder class="h-3.5 w-3.5 shrink-0 text-indigo-400/80" />
            <span class="truncate">{node.name}</span>
          </button>
        {/if}

        {#if activeCtrl.getCreatingTarget()?.dirPath === node.path}
          {@const creating = activeCtrl.getCreatingTarget()}
          <form
            onsubmit={(e) => {
              e.preventDefault();
              activeCtrl.commitCreate();
            }}
            style="padding-left: {(depth + 1) * 12 + 8}px"
            class="my-0.5 pr-1.5"
          >
            <input
              type="text"
              use:focusAndSelect
              value={activeCtrl.getCreateName()}
              oninput={(e) => activeCtrl.setCreateName(e.currentTarget.value)}
              onkeydown={(e) => {
                if (e.key === "Escape") {
                  e.stopPropagation();
                  activeCtrl.cancelCreate();
                }
              }}
              onblur={() => activeCtrl.cancelCreate()}
              placeholder={creating?.kind === "dir" ? "nom-du-dossier" : "nouvelle-note.md"}
              class="w-full rounded border border-indigo-500 bg-zinc-900 px-2 py-1 text-xs text-zinc-100 outline-none"
            />
          </form>
        {/if}

        {#if (expanded[node.path] ?? true) && node.children.length > 0}
          <SidebarTree nodes={node.children} depth={depth + 1} controller={activeCtrl} />
        {/if}
      {:else}
        {@const isSelected = workspaceStore.activeNotePath === node.path}
        {@const isRenaming =
          activeCtrl.getRenamingTarget()?.kind === "note" &&
          activeCtrl.getRenamingTarget()?.path === node.path}
        {@const status = node.status ?? "idle"}
        {@const isActive = status === "active"}
        {@const isEmbedding = workspaceStore.isEmbeddingNote(node.path)}
        <div
          role="treeitem"
          aria-selected={isSelected}
          tabindex="-1"
          draggable={!isRenaming}
          ondragstart={(e) => {
            activeCtrl.setDraggedNotePath(node.path);
            e.dataTransfer?.setData("text/plain", node.path);
          }}
          ondragend={() => activeCtrl.setDraggedNotePath(null)}
          oncontextmenu={(e) => activeCtrl.openNoteMenu(e, node)}
          style="padding-left: {depth * 12 + 8}px"
          class="group flex items-center justify-between gap-1 rounded-md py-1 pr-1.5 text-xs transition-colors {isSelected
            ? 'bg-indigo-500/15 text-indigo-200'
            : 'text-zinc-300 hover:bg-zinc-800/60'}"
        >
          {#if isRenaming}
            <form
              onsubmit={(e) => {
                e.preventDefault();
                activeCtrl.commitRename();
              }}
              class="flex min-w-0 flex-1 items-center gap-1.5"
            >
              <FileText class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
              <input
                type="text"
                use:focusAndSelect
                value={activeCtrl.getRenameValue()}
                oninput={(e) => activeCtrl.setRenameValue(e.currentTarget.value)}
                onkeydown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    activeCtrl.cancelRename();
                  }
                }}
                onblur={() => activeCtrl.commitRename()}
                class="min-w-0 flex-1 rounded border border-indigo-500 bg-zinc-900 px-1.5 py-0.5 text-xs text-zinc-100 outline-none"
              />
            </form>
          {:else}
            <button
              type="button"
              onclick={() => activeCtrl.selectNote(node.path, false)}
              ondblclick={() => activeCtrl.selectNote(node.path, true)}
              class="flex min-w-0 flex-1 items-center gap-1.5 py-0.5 text-left"
            >
              <FileText
                class="h-3.5 w-3.5 shrink-0 {isSelected ? 'text-indigo-400' : 'text-zinc-500'}"
              />
              <span class="truncate">{node.name.replace(/\.md$/, "")}</span>
            </button>

            <button
              type="button"
              disabled={isEmbedding}
              title={isActive
                ? "Note Active (incluse dans le RAG). Cliquer pour passer en Idle."
                : "Note Idle (exclue du RAG). Cliquer pour calculer l'embedding et passer en Active."}
              onclick={(e) => {
                e.stopPropagation();
                void workspaceStore.toggleStatus(node.path, status);
              }}
              class="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide transition-colors disabled:opacity-70 {isActive
                ? 'bg-emerald-500/15 text-emerald-400 hover:bg-emerald-500/25'
                : 'bg-zinc-800 text-zinc-500 hover:bg-zinc-700 hover:text-zinc-300'}"
            >
              {#if isEmbedding}
                <Loader2 class="h-2.5 w-2.5 animate-spin" />
              {/if}
              <span>{isActive ? "Active" : "Idle"}</span>
            </button>
          {/if}
        </div>
      {/if}
    </li>
  {/each}
</ul>

{#if depth === 0 && contextMenu}
  <div
    role="menu"
    tabindex="-1"
    style="left: {contextMenu.x}px; top: {contextMenu.y}px;"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      if (e.key === "Escape") contextMenu = null;
    }}
    class="fixed z-50 min-w-56 rounded-lg border border-zinc-800 bg-zinc-950 p-1 shadow-2xl"
  >
    <div class="truncate border-b border-zinc-800/80 px-2.5 py-1 text-[10px] font-semibold text-zinc-500">
      {contextMenu.kind === "dir"
        ? contextMenu.node.name
        : contextMenu.node.name.replace(/\.md$/i, "")}
    </div>

    {#if contextMenu.kind === "dir"}
      <button
        type="button"
        role="menuitem"
        onclick={() => {
          const target = contextMenu?.node;
          contextMenu = null;
          if (target) startCreateInDir("note", target.path);
        }}
        class="mt-0.5 flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
      >
        <FilePlus class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
        <span>Nouvelle note ici</span>
      </button>

      <button
        type="button"
        role="menuitem"
        onclick={() => {
          const target = contextMenu?.node;
          contextMenu = null;
          if (target) startCreateInDir("dir", target.path);
        }}
        class="mt-0.5 flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
      >
        <FolderPlus class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
        <span>Nouveau sous-dossier</span>
      </button>

      <button
        type="button"
        role="menuitem"
        onclick={() => {
          const target = contextMenu?.node;
          contextMenu = null;
          if (target) startRename("dir", target.path);
        }}
        class="mt-0.5 flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
      >
        <span class="flex items-center gap-2">
          <Pencil class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
          <span>Renommer</span>
        </span>
        <span class="text-[10px] text-zinc-500">F2</span>
      </button>

      {#if contextMenu.hasIdle}
        <button
          type="button"
          role="menuitem"
          onclick={() => {
            const target = contextMenu?.node;
            contextMenu = null;
            if (target) void workspaceStore.setDirectoryNotesStatus(target, "active");
          }}
          class="mt-0.5 flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-emerald-300 transition hover:bg-emerald-500/15"
        >
          <CheckCircle2 class="h-3.5 w-3.5 shrink-0 text-emerald-400" />
          <span>Tout passer en Active</span>
        </button>
      {/if}

      {#if contextMenu.hasActive}
        <button
          type="button"
          role="menuitem"
          onclick={() => {
            const target = contextMenu?.node;
            contextMenu = null;
            if (target) void workspaceStore.setDirectoryNotesStatus(target, "idle");
          }}
          class="mt-0.5 flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-300 transition hover:bg-zinc-800"
        >
          <CircleOff class="h-3.5 w-3.5 shrink-0 text-zinc-400" />
          <span>Tout passer en Idle</span>
        </button>
      {/if}

      <div class="my-1 border-t border-zinc-800/80"></div>

      <button
        type="button"
        role="menuitem"
        onclick={() => {
          if (contextMenu?.kind !== "dir") return;
          const { node, totalNotes } = contextMenu;
          contextMenu = null;
          pendingDelete = { kind: "dir", node, totalNotes };
        }}
        class="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-red-300 transition hover:bg-red-950/60"
      >
        <Trash2 class="h-3.5 w-3.5 shrink-0 text-red-400" />
        <span>Mettre à la corbeille</span>
      </button>
    {:else}
      <button
        type="button"
        role="menuitem"
        onclick={() => {
          const target = contextMenu?.node;
          contextMenu = null;
          if (target) startRename("note", target.path);
        }}
        class="mt-0.5 flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
      >
        <span class="flex items-center gap-2">
          <Pencil class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
          <span>Renommer</span>
        </span>
        <span class="text-[10px] text-zinc-500">F2</span>
      </button>

      <button
        type="button"
        role="menuitem"
        onclick={() => {
          const target = contextMenu?.node;
          contextMenu = null;
          if (target) movingNote = target;
        }}
        class="mt-0.5 flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
      >
        <FolderInput class="h-3.5 w-3.5 shrink-0 text-indigo-400" />
        <span>Déplacer vers...</span>
      </button>

      <button
        type="button"
        role="menuitem"
        onclick={() => {
          const target = contextMenu?.node;
          contextMenu = null;
          if (target) pendingDelete = { kind: "note", node: target };
        }}
        class="mt-0.5 flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-red-300 transition hover:bg-red-950/60"
      >
        <Trash2 class="h-3.5 w-3.5 shrink-0 text-red-400" />
        <span>Mettre à la corbeille</span>
      </button>
    {/if}
  </div>
{/if}

{#if depth === 0 && movingNote}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
    <div class="w-full max-w-sm rounded-xl border border-zinc-800 bg-zinc-950 p-4 shadow-2xl">
      <h3 class="text-sm font-semibold text-zinc-100">
        Déplacer « {movingNote.name.replace(/\.md$/i, "")} »
      </h3>
      <p class="mt-0.5 text-[11px] text-zinc-400">Choisissez le dossier de destination :</p>

      <div class="mt-3 max-h-60 space-y-1 overflow-y-auto">
        <button
          type="button"
          onclick={() => {
            const target = movingNote;
            movingNote = null;
            if (target) void workspaceStore.moveNote(target.path, "");
          }}
          class="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
        >
          <Folder class="h-3.5 w-3.5 shrink-0 text-zinc-400" />
          <span>Racine de l'espace de travail</span>
        </button>

        {#each allDirs as dir (dir.path)}
          <button
            type="button"
            onclick={() => {
              const target = movingNote;
              movingNote = null;
              if (target) void workspaceStore.moveNote(target.path, dir.path);
            }}
            class="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs text-zinc-200 transition hover:bg-zinc-800"
          >
            <Folder class="h-3.5 w-3.5 shrink-0 text-indigo-400/80" />
            <span class="truncate">{dir.path}</span>
          </button>
        {/each}
      </div>

      <div class="mt-4 flex justify-end">
        <button
          type="button"
          onclick={() => (movingNote = null)}
          class="rounded-md px-3 py-1.5 text-xs text-zinc-300 hover:bg-zinc-900"
        >
          Annuler
        </button>
      </div>
    </div>
  </div>
{/if}

{#if depth === 0 && pendingDelete}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
    <div class="w-full max-w-md rounded-xl border border-zinc-800 bg-zinc-950 p-5 shadow-2xl">
      <div class="mb-3 flex items-start gap-3">
        <AlertTriangle class="mt-0.5 h-5 w-5 shrink-0 text-red-400" />
        <div>
          <h3 class="text-sm font-semibold text-zinc-100">
            {pendingDelete.kind === "dir"
              ? `Mettre le dossier « ${pendingDelete.node.name} » à la corbeille ?`
              : `Mettre la note « ${pendingDelete.node.name.replace(/\.md$/i, "")} » à la corbeille ?`}
          </h3>
          <p class="mt-1 text-xs leading-relaxed text-zinc-400">
            {#if pendingDelete.kind === "dir"}
              Ce dossier et son contenu ({pendingDelete.totalNotes} note{pendingDelete.totalNotes > 1
                ? "s"
                : ""}) seront déplacés vers la corbeille système.
            {:else}
              Le fichier <span class="font-medium text-zinc-200">{pendingDelete.node.path}</span> sera
              déplacé vers la corbeille système.
            {/if}
          </p>
        </div>
      </div>

      <div class="mt-5 flex justify-end gap-2">
        <button
          type="button"
          onclick={() => (pendingDelete = null)}
          class="rounded-md px-3 py-1.5 text-xs text-zinc-300 hover:bg-zinc-900"
        >
          Annuler
        </button>
        <button
          type="button"
          onclick={() => {
            const target = pendingDelete;
            pendingDelete = null;
            if (!target) return;
            if (target.kind === "dir") {
              void workspaceStore.deleteDirectory(target.node.path);
            } else {
              void workspaceStore.deleteNote(target.node.path);
            }
          }}
          class="rounded-md bg-red-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-red-500"
        >
          Mettre à la corbeille
        </button>
      </div>
    </div>
  </div>
{/if}
