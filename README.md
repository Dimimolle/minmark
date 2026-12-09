# MinMark

Application de prise de notes Markdown légère et autonome (Tauri v2 + Svelte 5 + Rust), avec éditeur WYSIWYG, chat IA local via **Ollama** et recherche sémantique (**RAG**).

---

## Mémo des commandes

### 1. Installer les dépendances (première fois)
```powershell
npm install
```

### 2. Lancer en mode développement (sans compiler le bundle final)
```powershell
npm run tauri dev
```
> Lance le serveur Vite avec rechargement à chaud et ouvre l'application Tauri.  
> *(Évite `npm run dev` seul : l'application a besoin du backend Rust/Tauri pour accéder aux fichiers et aux embeddings.)*

### 3. Compiler l'exécutable et les installateurs
```powershell
npm run tauri build
```
Les fichiers générés sous Windows se trouvent dans :
- **Exécutable portable :** `src-tauri/target/release/minmark.exe`
- **Installateur NSIS :** `src-tauri/target/release/bundle/nsis/MinMark_0.1.0_x64-setup.exe`
- **Installateur MSI :** `src-tauri/target/release/bundle/msi/MinMark_0.1.0_x64_en-US.msi`

### 4. Vérifications rapides (typecheck & compilation)
```powershell
npm run check      # Vérification Svelte / TypeScript (svelte-check)
npm run build      # Build frontend Vite uniquement
```
```powershell
cd src-tauri
cargo check        # Vérification rapide du code Rust
```

---

## Prérequis

- **Node.js** (avec `npm`)
- **Rust** (`rustup` / `cargo`) et les prérequis Tauri v2 (sous Windows : *WebView2* et *Visual Studio C++ Build Tools*)
- **Ollama** installé et lancé en local sur `http://127.0.0.1:11434` pour utiliser :
  - le chat IA et les actions IA sur la sélection,
  - le calcul des embeddings et la recherche sémantique (RAG).

---

## Fonctionnalités principales

- **Espace de travail local** : ouverture et fermeture d'un dossier de notes `.md`, gestion par onglets (aperçu au simple clic, épinglage au double-clic), sauvegarde automatique et manuelle.
- **Explorateur de fichiers** :
  - création de notes et de dossiers (en haut de la barre latérale ou via clic droit sur un dossier),
  - renommage de notes et de dossiers (clic droit ou `F2`),
  - déplacement de notes par glisser-déposer ou via le menu contextuel *Déplacer vers...*,
  - suppression avec confirmation vers la corbeille système (`trash`).
- **Gestion RAG (`Active` / `Idle`)** :
  - passage en `Active` ou `Idle` note par note ou sur tout un répertoire (clic droit sur un dossier),
  - les métadonnées et vecteurs d'embeddings sont stockés dans le sous-dossier `.minmark/` du coffre (`state.json` et `embeddings.json`).
- **Chat IA & Sources cliquables** :
  - interrogation de la note ouverte ou de toutes les notes `Active` (RAG),
  - clic sur une source RAG pour ouvrir la note et défiler directement jusqu'à l'extrait correspondant.

---

## Raccourcis clavier utiles

- `Ctrl + S` (ou `Cmd + S`) : enregistrer la note active
- `F2` : renommer la note ou le dossier sélectionné
- `Échap` : fermer un menu contextuel / annuler un renommage ou une création en cours
- Clic molette sur un onglet : fermer l'onglet
- Double-clic sur un onglet : épingler l'onglet

---

## Contributeurs

- **Dimimolle**
- **Antigravity** (assistant IA)
