<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { Editor } from "@tiptap/core";
  import StarterKit from "@tiptap/starter-kit";
  import BubbleMenu from "@tiptap/extension-bubble-menu";
  import Placeholder from "@tiptap/extension-placeholder";
  import Table from "@tiptap/extension-table";
  import TableRow from "@tiptap/extension-table-row";
  import TableCell from "@tiptap/extension-table-cell";
  import TableHeader from "@tiptap/extension-table-header";
  import { Markdown } from "tiptap-markdown";
  import {
    Bold,
    Check,
    ChevronDown,
    Code,
    FileCheck2,
    Italic,
    List,
    Loader2,
    Lock,
    Sparkles,
    Strikethrough,
    Wand2,
    X,
  } from "lucide-svelte";
  import { streamOllamaChat } from "../api/tauri";
  import { promptsStore } from "../stores/prompts.svelte";
  import { workspaceStore } from "../stores/workspace.svelte";

  interface SelectionPreview {
    notePath: string;
    from: number;
    to: number;
    label: string;
    result: string;
    isStreaming: boolean;
  }

  let editorElement: HTMLDivElement | undefined = $state();
  let bubbleMenuElement: HTMLDivElement | undefined = $state();
  let aiButtonElement: HTMLButtonElement | undefined = $state();
  let editor: Editor | null = $state(null);

  let showAiMenu = $state(false);
  let aiMenuOpenUpward = $state(false);
  let aiMenuAlignRight = $state(false);
  let showCustomInput = $state(false);
  let customInstruction = $state("");

  function toggleAiMenu() {
    const next = !showAiMenu;
    if (next && aiButtonElement) {
      const rect = aiButtonElement.getBoundingClientRect();
      const spaceBelow = window.innerHeight - rect.bottom;
      const spaceAbove = rect.top;
      aiMenuOpenUpward = spaceBelow < 240 && spaceAbove > spaceBelow;
      aiMenuAlignRight = rect.left + 216 > window.innerWidth - 12;
    }
    showAiMenu = next;
  }

  let aiError = $state<string | null>(null);
  let summariesByNote = $state<Record<string, string | null>>({});
  let selectionPreview = $state<SelectionPreview | null>(null);
  let activeMarks = $state({
    bold: false,
    italic: false,
    strike: false,
    code: false,
    bulletList: false,
  });

  let lastLoadedPath: string | null = null;
  let suppressUpdate = false;

  const currentSummary = $derived(
    workspaceStore.activeNotePath ? (summariesByNote[workspaceStore.activeNotePath] ?? null) : null
  );

  function syncMarks() {
    if (!editor) return;
    activeMarks = {
      bold: editor.isActive("bold"),
      italic: editor.isActive("italic"),
      strike: editor.isActive("strike"),
      code: editor.isActive("code"),
      bulletList: editor.isActive("bulletList"),
    };
  }

  onMount(() => {
    if (!editorElement || !bubbleMenuElement) return;

    editor = new Editor({
      element: editorElement,
      editable: !workspaceStore.isActiveNoteLocked,
      extensions: [
        StarterKit,
        Placeholder.configure({
          placeholder: "Commencez à écrire en Markdown...",
        }),
        Table.configure({ resizable: false }),
        TableRow,
        TableHeader,
        TableCell,
        Markdown.configure({
          html: false,
          tightLists: true,
          transformPastedText: true,
          transformCopiedText: true,
        }),
        BubbleMenu.configure({
          element: bubbleMenuElement,
          shouldShow: ({ editor: ed, state }) => ed.isEditable && !state.selection.empty,
        }),
      ],
      content: workspaceStore.activeNoteContent,
      onUpdate: ({ editor: ed }) => {
        if (suppressUpdate) return;
        const md = ed.storage.markdown.getMarkdown();
        workspaceStore.updateContent(md);
      },
      onSelectionUpdate: () => {
        syncMarks();
        if (editor?.state.selection.empty) {
          showAiMenu = false;
          showCustomInput = false;
        }
      },
      onTransaction: () => {
        syncMarks();
      },
    });

    lastLoadedPath = workspaceStore.activeNotePath;
  });

  $effect(() => {
    const path = workspaceStore.activeNotePath;
    const content = workspaceStore.activeNoteContent;
    if (editor && path !== lastLoadedPath) {
      lastLoadedPath = path;
      aiError = null;
      suppressUpdate = true;
      editor.commands.setContent(content);
      suppressUpdate = false;
    }
  });

  $effect(() => {
    const jump = workspaceStore.pendingJump;
    const path = workspaceStore.activeNotePath;
    if (!editor || !jump || jump.path !== path || lastLoadedPath !== path) return;
    const ed = editor;
    const targetText = jump.text;
    workspaceStore.clearPendingJump();
    queueMicrotask(() => {
      scrollToSnippet(ed, targetText);
    });
  });

  function normalizeSnippet(raw: string): string {
    return raw
      .replace(/```[\s\S]*?```/g, (m) => m.replace(/```[a-zA-Z0-9_-]*\n?|```/g, " "))
      .replace(/^\s{0,3}(?:#{1,6}\s+|>\s+|[-*+]\s+|\d+\.\s+)/gm, "")
      .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
      .replace(/[*_~`]/g, "")
      .replace(/\s+/g, " ")
      .trim()
      .toLowerCase();
  }

  function scrollToSnippet(ed: Editor, snippetText: string) {
    const lines = snippetText
      .split(/\r?\n/)
      .map((l) => normalizeSnippet(l))
      .filter((l) => l.length > 0);
    const longLines = lines.filter((l) => l.length >= 8);
    const candidates = longLines.length > 0 ? longLines : lines;
    const fullNorm = normalizeSnippet(snippetText);

    let bestPos: number | null = null;
    let bestEnd: number | null = null;
    let bestScore = 0;

    ed.state.doc.descendants((node, pos) => {
      if (!node.isTextblock) return true;
      const blockText = node.textContent.replace(/\s+/g, " ").trim().toLowerCase();
      if (!blockText) return false;

      let score = 0;
      for (let i = 0; i < candidates.length; i++) {
        const cand = candidates[i];
        if (blockText.includes(cand) || (blockText.length >= 8 && cand.includes(blockText))) {
          // Privilégier la première ligne de l'extrait et les correspondances longues
          score = Math.max(score, cand.length + (i === 0 ? 1000 : 0));
        }
      }

      if (score === 0 && fullNorm.length >= 20) {
        const probe = fullNorm.slice(0, 40);
        if (blockText.includes(probe)) {
          score = probe.length;
        }
      }

      if (score > bestScore) {
        bestScore = score;
        bestPos = pos + 1;
        bestEnd = pos + 1 + node.content.size;
      }

      return false;
    });

    if (bestPos === null || bestEnd === null) return;

    const docSize = ed.state.doc.content.size;
    const from = Math.max(1, Math.min(bestPos, docSize));
    const to = Math.max(from, Math.min(bestEnd, docSize));

    ed.commands.setTextSelection({ from, to });

    const domAt = ed.view.domAtPos(from);
    const el = domAt.node instanceof HTMLElement ? domAt.node : domAt.node.parentElement;
    if (el) {
      el.scrollIntoView({ behavior: "smooth", block: "center" });
      el.classList.add("rag-jump-highlight");
      setTimeout(() => {
        el.classList.remove("rag-jump-highlight");
      }, 1800);
    }
  }

  $effect(() => {
    const locked = workspaceStore.isActiveNoteLocked;
    if (editor && editor.isEditable === locked) {
      editor.setEditable(!locked);
    }
  });

  onDestroy(() => {
    editor?.destroy();
  });

  async function runSelectionAi(label: string, instruction: string) {
    const notePath = workspaceStore.activeNotePath;
    if (!editor || !notePath || workspaceStore.isActiveNoteLocked) return;

    const { from, to } = editor.state.selection;
    const selectedText = editor.state.doc.textBetween(from, to, "\n").trim();
    if (!selectedText) return;

    showAiMenu = false;
    showCustomInput = false;
    aiError = null;

    selectionPreview = {
      notePath,
      from,
      to,
      label,
      result: "",
      isStreaming: true,
    };

    try {
      await streamOllamaChat({
        baseUrl: promptsStore.settings.ollamaUrl,
        model: promptsStore.settings.model,
        systemPrompt: instruction,
        userPrompt: selectedText,
        onChunk: (chunk) => {
          if (selectionPreview) {
            selectionPreview = {
              ...selectionPreview,
              result: selectionPreview.result + chunk,
            };
          }
        },
        onError: (msg) => (aiError = msg),
      });
      customInstruction = "";
    } catch (e) {
      aiError = String(e);
    } finally {
      if (selectionPreview) {
        selectionPreview = { ...selectionPreview, isStreaming: false };
      }
    }
  }

  function applySelectionPreview() {
    if (!editor || !selectionPreview || selectionPreview.isStreaming) return;
    if (workspaceStore.activeNotePath !== selectionPreview.notePath) return;

    const text = selectionPreview.result.trim();
    if (!text) return;

    editor
      .chain()
      .focus()
      .insertContentAt({ from: selectionPreview.from, to: selectionPreview.to }, text)
      .run();
    workspaceStore.updateContent(editor.storage.markdown.getMarkdown());
    selectionPreview = null;
  }

  async function formatFullNote() {
    const targetPath = workspaceStore.activeNotePath;
    if (!editor || !targetPath || workspaceStore.isNoteLocked(targetPath)) return;

    const currentMd = editor.storage.markdown.getMarkdown().trim();
    if (!currentMd) return;

    workspaceStore.setNoteLocked(targetPath, true);
    aiError = null;

    try {
      const result = await streamOllamaChat({
        baseUrl: promptsStore.settings.ollamaUrl,
        model: promptsStore.settings.model,
        systemPrompt: promptsStore.settings.formatAllButton.prompt,
        userPrompt: currentMd,
        onChunk: () => {},
        onError: (msg) => (aiError = msg),
      });

      const trimmed = result.trim();
      if (trimmed) {
        if (workspaceStore.activeNotePath === targetPath && editor) {
          suppressUpdate = true;
          editor.commands.setContent(trimmed);
          suppressUpdate = false;
          workspaceStore.updateNoteContentForPath(
            targetPath,
            editor.storage.markdown.getMarkdown()
          );
        } else {
          workspaceStore.updateNoteContentForPath(targetPath, trimmed);
        }
      }
    } catch (e) {
      aiError = String(e);
    } finally {
      workspaceStore.setNoteLocked(targetPath, false);
    }
  }

  async function summarizeFullNote() {
    const targetPath = workspaceStore.activeNotePath;
    if (!editor || !targetPath || workspaceStore.isNoteLocked(targetPath)) return;

    const currentMd = editor.storage.markdown.getMarkdown().trim();
    if (!currentMd) return;

    workspaceStore.setNoteLocked(targetPath, true);
    aiError = null;
    summariesByNote = { ...summariesByNote, [targetPath]: "" };

    try {
      await streamOllamaChat({
        baseUrl: promptsStore.settings.ollamaUrl,
        model: promptsStore.settings.model,
        systemPrompt: promptsStore.settings.summarizeNoteButton.prompt,
        userPrompt: currentMd,
        onChunk: (chunk) => {
          summariesByNote = {
            ...summariesByNote,
            [targetPath]: (summariesByNote[targetPath] ?? "") + chunk,
          };
        },
        onError: (msg) => (aiError = msg),
      });
    } catch (e) {
      aiError = String(e);
    } finally {
      workspaceStore.setNoteLocked(targetPath, false);
    }
  }

  function insertSummaryAtBottom() {
    const path = workspaceStore.activeNotePath;
    if (!editor || !path || !currentSummary || workspaceStore.isNoteLocked(path)) return;
    const currentMd = editor.storage.markdown.getMarkdown();
    const nextMd = `${currentMd.trimEnd()}\n\n---\n\n## Résumé\n\n${currentSummary.trim()}\n`;
    editor.commands.setContent(nextMd);
    workspaceStore.updateContent(editor.storage.markdown.getMarkdown());
    summariesByNote = { ...summariesByNote, [path]: null };
  }
</script>

<div class="relative flex h-full flex-col">
  {#if workspaceStore.isActiveNoteLocked}
    <div
      class="flex items-center justify-center gap-2 border-b border-amber-500/30 bg-amber-500/10 px-4 py-1.5 text-xs text-amber-300"
    >
      <Lock class="h-3.5 w-3.5 animate-pulse" />
      <span>Note verrouillée pendant que Ollama réfléchit...</span>
    </div>
  {/if}

  <!-- Bulle contextuelle TipTap sur sélection -->
  <div
    bind:this={bubbleMenuElement}
    class="z-30 flex flex-col gap-1.5 rounded-lg border border-zinc-700/80 bg-zinc-900/95 p-1 shadow-xl backdrop-blur"
  >
    <div class="flex items-center gap-0.5">
      <button
        type="button"
        title="Gras"
        onclick={() => editor?.chain().focus().toggleBold().run()}
        class="rounded p-1.5 text-zinc-300 hover:bg-zinc-800 {activeMarks.bold
          ? 'bg-indigo-500/20 text-indigo-300'
          : ''}"
      >
        <Bold class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="Italique"
        onclick={() => editor?.chain().focus().toggleItalic().run()}
        class="rounded p-1.5 text-zinc-300 hover:bg-zinc-800 {activeMarks.italic
          ? 'bg-indigo-500/20 text-indigo-300'
          : ''}"
      >
        <Italic class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="Barré"
        onclick={() => editor?.chain().focus().toggleStrike().run()}
        class="rounded p-1.5 text-zinc-300 hover:bg-zinc-800 {activeMarks.strike
          ? 'bg-indigo-500/20 text-indigo-300'
          : ''}"
      >
        <Strikethrough class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="Code en ligne"
        onclick={() => editor?.chain().focus().toggleCode().run()}
        class="rounded p-1.5 text-zinc-300 hover:bg-zinc-800 {activeMarks.code
          ? 'bg-indigo-500/20 text-indigo-300'
          : ''}"
      >
        <Code class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="Liste à puces"
        onclick={() => editor?.chain().focus().toggleBulletList().run()}
        class="rounded p-1.5 text-zinc-300 hover:bg-zinc-800 {activeMarks.bulletList
          ? 'bg-indigo-500/20 text-indigo-300'
          : ''}"
      >
        <List class="h-3.5 w-3.5" />
      </button>

      <div class="mx-1 h-4 w-px bg-zinc-700"></div>

      <!-- Menu déroulant d'actions IA dynamiques -->
      <div class="relative">
        <button
          bind:this={aiButtonElement}
          type="button"
          onclick={toggleAiMenu}
          class="flex items-center gap-1 rounded px-2 py-1 text-xs font-medium text-indigo-300 hover:bg-indigo-500/15"
        >
          <Sparkles class="h-3.5 w-3.5" />
          <span>IA</span>
          <ChevronDown class="h-3 w-3" />
        </button>

        {#if showAiMenu}
          <div
            class="absolute z-50 max-h-60 w-52 overflow-y-auto rounded-lg border border-zinc-700 bg-zinc-900 p-1 shadow-2xl {aiMenuOpenUpward
              ? 'bottom-full mb-1.5'
              : 'top-full mt-1.5'} {aiMenuAlignRight ? 'right-0' : 'left-0'}"
          >
            {#each promptsStore.settings.selectionActions as action (action.id)}
              <button
                type="button"
                onclick={() => void runSelectionAi(action.label, action.prompt)}
                class="w-full rounded px-2.5 py-1.5 text-left text-xs text-zinc-200 hover:bg-zinc-800"
              >
                {action.label}
              </button>
            {/each}
            <button
              type="button"
              onclick={() => (showCustomInput = !showCustomInput)}
              class="mt-0.5 w-full border-t border-zinc-800 px-2.5 py-1.5 text-left text-xs text-indigo-300 hover:bg-zinc-800"
            >
              Consigne sur mesure...
            </button>
          </div>
        {/if}
      </div>
    </div>

    {#if showCustomInput}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          if (!customInstruction.trim()) return;
          void runSelectionAi(
            "Consigne sur mesure",
            `${promptsStore.settings.customSelectionPrefix} ${customInstruction.trim()}`
          );
        }}
        class="flex items-center gap-1 border-t border-zinc-800 pt-1.5"
      >
        <input
          type="text"
          bind:value={customInstruction}
          placeholder="Ex: Traduis en liste d'actions..."
          class="w-52 rounded bg-zinc-950 px-2 py-1 text-xs text-zinc-100 placeholder-zinc-500 outline-none ring-1 ring-zinc-700 focus:ring-indigo-500"
        />
        <button
          type="submit"
          class="rounded bg-indigo-600 px-2 py-1 text-xs font-medium text-white hover:bg-indigo-500"
        >
          OK
        </button>
      </form>
    {/if}
  </div>

  <!-- Zone d'édition -->
  <div
    class="flex-1 overflow-y-auto px-8 py-6 transition-opacity {workspaceStore.isActiveNoteLocked
      ? 'pointer-events-none opacity-60'
      : ''}"
  >
    <div class="mx-auto max-w-3xl">
      <div bind:this={editorElement}></div>
    </div>
  </div>

  <!-- Aperçu du résultat IA sur sélection (sans verrouiller la note) -->
  {#if selectionPreview && selectionPreview.notePath === workspaceStore.activeNotePath}
    <div class="border-t border-indigo-500/30 bg-zinc-900/95 px-6 py-3.5">
      <div class="mx-auto max-w-3xl">
        <div class="mb-2 flex items-center justify-between">
          <span class="flex items-center gap-1.5 text-xs font-semibold text-indigo-300">
            {#if selectionPreview.isStreaming}
              <Loader2 class="h-3.5 w-3.5 animate-spin" />
            {:else}
              <Sparkles class="h-3.5 w-3.5" />
            {/if}
            Aperçu sélection — {selectionPreview.label}
          </span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={applySelectionPreview}
              disabled={selectionPreview.isStreaming || !selectionPreview.result.trim()}
              class="flex items-center gap-1 rounded bg-indigo-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              <Check class="h-3.5 w-3.5" />
              Remplacer la sélection
            </button>
            <button
              type="button"
              onclick={() => (selectionPreview = null)}
              class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
        <pre
          class="max-h-40 overflow-y-auto whitespace-pre-wrap rounded-md border border-zinc-800 bg-zinc-950 p-3 font-sans text-xs leading-relaxed text-zinc-200"
        >{selectionPreview.result || "Génération en cours..."}</pre>
      </div>
    </div>
  {/if}

  <!-- Résultat du résumé généré -->
  {#if currentSummary !== null && workspaceStore.activeNotePath}
    {@const activePath = workspaceStore.activeNotePath}
    <div class="border-t border-zinc-800 bg-zinc-900/90 px-6 py-4">
      <div class="mx-auto max-w-3xl">
        <div class="mb-2 flex items-center justify-between">
          <span class="flex items-center gap-1.5 text-xs font-semibold text-emerald-300">
            <Sparkles class="h-3.5 w-3.5" />
            Résumé généré (Ollama)
          </span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={insertSummaryAtBottom}
              disabled={workspaceStore.isActiveNoteLocked}
              class="rounded bg-indigo-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Insérer en bas de la note
            </button>
            <button
              type="button"
              onclick={() => (summariesByNote = { ...summariesByNote, [activePath]: null })}
              class="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
        <pre
          class="max-h-44 overflow-y-auto whitespace-pre-wrap rounded-md border border-zinc-800 bg-zinc-950 p-3 font-sans text-xs leading-relaxed text-zinc-200"
        >{currentSummary || "Génération en cours..."}</pre>
      </div>
    </div>
  {/if}

  {#if aiError}
    <div class="border-t border-red-900/50 bg-red-950/40 px-6 py-2 text-xs text-red-300">
      {aiError}
    </div>
  {/if}

  <!-- Barre d'actions IA en bas de chaque note -->
  <footer
    class="flex items-center justify-between border-t border-zinc-800/80 bg-zinc-950/90 px-6 py-2.5"
  >
    <div class="flex items-center gap-2">
      <button
        type="button"
        disabled={workspaceStore.isActiveNoteLocked}
        onclick={formatFullNote}
        class="flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 transition hover:border-zinc-700 hover:bg-zinc-800 disabled:opacity-50"
      >
        {#if workspaceStore.isActiveNoteLocked}
          <Loader2 class="h-3.5 w-3.5 animate-spin text-indigo-400" />
        {:else}
          <Wand2 class="h-3.5 w-3.5 text-indigo-400" />
        {/if}
        <span>{promptsStore.settings.formatAllButton.label}</span>
      </button>

      <button
        type="button"
        disabled={workspaceStore.isActiveNoteLocked}
        onclick={summarizeFullNote}
        class="flex items-center gap-1.5 rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-200 transition hover:border-zinc-700 hover:bg-zinc-800 disabled:opacity-50"
      >
        <FileCheck2 class="h-3.5 w-3.5 text-emerald-400" />
        <span>{promptsStore.settings.summarizeNoteButton.label}</span>
      </button>
    </div>

    <div class="text-[11px] text-zinc-500">
      {#if workspaceStore.isSaving}
        Enregistrement...
      {:else if workspaceStore.isActiveNoteLocked}
        Ollama réfléchit ({promptsStore.settings.model})...
      {:else}
        Modèle : {promptsStore.settings.model}
      {/if}
    </div>
  </footer>
</div>
