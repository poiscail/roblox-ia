# Roblox IA

Appli de bureau en Rust qui crée des jeux Roblox avec des IA gratuites, directement dans Studio.

- **Agents IA** : tu décris ton jeu, un chef de projet découpe le travail, puis trois agents (Map, Interface, Scripts) écrivent chacun leur code Luau et l'envoient dans Studio. Si Studio renvoie une erreur, l'agent corrige une fois.
- **Catalogue** : recherche dans le Creator Store (modèles, meshes, images, plugins) et insertion en un clic dans Studio.
- **Mes jeux** : avancement de chaque jeu (Map, Interface, Scripts, Tests, Publication, coché automatiquement par les agents) et stats Roblox une fois publié (visites, joueurs en ligne, favoris, j'aime).
- **Studio** : passe par le serveur MCP officiel de Studio s'il est activé (avec test automatique du jeu : l'agent lit les erreurs de la console et corrige), sinon par le plugin maison.
- **Doc Roblox** : chaque agent reçoit les extraits utiles de la doc officielle pour IA (best-practices.json, index de l'API), gardée en cache dans `%LOCALAPPDATA%\RobloxIA\docs`.
- **Réglages** : l'IA utilisée. Pollinations par défaut (gratuit, sans clé) ; Groq ou Gemini (clé gratuite) ; Ollama (local).

## Activer le serveur MCP de Studio (recommandé)

Dans Roblox Studio : ouvrir **Assistant**, cliquer sur **…** > **Manage MCP Servers**, activer **Enable Studio as MCP server**. L'appli lance alors le serveur via `%LOCALAPPDATA%\Roblox\mcp.bat` (fourni avec Studio).

## Lancer (Windows)

1. Installer Rust : https://rustup.rs
2. Dans ce dossier : `cargo run --release`
3. Dans l'appli, cliquer **Installer le plugin Studio** (copie le plugin dans `%LOCALAPPDATA%\Roblox\Plugins`).
4. Ouvrir (ou redémarrer) Roblox Studio avec une place. Accepter la demande d'accès à `127.0.0.1` la première fois.
5. Le bandeau passe au vert « Studio connecté ». Cliquer **Créer la pièce dans Studio**.

Si rien ne se passe : dans la place, Paramètres du jeu > Sécurité > activer « Allow HTTP Requests ».
Chaque ordre s'annule avec Ctrl+Z dans Studio.

## Comment ça marche

- `src/bridge.rs` : petit serveur local sur 127.0.0.1:34872. Le plugin lit les ordres (`GET /poll`) et renvoie les résultats (`POST /result`).
- `src/main.rs` : la fenêtre (egui) et ses pages ; `src/theme.rs` : le thème violet/noir/bleu.
- `src/ai.rs` : les agents (chef, map, interface, scripts) et l'appel à l'IA (format OpenAI).
- `src/roblox.rs` : API publiques Roblox (Creator Store, stats des jeux).
- `src/mcp.rs` : client du serveur MCP officiel de Studio (crate `rmcp`) ; `tests/fake_studio_mcp.py` : faux Studio pour les tests.
- `src/docs.rs` : extraits de la doc officielle Roblox pour les agents.
- `src/projects.rs` : jeux suivis et réglages, sauvés dans `%APPDATA%\RobloxIA\donnees.json`.
- `plugin/RobloxIA.server.lua` : le plugin Studio, intégré dans l'exe.

Tests : `cargo test` (et `cargo test -- --ignored` pour tester en vrai l'IA et les API Roblox)

## Graphe du code (graphify)

`uv tool install graphifyy` puis `graphify update .` dans ce dossier (crée `graphify-out/`).
