import {
  createDirectory as createDirectoryApi,
  deleteDirectory as deleteDirectoryApi,
  deleteNote as deleteNoteApi,
  ensureNoteEmbedded,
  listNotesTree,
  pickRootDirectory,
  readNote,
  renameDirectory as renameDirectoryApi,
  renameNote as renameNoteApi,
  setNoteStatus,
  writeNote,
  type FileNode,
  type NoteStatus,
} from "../api/tauri";
import { promptsStore } from "./prompts.svelte";

const LAST_ROOT_KEY = "minmark_last_root_v1";

function findStatusInTree(nodes: FileNode[], targetPath: string): NoteStatus | null {
  for (const node of nodes) {
    if (!node.isDir && node.path === targetPath) {
      return node.status ?? "idle";
    }
    if (node.isDir) {
      const found = findStatusInTree(node.children, targetPath);
      if (found) return found;
    }
  }
  return null;
}

export function collectNotesInDir(node: FileNode): Array<{ path: string; status: NoteStatus }> {
  const result: Array<{ path: string; status: NoteStatus }> = [];
  for (const child of node.children) {
    if (child.isDir) {
      result.push(...collectNotesInDir(child));
    } else {
      result.push({ path: child.path, status: child.status ?? "idle" });
    }
  }
  return result;
}

class WorkspaceStore {
  rootPath = $state<string | null>(localStorage.getItem(LAST_ROOT_KEY));
  tree = $state<FileNode[]>([]);
  openTabs = $state<string[]>([]);
  previewTabPath = $state<string | null>(null);
  activeNotePath = $state<string | null>(null);
  activeNoteContent = $state<string>("");
  activeNoteStatus = $state<NoteStatus>("idle");
  pendingJump = $state<{ path: string; text: string; nonce: number } | null>(null);
  lockedNotes = $state<Record<string, boolean>>({});
  embeddingNotes = $state<Record<string, boolean>>({});
  dirtyNotes = $state<Record<string, boolean>>({});
  isLoadingTree = $state<boolean>(false);
  isSaving = $state<boolean>(false);
  error = $state<string | null>(null);

  private saveTimers: Record<string, ReturnType<typeof setTimeout>> = {};
  private reindexTimers: Record<string, ReturnType<typeof setTimeout>> = {};
  private noteContents: Record<string, string> = {};
  private savedContents: Record<string, string> = {};

  get activeFolders(): string[] {
    const folders = new Set<string>();
    const walk = (nodes: FileNode[]) => {
      for (const node of nodes) {
        if (node.isDir) {
          walk(node.children);
        } else if (node.status === "active") {
          const parts = node.path.split("/");
          if (parts.length > 1) {
            for (let i = 1; i < parts.length; i++) {
              folders.add(parts.slice(0, i).join("/"));
            }
          }
        }
      }
    };
    walk(this.tree);
    return Array.from(folders).sort((a, b) => a.localeCompare(b, "fr"));
  }

  private isNoteActive(path: string): boolean {
    if (this.activeNotePath === path) {
      return this.activeNoteStatus === "active";
    }
    const findNode = (nodes: FileNode[]): FileNode | null => {
      for (const node of nodes) {
        if (node.path === path && !node.isDir) return node;
        if (node.isDir) {
          const found = findNode(node.children);
          if (found) return found;
        }
      }
      return null;
    };
    return findNode(this.tree)?.status === "active";
  }

  private scheduleAutoReindex(path: string) {
    if (!this.rootPath || !this.isNoteActive(path)) return;
    if (this.reindexTimers[path]) clearTimeout(this.reindexTimers[path]);
    const root = this.rootPath;
    this.reindexTimers[path] = setTimeout(async () => {
      delete this.reindexTimers[path];
      if (!this.rootPath || this.rootPath !== root || this.embeddingNotes[path]) return;
      try {
        this.embeddingNotes = { ...this.embeddingNotes, [path]: true };
        await ensureNoteEmbedded({
          rootPath: root,
          relativePath: path,
          baseUrl: promptsStore.settings.ollamaUrl,
          embeddingModel: promptsStore.settings.embeddingModel,
        });
      } catch {
        // Silencieux : search_active_embeddings resynchronisera à la prochaine recherche si Ollama était hors-ligne
      } finally {
        this.embeddingNotes = { ...this.embeddingNotes, [path]: false };
      }
    }, 1200);
  }

  get isActiveNoteLocked(): boolean {
    return this.activeNotePath ? Boolean(this.lockedNotes[this.activeNotePath]) : false;
  }

  get isActiveNoteDirty(): boolean {
    return this.activeNotePath ? Boolean(this.dirtyNotes[this.activeNotePath]) : false;
  }

  get hasDirtyNotes(): boolean {
    return this.openTabs.some((t) => Boolean(this.dirtyNotes[t]));
  }

  get dirtyTabPaths(): string[] {
    return this.openTabs.filter((t) => Boolean(this.dirtyNotes[t]));
  }

  isNoteLocked(path: string): boolean {
    return Boolean(this.lockedNotes[path]);
  }

  isNoteDirty(path: string): boolean {
    return Boolean(this.dirtyNotes[path]);
  }

  isEmbeddingNote(path: string): boolean {
    return Boolean(this.embeddingNotes[path]);
  }

  setNoteLocked(path: string, locked: boolean) {
    this.lockedNotes = { ...this.lockedNotes, [path]: locked };
  }

  pinTab(path: string) {
    if (this.previewTabPath === path) {
      this.previewTabPath = null;
    }
  }

  async init() {
    if (this.rootPath) {
      await this.refreshTree();
    }
  }

  private resetWorkspaceState() {
    for (const timer of Object.values(this.saveTimers)) {
      clearTimeout(timer);
    }
    this.saveTimers = {};
    this.openTabs = [];
    this.previewTabPath = null;
    this.noteContents = {};
    this.savedContents = {};
    this.dirtyNotes = {};
    this.lockedNotes = {};
    this.embeddingNotes = {};
    this.activeNotePath = null;
    this.activeNoteContent = "";
    this.activeNoteStatus = "idle";
    this.pendingJump = null;
    this.error = null;
  }

  async openFolder() {
    try {
      this.error = null;
      const picked = await pickRootDirectory();
      if (!picked) return;
      this.rootPath = picked;
      localStorage.setItem(LAST_ROOT_KEY, picked);
      this.resetWorkspaceState();
      await this.refreshTree();
    } catch (e) {
      this.error = String(e);
    }
  }

  closeWorkspace() {
    this.rootPath = null;
    this.tree = [];
    localStorage.removeItem(LAST_ROOT_KEY);
    this.resetWorkspaceState();
  }

  async jumpToNoteSnippet(relativePath: string, text: string) {
    await this.selectNote(relativePath, false);
    this.pendingJump = {
      path: relativePath,
      text,
      nonce: Date.now() + Math.random(),
    };
  }

  clearPendingJump() {
    this.pendingJump = null;
  }

  async refreshTree() {
    if (!this.rootPath) return;
    this.isLoadingTree = true;
    this.error = null;
    try {
      this.tree = await listNotesTree(this.rootPath);
      if (this.activeNotePath) {
        this.activeNoteStatus = findStatusInTree(this.tree, this.activeNotePath) ?? "idle";
      }
    } catch (e) {
      this.error = String(e);
    } finally {
      this.isLoadingTree = false;
    }
  }

  async selectNote(relativePath: string, pin = false) {
    if (!this.rootPath) return;
    if (
      promptsStore.settings.autoSave &&
      this.activeNotePath &&
      this.saveTimers[this.activeNotePath]
    ) {
      clearTimeout(this.saveTimers[this.activeNotePath]);
      delete this.saveTimers[this.activeNotePath];
      await this.flushSave(this.activeNotePath);
    }

    try {
      this.error = null;
      const alreadyOpen = this.openTabs.includes(relativePath);

      if (alreadyOpen) {
        if (pin && this.previewTabPath === relativePath) {
          this.previewTabPath = null;
        }
        const content = this.noteContents[relativePath] ?? (await readNote(this.rootPath, relativePath));
        this.noteContents[relativePath] = content;
        this.activeNotePath = relativePath;
        this.activeNoteContent = content;
        this.activeNoteStatus = findStatusInTree(this.tree, relativePath) ?? "idle";
        return;
      }

      const content = await readNote(this.rootPath, relativePath);
      this.noteContents[relativePath] = content;
      this.savedContents[relativePath] = content;
      this.dirtyNotes = { ...this.dirtyNotes, [relativePath]: false };

      if (!pin) {
        if (this.previewTabPath && !this.dirtyNotes[this.previewTabPath]) {
          const oldPreview = this.previewTabPath;
          const idx = this.openTabs.indexOf(oldPreview);
          if (idx !== -1) {
            const nextTabs = [...this.openTabs];
            nextTabs[idx] = relativePath;
            this.openTabs = nextTabs;
          } else {
            this.openTabs = [...this.openTabs, relativePath];
          }
          delete this.noteContents[oldPreview];
          delete this.savedContents[oldPreview];
        } else {
          this.openTabs = [...this.openTabs, relativePath];
        }
        this.previewTabPath = relativePath;
      } else {
        this.openTabs = [...this.openTabs, relativePath];
      }

      this.activeNotePath = relativePath;
      this.activeNoteContent = content;
      this.activeNoteStatus = findStatusInTree(this.tree, relativePath) ?? "idle";
    } catch (e) {
      this.error = String(e);
    }
  }

  async closeTab(relativePath: string) {
    if (this.saveTimers[relativePath]) {
      clearTimeout(this.saveTimers[relativePath]);
      delete this.saveTimers[relativePath];
    }

    const idx = this.openTabs.indexOf(relativePath);
    if (idx === -1) return;

    const nextTabs = this.openTabs.filter((t) => t !== relativePath);
    this.openTabs = nextTabs;
    if (this.previewTabPath === relativePath) {
      this.previewTabPath = null;
    }
    delete this.noteContents[relativePath];
    delete this.savedContents[relativePath];
    const nextDirty = { ...this.dirtyNotes };
    delete nextDirty[relativePath];
    this.dirtyNotes = nextDirty;

    if (this.activeNotePath === relativePath) {
      if (nextTabs.length === 0) {
        this.activeNotePath = null;
        this.activeNoteContent = "";
      } else {
        const nextPath = nextTabs[Math.min(idx, nextTabs.length - 1)];
        await this.selectNote(nextPath);
      }
    }
  }

  updateContent(nextContent: string) {
    if (!this.activeNotePath) return;
    this.updateNoteContentForPath(this.activeNotePath, nextContent);
  }

  updateNoteContentForPath(path: string, nextContent: string) {
    this.noteContents[path] = nextContent;
    if (this.activeNotePath === path) {
      this.activeNoteContent = nextContent;
    }
    if (this.previewTabPath === path) {
      this.previewTabPath = null;
    }

    const isDirty = nextContent !== (this.savedContents[path] ?? nextContent);
    if (this.dirtyNotes[path] !== isDirty) {
      this.dirtyNotes = { ...this.dirtyNotes, [path]: isDirty };
    }

    if (promptsStore.settings.autoSave) {
      if (this.saveTimers[path]) clearTimeout(this.saveTimers[path]);
      this.saveTimers[path] = setTimeout(() => {
        delete this.saveTimers[path];
        void this.flushSave(path);
      }, 450);
    }
  }

  async flushSave(path = this.activeNotePath) {
    if (!this.rootPath || !path) return;
    const content = this.noteContents[path];
    if (content === undefined) return;
    this.isSaving = true;
    try {
      await writeNote(this.rootPath, path, content);
      this.savedContents[path] = content;
      this.dirtyNotes = { ...this.dirtyNotes, [path]: false };
      this.scheduleAutoReindex(path);
    } catch (e) {
      this.error = String(e);
    } finally {
      this.isSaving = false;
    }
  }

  async saveAllDirty() {
    for (const path of this.dirtyTabPaths) {
      await this.flushSave(path);
    }
  }

  async toggleStatus(relativePath: string, current: NoteStatus) {
    if (!this.rootPath || this.embeddingNotes[relativePath]) return;
    const next: NoteStatus = current === "active" ? "idle" : "active";
    this.error = null;

    try {
      if (next === "active") {
        if (this.saveTimers[relativePath]) {
          clearTimeout(this.saveTimers[relativePath]);
          delete this.saveTimers[relativePath];
        }
        await this.flushSave(relativePath);
        this.embeddingNotes = { ...this.embeddingNotes, [relativePath]: true };
        await ensureNoteEmbedded({
          rootPath: this.rootPath,
          relativePath,
          baseUrl: promptsStore.settings.ollamaUrl,
          embeddingModel: promptsStore.settings.embeddingModel,
        });
      }

      await setNoteStatus(this.rootPath, relativePath, next);
      if (this.activeNotePath === relativePath) {
        this.activeNoteStatus = next;
      }
      await this.refreshTree();
    } catch (e) {
      this.error = `Activation impossible (embedding échoué) : ${String(e)}`;
    } finally {
      this.embeddingNotes = { ...this.embeddingNotes, [relativePath]: false };
    }
  }

  async setDirectoryNotesStatus(dirNode: FileNode, targetStatus: NoteStatus) {
    if (!this.rootPath || !dirNode.isDir) return;
    const notesToUpdate = collectNotesInDir(dirNode).filter(
      (n) => n.status !== targetStatus && !this.embeddingNotes[n.path]
    );
    if (notesToUpdate.length === 0) return;

    this.error = null;
    let firstError: string | null = null;

    for (const note of notesToUpdate) {
      try {
        if (targetStatus === "active") {
          if (this.saveTimers[note.path]) {
            clearTimeout(this.saveTimers[note.path]);
            delete this.saveTimers[note.path];
          }
          await this.flushSave(note.path);
          this.embeddingNotes = { ...this.embeddingNotes, [note.path]: true };
          await ensureNoteEmbedded({
            rootPath: this.rootPath,
            relativePath: note.path,
            baseUrl: promptsStore.settings.ollamaUrl,
            embeddingModel: promptsStore.settings.embeddingModel,
          });
        }

        await setNoteStatus(this.rootPath, note.path, targetStatus);
        if (this.activeNotePath === note.path) {
          this.activeNoteStatus = targetStatus;
        }
      } catch (e) {
        if (!firstError) {
          firstError = `Erreur sur ${note.path} : ${String(e)}`;
        }
      } finally {
        if (targetStatus === "active") {
          this.embeddingNotes = { ...this.embeddingNotes, [note.path]: false };
        }
      }
    }

    await this.refreshTree();
    if (firstError) {
      this.error = firstError;
    }
  }

  async reindexNote(relativePath: string) {
    if (!this.rootPath || this.embeddingNotes[relativePath]) return;
    this.error = null;
    try {
      if (this.saveTimers[relativePath]) {
        clearTimeout(this.saveTimers[relativePath]);
        delete this.saveTimers[relativePath];
      }
      await this.flushSave(relativePath);
      this.embeddingNotes = { ...this.embeddingNotes, [relativePath]: true };
      await ensureNoteEmbedded({
        rootPath: this.rootPath,
        relativePath,
        baseUrl: promptsStore.settings.ollamaUrl,
        embeddingModel: promptsStore.settings.embeddingModel,
        forceReindex: true,
      });
    } catch (e) {
      this.error = `Réindexation échouée : ${String(e)}`;
    } finally {
      this.embeddingNotes = { ...this.embeddingNotes, [relativePath]: false };
    }
  }

  async createNote(fileName: string, dirPath?: string) {
    if (!this.rootPath) return;
    const trimmed = fileName.trim().replace(/^[\\/]+/, "");
    const cleanFile = trimmed.endsWith(".md") ? trimmed : `${trimmed}.md`;
    if (!cleanFile || cleanFile === ".md") return;
    const targetPath = dirPath ? `${dirPath}/${cleanFile}` : cleanFile;
    const title = cleanFile.replace(/\.md$/i, "").split("/").pop() ?? "Nouvelle note";
    try {
      this.error = null;
      const initial = `# ${title}\n\n`;
      await writeNote(this.rootPath, targetPath, initial);
      this.noteContents[targetPath] = initial;
      this.savedContents[targetPath] = initial;
      await this.refreshTree();
      await this.selectNote(targetPath, true);
    } catch (e) {
      this.error = String(e);
    }
  }

  private remapNotePathInState(oldPath: string, newPath: string) {
    this.openTabs = this.openTabs.map((t) => (t === oldPath ? newPath : t));
    if (this.previewTabPath === oldPath) this.previewTabPath = newPath;
    if (this.activeNotePath === oldPath) this.activeNotePath = newPath;

    if (this.noteContents[oldPath] !== undefined) {
      this.noteContents[newPath] = this.noteContents[oldPath];
      delete this.noteContents[oldPath];
    }
    if (this.savedContents[oldPath] !== undefined) {
      this.savedContents[newPath] = this.savedContents[oldPath];
      delete this.savedContents[oldPath];
    }
    if (this.dirtyNotes[oldPath] !== undefined) {
      const nextDirty = { ...this.dirtyNotes, [newPath]: this.dirtyNotes[oldPath] };
      delete nextDirty[oldPath];
      this.dirtyNotes = nextDirty;
    }
    if (this.lockedNotes[oldPath] !== undefined) {
      const nextLocked = { ...this.lockedNotes, [newPath]: this.lockedNotes[oldPath] };
      delete nextLocked[oldPath];
      this.lockedNotes = nextLocked;
    }
    if (this.embeddingNotes[oldPath] !== undefined) {
      const nextEmb = { ...this.embeddingNotes, [newPath]: this.embeddingNotes[oldPath] };
      delete nextEmb[oldPath];
      this.embeddingNotes = nextEmb;
    }
  }

  async renameNote(oldPath: string, newBaseName: string): Promise<boolean> {
    if (!this.rootPath) return false;
    const cleanBase = newBaseName.trim().replace(/\.md$/i, "");
    if (!cleanBase || /[\\/]/.test(cleanBase)) {
      this.error = "Nom de note invalide (ne doit pas contenir / ou \\).";
      return false;
    }

    const parts = oldPath.split("/");
    parts[parts.length - 1] = `${cleanBase}.md`;
    const newPath = parts.join("/");
    if (newPath === oldPath) return true;

    try {
      this.error = null;
      if (this.saveTimers[oldPath]) {
        clearTimeout(this.saveTimers[oldPath]);
        delete this.saveTimers[oldPath];
        await this.flushSave(oldPath);
      }

      const resolvedNewPath = await renameNoteApi(this.rootPath, oldPath, newPath);
      this.remapNotePathInState(oldPath, resolvedNewPath);
      await this.refreshTree();
      return true;
    } catch (e) {
      this.error = String(e);
      return false;
    }
  }

  async moveNote(oldPath: string, targetDirPath: string): Promise<boolean> {
    if (!this.rootPath) return false;
    const fileName = oldPath.split("/").pop() ?? oldPath;
    const newPath = targetDirPath ? `${targetDirPath}/${fileName}` : fileName;
    if (newPath === oldPath) return true;

    try {
      this.error = null;
      if (this.saveTimers[oldPath]) {
        clearTimeout(this.saveTimers[oldPath]);
        delete this.saveTimers[oldPath];
        await this.flushSave(oldPath);
      }

      const resolvedNewPath = await renameNoteApi(this.rootPath, oldPath, newPath);
      this.remapNotePathInState(oldPath, resolvedNewPath);
      await this.refreshTree();
      return true;
    } catch (e) {
      this.error = String(e);
      return false;
    }
  }

  async createDirectory(dirName: string, parentDirPath?: string): Promise<boolean> {
    if (!this.rootPath) return false;
    const clean = dirName.trim().replace(/^[\\/]+|[\\/]+$/g, "");
    if (!clean || /[\\/]/.test(clean)) {
      this.error = "Nom de dossier invalide.";
      return false;
    }
    const targetPath = parentDirPath ? `${parentDirPath}/${clean}` : clean;
    try {
      this.error = null;
      await createDirectoryApi(this.rootPath, targetPath);
      await this.refreshTree();
      return true;
    } catch (e) {
      this.error = String(e);
      return false;
    }
  }

  async renameDirectory(oldDirPath: string, newDirName: string): Promise<boolean> {
    if (!this.rootPath) return false;
    const clean = newDirName.trim();
    if (!clean || /[\\/]/.test(clean)) {
      this.error = "Nom de dossier invalide (ne doit pas contenir / ou \\).";
      return false;
    }
    const parts = oldDirPath.split("/");
    parts[parts.length - 1] = clean;
    const newDirPath = parts.join("/");
    if (newDirPath === oldDirPath) return true;

    try {
      this.error = null;
      const prefix = `${oldDirPath}/`;
      const affected = this.openTabs.filter((t) => t.startsWith(prefix));
      for (const path of affected) {
        if (this.saveTimers[path]) {
          clearTimeout(this.saveTimers[path]);
          delete this.saveTimers[path];
          await this.flushSave(path);
        }
      }

      const resolvedNewDir = await renameDirectoryApi(this.rootPath, oldDirPath, newDirPath);
      for (const oldPath of affected) {
        const rest = oldPath.slice(prefix.length);
        this.remapNotePathInState(oldPath, `${resolvedNewDir}/${rest}`);
      }
      await this.refreshTree();
      return true;
    } catch (e) {
      this.error = String(e);
      return false;
    }
  }

  async deleteNote(relativePath: string) {
    if (!this.rootPath) return;
    try {
      this.error = null;
      if (this.saveTimers[relativePath]) {
        clearTimeout(this.saveTimers[relativePath]);
        delete this.saveTimers[relativePath];
      }
      await deleteNoteApi(this.rootPath, relativePath);
      await this.closeTab(relativePath);
      const nextLocked = { ...this.lockedNotes };
      delete nextLocked[relativePath];
      this.lockedNotes = nextLocked;
      await this.refreshTree();
    } catch (e) {
      this.error = String(e);
    }
  }

  async deleteDirectory(dirPath: string) {
    if (!this.rootPath) return;
    try {
      this.error = null;
      const prefix = `${dirPath}/`;
      const affectedTabs = this.openTabs.filter((t) => t === dirPath || t.startsWith(prefix));
      for (const tab of affectedTabs) {
        await this.closeTab(tab);
      }
      await deleteDirectoryApi(this.rootPath, dirPath);
      await this.refreshTree();
    } catch (e) {
      this.error = String(e);
    }
  }
}

export const workspaceStore = new WorkspaceStore();
