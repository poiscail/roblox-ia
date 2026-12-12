# Roblox IA

Appli de bureau en Rust qui pilote Roblox Studio. Étape 1 : le socle (l'appli parle à Studio).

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
- `src/main.rs` : la fenêtre (egui).
- `plugin/RobloxIA.server.lua` : le plugin Studio, intégré dans l'exe.

Tests : `cargo test`

## Graphe du code (graphify)

`uv tool install graphifyy` puis `graphify update .` dans ce dossier (crée `graphify-out/`).
