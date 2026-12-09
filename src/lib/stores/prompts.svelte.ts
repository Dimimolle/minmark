export interface ButtonAiAction {
  label: string;
  prompt: string;
}

export interface SelectionAiAction {
  id: string;
  label: string;
  prompt: string;
}

export interface PromptSettings {
  ollamaUrl: string;
  model: string;
  embeddingModel: string;
  autoSave: boolean;
  ragTopK: number;
  ragMinScore: number;
  ragEnableRerank: boolean;
  ragEnableRewrite: boolean;
  formatAllButton: ButtonAiAction;
  summarizeNoteButton: ButtonAiAction;
  selectionActions: SelectionAiAction[];
  customSelectionPrefix: string;
  chatSystem: string;
}

export const DEFAULT_PROMPTS: PromptSettings = {
  ollamaUrl: "http://127.0.0.1:11434",
  model: "llama3.2",
  embeddingModel: "bge-m3:latest",
  autoSave: false,
  ragTopK: 6,
  ragMinScore: 0.25,
  ragEnableRerank: true,
  ragEnableRewrite: true,
  formatAllButton: {
    label: "Formater l'intégralité",
    prompt:
      "Reformate l'intégralité de cette note en Markdown propre, clair et bien structuré (titres, listes, mise en valeur), sans perdre aucune information ni ajouter de commentaire superflu. Renvoie uniquement le Markdown.",
  },
  summarizeNoteButton: {
    label: "Générer un résumé",
    prompt:
      "Génère un résumé structuré et synthétique en français de cette note Markdown (points clés + actions éventuelles). Renvoie uniquement le résumé en Markdown.",
  },
  selectionActions: [
    {
      id: "summarize",
      label: "Résumer",
      prompt:
        "Résume ce passage de manière concise en français en conservant les idées essentielles. Renvoie uniquement le texte résultant.",
    },
    {
      id: "shorten",
      label: "Raccourcir",
      prompt:
        "Raccourcis et rends plus percutant ce passage en français sans en altérer le sens. Renvoie uniquement le texte résultant.",
    },
    {
      id: "table",
      label: "Convertir en tableau",
      prompt:
        "Convertis les informations de ce passage en un tableau Markdown propre et lisible (en-têtes clairs). Renvoie uniquement le tableau Markdown.",
    },
  ],
  customSelectionPrefix:
    "Applique la consigne suivante au texte fourni et renvoie uniquement le résultat en Markdown :",
  chatSystem:
    "Tu es un assistant de prise de notes précis et concis. Appuie-toi uniquement sur le contexte des notes fourni pour répondre en français, en citant le nom des notes pertinentes.",
};

const STORAGE_KEY = "minmark_settings_v2";

function cloneDefaults(): PromptSettings {
  return {
    ...DEFAULT_PROMPTS,
    formatAllButton: { ...DEFAULT_PROMPTS.formatAllButton },
    summarizeNoteButton: { ...DEFAULT_PROMPTS.summarizeNoteButton },
    selectionActions: DEFAULT_PROMPTS.selectionActions.map((a) => ({ ...a })),
  };
}

function loadInitialSettings(): PromptSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return cloneDefaults();
    const parsed = JSON.parse(raw) as Partial<PromptSettings>;
    const defaults = cloneDefaults();
    return {
      ollamaUrl: parsed.ollamaUrl?.trim() || defaults.ollamaUrl,
      model: parsed.model?.trim() || defaults.model,
      embeddingModel: parsed.embeddingModel?.trim() || defaults.embeddingModel,
      autoSave: typeof parsed.autoSave === "boolean" ? parsed.autoSave : defaults.autoSave,
      ragTopK:
        typeof parsed.ragTopK === "number" && parsed.ragTopK >= 1 && parsed.ragTopK <= 20
          ? parsed.ragTopK
          : defaults.ragTopK,
      ragMinScore:
        typeof parsed.ragMinScore === "number" &&
        parsed.ragMinScore >= 0 &&
        parsed.ragMinScore <= 0.9
          ? parsed.ragMinScore
          : defaults.ragMinScore,
      ragEnableRerank:
        typeof parsed.ragEnableRerank === "boolean"
          ? parsed.ragEnableRerank
          : defaults.ragEnableRerank,
      ragEnableRewrite:
        typeof parsed.ragEnableRewrite === "boolean"
          ? parsed.ragEnableRewrite
          : defaults.ragEnableRewrite,
      formatAllButton: {
        label: parsed.formatAllButton?.label || defaults.formatAllButton.label,
        prompt: parsed.formatAllButton?.prompt || defaults.formatAllButton.prompt,
      },
      summarizeNoteButton: {
        label: parsed.summarizeNoteButton?.label || defaults.summarizeNoteButton.label,
        prompt: parsed.summarizeNoteButton?.prompt || defaults.summarizeNoteButton.prompt,
      },
      selectionActions: Array.isArray(parsed.selectionActions)
        ? parsed.selectionActions
        : defaults.selectionActions,
      customSelectionPrefix: parsed.customSelectionPrefix || defaults.customSelectionPrefix,
      chatSystem: parsed.chatSystem || defaults.chatSystem,
    };
  } catch {
    return cloneDefaults();
  }
}

class PromptsStore {
  settings = $state<PromptSettings>(loadInitialSettings());

  save(next: PromptSettings) {
    this.settings = {
      ...next,
      ollamaUrl: next.ollamaUrl.trim() || DEFAULT_PROMPTS.ollamaUrl,
      formatAllButton: { ...next.formatAllButton },
      summarizeNoteButton: { ...next.summarizeNoteButton },
      selectionActions: next.selectionActions.map((a) => ({ ...a })),
    };
    localStorage.setItem(STORAGE_KEY, JSON.stringify(this.settings));
  }

  reset() {
    this.save(cloneDefaults());
  }
}

export const promptsStore = new PromptsStore();
