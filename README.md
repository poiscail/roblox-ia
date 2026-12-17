# Roblox IA

Appli de bureau en Rust qui crée des jeux Roblox avec des IA gratuites, directement dans Studio.

- **Agents IA** : tu décris ton jeu, un chef de projet découpe le travail, puis les agents travaillent chacun à leur tour : Assets (modèles tout faits du Creator Store), Map, Données (sauvegarde DataStore, leaderstats), Économie (monnaie, boutique, game pass), Scripts, PNJ (personnages avec dialogues, quêtes et comportement : immobile, patrouille ou suivre), Interface et Son (musique et bruitages trouvés avec AssetService:SearchAudio). Chacun écrit son code Luau et l'envoie dans Studio. Les règles des agents Données et Économie reprennent [agency-agents](https://github.com/msitarzewski/agency-agents) (MIT). Si Studio renvoie une erreur, l'agent corrige une fois.
- **Catalogue** : recherche dans le Creator Store (modèles, meshes, images, plugins) et insertion en un clic dans Studio.
- **Mes jeux** : avancement de chaque jeu (Map, Interface, Scripts, Tests, Publication, coché automatiquement par les agents) et stats Roblox une fois publié (visites, joueurs en ligne, favoris, j'aime). Le bouton « Conseils d'équilibrage » demande à l'agent Équilibrage des réglages chiffrés (difficulté, prix, récompenses) tirés de ces stats ; « Donner aux agents » en fait une demande pour les agents.
- **Studio** : tout passe par le serveur MCP officiel de Studio (agents, catalogue, pages Construire et Code, voyant de connexion), avec test automatique du jeu : l'agent lit les erreurs de la console et corrige. Plus besoin de plugin.
- **Agent Testeur** : une fois les agents finis, il lance le jeu, fait marcher et sauter le personnage sur la map, lit la console, vérifie le sol sous le point d'apparition et l'interface, capture l'écran (`%APPDATA%\RobloxIA\tests\capture.png`), puis renvoie chaque bug à l'agent qui a écrit le code fautif. 3 corrections au plus ; s'il réussit, l'étape « Tests » est cochée. Idées reprises de [BloxForge](https://github.com/princeofscale/bloxforge) (MIT).
- **Bibliothèque** : sélectionne des objets dans Studio (script, interface, modèle) et garde-les ; un clic les remet dans un autre jeu, au même endroit (Workspace, StarterGui…). Fichiers `.rbxm` dans `%APPDATA%\RobloxIA\bibliotheque`, glissables aussi à la main dans Studio.
- **Export Rojo** (page Bibliothèque) : tout le jeu en fichiers dans `%APPDATA%\RobloxIA\rojo\<jeu>` (scripts en `.luau`, le reste en `.rbxm`, plus `default.project.json`), à mettre sur GitHub. Conversion faite par `rojo syncback` : il faut [Rojo](https://github.com/rojo-rbx/rojo) 7.7 ou plus (`rokit add rojo-rbx/rojo`). Le terrain et les réglages des services ne sont pas exportés.
- **Doc Roblox** : chaque agent reçoit les extraits utiles de la doc officielle pour IA (best-practices.json, index de l'API), gardée en cache dans `%LOCALAPPDATA%\RobloxIA\docs`.
- **Réglages** : l'IA utilisée. Pollinations par défaut (gratuit, sans clé) ; Groq ou Gemini (clé gratuite) ; Ollama (local).

## Page Projet (mémoire par jeu)

Choisis le jeu actif (la liste de « Mes jeux »). Chaque jeu garde, dans `%APPDATA%\RobloxIA\donnees.json` :

- le **plan** du jeu (texte libre, modifiable) ;
- l'**arbre de la place** lu dans Studio (bouton « Rafraîchir depuis Studio », relu aussi à chaque message) ;
- les **images de référence** : glisse la capture d'un jeu que tu aimes dans la fenêtre, une IA qui voit les images (Gemini, Groq ou OpenRouter, clé gratuite) en tire le style (couleurs, matériaux, ambiance, interface). Ce style, modifiable, est donné au chef et aux agents à chaque demande. Copies réduites dans `%APPDATA%\RobloxIA\references` ;
- les **décisions** (ajout/suppression à la main, ou proposées par le chef) ;
- le **travail des agents** (tâche, résumé, code Luau, appliqué ou erreur), rangé par agent ;
- le **chat** avec le chef.

Chat continu : chaque message va au chef, qui reçoit le plan, les décisions, l'arbre de la place et les derniers messages. Il répond lui-même ou confie des tâches aux agents (Assets, Map, Données, Économie, Scripts, PNJ, Interface, Son, Modèles 3D), qui construisent dans Studio comme sur la page Agents (avec correction automatique). Le résultat s'ajoute au chat et à la mémoire du jeu.

**Nouveau jeu depuis une phrase** : en haut de la page Projet, tape « un obby dans l'espace » puis « Créer le jeu ». Le chef écrit la fiche de jeu ; tu la modifies si besoin, puis « Valider et tout construire » : les agents construisent tout le plan dans Studio et le jeu est testé.

## Publier et suivre

- **Page Publier** (jeu actif) : liste « prêt à publier ». Plan, étapes et test viennent de la mémoire du jeu ; « Vérifier dans Studio » compte les erreurs de la console, les points d'apparition et les interfaces mal adaptées au mobile (tailles en pixels, boutons de moins de 40 px).
- **Icône IA** : image gratuite de Pollinations (sans clé, petit logo dans un coin) d'après le nom et le plan, en PNG 512×512 dans `%APPDATA%\RobloxIA\icones`, à envoyer sur le Creator Hub.
- **Description IA** : écrite par l'IA (français + anglais), modifiable, bouton Copier.
- **Mes jeux** : l'appli note les stats publiques chaque jour ; courbe des visites par jour, alertes (visites en chute, favoris en baisse, plus personne en ligne, joueurs par jour en chute avec Analytics) et tableau pour comparer ses jeux.

**Annuler un travail** : avant que chaque agent touche à la place, l'appli en range une copie dans `ServerStorage/RobloxIA_Sauvegardes` (les 5 dernières sont gardées et enregistrées avec la place ; les scripts n'y tournent pas). Dans « Travail des agents », le bouton **Annuler** remet la place comme juste avant ce travail : les travaux faits après sont défaits aussi. Sont copiés : Workspace (sauf caméra), terrain, Lighting (objets et réglages principaux), ReplicatedStorage, ServerScriptService, ServerStorage, StarterGui, StarterPack, SoundService et les scripts de StarterPlayer.

## Activer le serveur MCP de Studio (obligatoire)

Dans Roblox Studio : ouvrir **Assistant**, cliquer sur **…** > **Manage MCP Servers**, activer **Enable Studio as MCP server**. L'appli lance alors le serveur via `%LOCALAPPDATA%\Roblox\mcp.bat` (fourni avec Studio).

## Lancer (Windows)

1. Installer Rust : https://rustup.rs
2. Dans ce dossier : `cargo run --release`
3. Activer le serveur MCP de Studio (voir plus haut) et ouvrir une place.
4. En moins de 10 s, la carte en bas du menu passe au vert « Studio connecté ». Cliquer **Créer la pièce dans Studio**.

L'ancien plugin maison (`RobloxIA.lua` dans `%LOCALAPPDATA%\Roblox\Plugins`) est supprimé tout seul au démarrage.

## Modèles 3D (Sculta)

Page « Modèles 3D » : décris un objet, l'IA écrit le modèle en langage Sculta-Pipe et [Sculta](https://github.com/wrong-nebula/sculta) le transforme en `.glb` / `.obj` avec un aperçu `.png`.

- Les fichiers sont rangés dans `%APPDATA%\RobloxIA\modeles`.
- Dans Studio : Fichier > Importer 3D, puis choisis le `.glb` (le bouton « Montrer le fichier » l'ouvre dans l'explorateur).
- Le bouton « Installer Sculta » lance l'installeur officiel (dans `%LOCALAPPDATA%\sculta\bin`).
- Sculta est sous licence GPL-3 : l'appli l'appelle comme programme externe, son code n'est pas copié ici.

## Traduction

Page « Traduction » : choisis les langues (codes Roblox, ex. `en, es, pt, de`). L'agent lit les textes des interfaces de `StarterGui`, les fait traduire par l'IA et les range dans `LocalizationService > RobloxIA_Traductions` : Roblox affiche alors chaque texte dans la langue du joueur, sans script. Une description du jeu peut aussi être traduite, à coller dans le Creator Dashboard > Localisation. La [traduction automatique de Roblox](https://create.roblox.com/docs/production/localization/automatic-translations) reste possible en plus.
## Événements saisonniers

Page « Événements » : choisis Nouvel An, Saint-Valentin, Pâques, Été, Halloween ou Noël (le prochain est présélectionné), ajoute une idée si tu veux, puis « Préparer l'événement ».

- L'IA crée le décor et une petite activité (objets à ramasser…) dans un dossier `Evenement_<Nom>_IA`, avec 3 essais si Studio renvoie une erreur.
- L'appli range ce dossier dans ServerStorage et pose un script du même nom dans ServerScriptService : il copie le dossier dans Workspace seulement pendant les dates (heure UTC), puis l'enlève.
- Pour tester hors dates : coche l'attribut « Forcer » du script.
- Le travail s'ajoute à la mémoire du jeu ouvert sur la page Projet.

## Comment ça marche

- `src/main.rs` : la fenêtre (egui) et ses pages ; `src/theme.rs` : le thème violet/noir/bleu.
- `src/ai.rs` : les agents (chef, map, interface, scripts) et l'appel à l'IA (format OpenAI).
- `src/references.rs` : images de référence (style tiré par une IA qui voit).
- `src/modeles3d.rs` : agent Modèles 3D (appelle Sculta).
- `src/traduction.rs` : agent Traduction (LocalizationTable + description).
- `src/evenements.rs` : agent Événements (calendrier, script qui allume l'événement aux bonnes dates).
- `src/testeur.rs` : agent Testeur (joue au jeu par MCP, renvoie les bugs aux agents).
- `src/bibliotheque.rs` : bibliothèque perso (SerializationService de Studio, format .rbxm).
- `src/roblox.rs` : API publiques Roblox (Creator Store, stats des jeux).
- `src/equilibrage.rs` : agent Équilibrage (stats → réglages proposés).
- `src/mcp.rs` : client du serveur MCP officiel de Studio (crate `rmcp`) ; `tests/fake_studio_mcp.py` : faux Studio pour les tests.
- `src/docs.rs` : extraits de la doc officielle Roblox pour les agents.
- `src/publier.rs` : page Publier, icône et description IA, historique des stats et alertes.
- `src/projects.rs` : jeux suivis et réglages, sauvés dans `%APPDATA%\RobloxIA\donnees.json`.

## Lot 8 : terrain, lumière, tutoriel, historique, sécurité, performance, tableau de bord, installateur

- **Agents Terrain, Lumière et Tutoriel** (dans `ai::AGENTS`, 12 agents) : Terrain sculpte relief, eau et grottes avec l'API Terrain de Studio (FillBall, FillBlock, Air pour creuser) ; Lumière règle Lighting, Atmosphere, Sky, Clouds et un script jour/nuit `JourNuit_IA` ; Tutoriel crée l'accueil des nouveaux joueurs (`Tutoriel_IA` : bulles, flèches Beam, fini une seule fois grâce au DataStore `Tutoriel_v1`).
- **Historique** (page) : frise des versions du jeu actuel (une par travail d'agent, plus les versions enregistrées à la main), ce qui a changé, et « Revenir ici ». Un retour enregistre d'abord la version actuelle. La place garde les 10 dernières copies (`sauvegarde::MAX`).
- **Sécurité et perf** (page) : `src/securite.rs` lit tous les scripts par MCP et cherche RemoteEvent non vérifiés, montants venant du client, leaderstats changés côté client, backdoors (`require(id)`, `loadstring`, `getfenv`), puis « Corriger avec l'IA » réécrit les scripts fautifs. `src/performance.rs` compte pièces, scripts, lumières, effets et mémoire, donne des conseils et « Alléger la map » (StreamingEnabled, petites ombres, RenderFidelity auto, décor ancré). Les deux copient la place avant : annulable dans Historique.
- **Tableau de bord** (page) : tous les jeux, leur avancement, visites, joueurs, favoris, ce qui reste à faire et le dernier travail.

## Lot 9 : vitesse, cache, parallèle, bugs, modèles, quêtes, mises à jour

- **Démarrage plus rapide** : les stats des jeux ne sont demandées qu'à la première ouverture de « Mes jeux » ou du « Tableau de bord ».
- **Cache des réponses IA** : même modèle et mêmes messages = même réponse, sans rappeler l'IA (300 réponses gardées tant que l'appli tourne). Une réponse qui donne un code fautif est oubliée.
- **Agents en parallèle** : Terrain, Lumière et Son écrivent leur code en même temps que les autres ; l'envoi à Studio reste dans l'ordre (une sauvegarde par agent).
- **Mode « corriger ce bug »** (page Projet) : tu décris le bug, le Testeur écrit un test qui le reproduit pendant une partie, le confie à l'agent fautif, puis relance le test (3 corrections au plus). « Annuler » sur son travail défait les corrections.
- **Modèles de jeux** : Simulator, Horreur, Course et Combat en plus d'Obby et Tycoon.
- **Agent Quêtes et succès** : badges (ID à remplir, 0 = ignoré), récompense quotidienne avec série de jours, missions (DataStore `Quetes_v1`, BindableEvent `Avancer`).
- **Mises à jour auto** (`src/maj.rs`) : au démarrage, l'appli lit la dernière release GitHub ; si elle est plus récente, un bandeau propose « Installer et redémarrer » (télécharge `Brickmind-Setup.exe` et le lance). Dépôt privé : coller un jeton GitHub en lecture dans Réglages. La version vient du tag (`BRICKMIND_VERSION` dans le workflow).

## Installateur Windows

Pour obtenir `Brickmind-Setup.exe`, pousse un tag `v*` (ex. `git tag v0.1.0 && git push origin v0.1.0`) ou lance le workflow « Installateur Windows » à la main dans l'onglet Actions : le .exe est dans les artefacts, et joint à la release GitHub pour un tag. En local : `cargo build --release`, puis ouvre `installer\brickmind.iss` dans [Inno Setup](https://jrsoftware.org/isinfo.php) et compile (sortie dans `dist\`). L'installateur met Brickmind dans le menu Démarrer et installe Rojo et ffmpeg par winget (cases cochées par défaut) ; sans winget, il donne les liens pour les installer à la main.

Tests : `cargo test` (et `cargo test -- --ignored` pour tester en vrai l'IA et les API Roblox)

## Graphe du code (graphify)

`uv tool install graphifyy` puis `graphify update .` dans ce dossier (crée `graphify-out/`).
