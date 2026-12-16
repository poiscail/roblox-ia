<img src="logo.png" alt="" width="96">

# Brickmind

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

## Étapes 2 à 4 : IA, agents, catalogue, stats

- **Réglages** : colle une clé gratuite Gemini (aistudio.google.com/apikey) et/ou Groq (console.groq.com/keys). Si l'une atteint sa limite, l'autre prend le relais. Le modèle peut être changé sans recompiler.
- **Agents IA** : décris ton jeu. Le chef découpe la demande, les agents Map, UI et Scripts écrivent chacun leur code Luau en parallèle. Tu appliques ou rejettes chaque proposition (Ctrl+Z dans Studio pour annuler).
- **Catalogue** : recherche de modèles gratuits du Creator Store, insertion devant la caméra.
- **Stats** : avancement de la place ouverte (pièces, scripts, interfaces) et visites, joueurs, favoris de tes jeux publiés (id utilisateur Roblox dans Réglages).

Code : `src/ai.rs` (IA), `src/agents.rs` (agents), `src/roblox.rs` (API web Roblox), `src/theme.rs` (thème).

## Modèles 3D (Sculta)

Page **Modèles 3D** : décris un objet, l'IA écrit du Sculta-Pipe et l'outil [Sculta](https://github.com/wrong-nebula/sculta) le transforme en `.glb`, `.obj` et aperçu `.png` (dans `%APPDATA%\RobloxIA\modeles`). Dans Studio : Fichier > Importer 3D, puis choisis le `.glb`.
Le bouton **Installer Sculta** lance l'installeur officiel (`%LOCALAPPDATA%\sculta\bin`). Sculta est sous GPL-3 : l'appli l'appelle comme programme externe, son code n'est pas copié ici.
