//! Agents IA : un chef découpe la demande, puis un agent par domaine (terrain, assets, map, lumière, données,
//! économie, quêtes, multijoueur, scripts, PNJ, interface, tutoriel, son)
//! écrit du Luau qui part directement dans Studio. En cas d'erreur, l'agent corrige une fois.
//!
//! Toute IA au format OpenAI (`/chat/completions`) marche : Pollinations (gratuit sans clé),
//! Groq, Gemini, OpenRouter, Z.ai/GLM (clé gratuite), Qwen et Cerebras (essai), Ollama (local).
//! Si l'IA choisie échoue, on bascule sur les autres qui ont une clé, puis Pollinations.

use crate::mcp::Mcp;
use crate::projects::Work;
use crate::Msg;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct AiConfig {
    pub url: String,
    pub key: String,
    pub model: String,
    /// Clé de chaque service (nom du preset → clé), pour la bascule automatique.
    #[serde(default)]
    pub keys: BTreeMap<String, String>,
    /// false (par défaut) : l'appli prend toute seule la meilleure IA qui a une clé.
    #[serde(default)]
    pub manual: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        PRESETS[0].config()
    }
}

pub struct Preset {
    pub name: &'static str,
    pub url: &'static str,
    pub model: &'static str,
    pub help: &'static str,
    pub needs_key: bool,
    /// Où obtenir la clé (ou le logiciel) gratuitement.
    pub key_url: &'static str,
}

impl Preset {
    pub fn config(&self) -> AiConfig {
        AiConfig { url: self.url.into(), key: String::new(), model: self.model.into(), keys: BTreeMap::new(), manual: false }
    }
}

pub const PRESETS: [Preset; 8] = [
    Preset {
        name: "Pollinations",
        url: "https://text.pollinations.ai/openai",
        // Modèle gratuit sans clé ; s'il disparaît, on lit la liste à jour (voir pollinations_model).
        model: "openai-fast",
        help: "Gratuit, sans clé ni compte, mais limité à 1 réponse toutes les 45 s (les agents prennent ~4 min).",
        needs_key: false,
        key_url: "https://enter.pollinations.ai",
    },
    Preset {
        name: "Groq",
        url: "https://api.groq.com/openai/v1/chat/completions",
        model: "llama-3.3-70b-versatile",
        help: "Clé gratuite sur console.groq.com. Très rapide.",
        needs_key: true,
        key_url: "https://console.groq.com/keys",
    },
    Preset {
        name: "Gemini",
        url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        model: "gemini-2.5-flash",
        help: "Clé gratuite sur aistudio.google.com.",
        needs_key: true,
        key_url: "https://aistudio.google.com/apikey",
    },
    Preset {
        name: "OpenRouter",
        url: "https://openrouter.ai/api/v1/chat/completions",
        model: "google/gemma-4-31b-it:free",
        help: "Clé gratuite sur openrouter.ai, modèles « :free » (20 req/min, 50 par jour).",
        needs_key: true,
        key_url: "https://openrouter.ai/keys",
    },
    // IA chinoises. Gardées : celles qu'on peut ouvrir sans numéro chinois.
    // Écartées : DeepSeek et Kimi (payants), SiliconFlow et ModelScope (numéro ou identité chinoise).
    Preset {
        name: "Z.ai",
        url: "https://api.z.ai/api/paas/v4/chat/completions",
        model: "glm-4.7-flash",
        help: "IA chinoise GLM (Zhipu), gratuite sans limite de durée : clé sur z.ai. Une requête à la fois.",
        needs_key: true,
        key_url: "https://z.ai/manage-apikey/apikey-list",
    },
    Preset {
        name: "Qwen",
        url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions",
        model: "qwen3-coder-plus",
        help: "IA chinoise d'Alibaba, bonne en code : 1 million de jetons gratuits par modèle pendant 90 jours (compte Alibaba Cloud vérifié, région Singapour).",
        needs_key: true,
        key_url: "https://modelstudio.console.alibabacloud.com/?tab=dashboard#/api-key",
    },
    Preset {
        name: "Cerebras",
        url: "https://api.cerebras.ai/v1/chat/completions",
        model: "qwen-3.8-27b",
        help: "Essai gratuit de 5 $ sur cloud.cerebras.ai (30 jours, carte demandée). Très rapide.",
        needs_key: true,
        key_url: "https://cloud.cerebras.ai",
    },
    Preset {
        name: "Ollama",
        url: "http://localhost:11434/v1/chat/completions",
        model: "qwen2.5-coder",
        help: "100 % local et gratuit : installe Ollama puis `ollama pull qwen2.5-coder`.",
        needs_key: false,
        key_url: "https://ollama.com/download",
    },
];

pub struct Agent {
    pub name: &'static str,
    pub key: &'static str,
    /// Son rôle en quelques mots (carte de l'agent et liste donnée au chef).
    pub role: &'static str,
    /// Étape du projet cochée quand l'agent réussit (voir projects::STEPS).
    pub step: usize,
    /// Classes Roblox dont on lui donne la doc.
    classes: &'static [&'static str],
    prompt: &'static str,
}

/// Dans l'ordre de passage : chacun voit ce que les précédents ont créé (noms, RemoteEvent, leaderstats).
/// Règles des nouveaux agents (Données, Économie) reprises d'agency-agents (MIT, msitarzewski/agency-agents).
pub const AGENTS: [Agent; 13] = [
    // Outil Terrain intégré de Studio (API Terrain : FillBlock, FillBall, FillCylinder, FillWedge, Air pour creuser).
    Agent {
        name: "Terrain",
        key: "terrain",
        role: "Relief, eau, grottes (outil Terrain)",
        step: 0,
        classes: &["Terrain", "Workspace"],
        prompt: "Tu es l'agent TERRAIN. Tu sculptes le terrain de Studio (workspace.Terrain), pas de Part. \
                 Outils : Terrain:FillBlock(CFrame, Vector3, Enum.Material), FillBall(Vector3, rayon, matériau), \
                 FillCylinder(CFrame, hauteur, rayon, matériau), FillWedge(CFrame, Vector3, matériau). \
                 Relief : collines et montagnes = plusieurs FillBall superposées, de rayons variés (boucle avec math.noise \
                 pour une forme naturelle) ; plaines = FillBlock épais en Grass, Ground, Sand, Rock, Snow selon le style. \
                 Eau : creuse d'abord avec Enum.Material.Air, puis remplis avec Enum.Material.Water (lac, rivière, mer). \
                 Grottes : creuse dans la roche avec FillBall et FillCylinder en Enum.Material.Air, entrée au niveau du sol. \
                 Reste dans une zone de 1024 studs autour de (0, 0, 0), sol vers Y = 0, et garde une zone plate près du centre \
                 pour l'apparition. Ne fais pas workspace.Terrain:Clear() sauf si la tâche le demande. \
                 Pas plus de 400 appels Fill (la place doit rester légère).",
    },
    Agent {
        name: "Assets",
        key: "assets",
        role: "Modèles tout faits du Creator Store (arbres, maisons…)",
        step: 0,
        classes: &[],
        // Pas de Luau : cet agent cherche et insère des modèles tout faits (voir insert_store_models).
        prompt: "",
    },
    Agent {
        name: "Map",
        key: "map",
        role: "Décor et terrain",
        step: 0,
        classes: &["Part", "Model", "Folder", "SpawnLocation", "Lighting", "Terrain"],
        prompt: "Tu es l'agent MAP. Tu construis le décor et le terrain : sol, bâtiments, obstacles, \
                 décorations, points d'apparition (SpawnLocation). Le relief et l'eau sont faits par l'agent Terrain, \
                 l'éclairage par l'agent Lumière : n'y touche pas. \
                 Range tout dans un Folder « Map_IA » dans Workspace (remplace-le s'il existe). \
                 Pièces ancrées (Anchored = true), couleurs et matériaux soignés.",
    },
    // Réglages intégrés de Roblox : Lighting, Atmosphere, Sky, Clouds, Bloom/ColorCorrection, ClockTime pour le jour et la nuit.
    Agent {
        name: "Lumière",
        key: "lumiere",
        role: "Éclairage, ciel, brouillard, jour et nuit",
        step: 0,
        classes: &["Lighting", "Atmosphere", "Sky", "Clouds", "BloomEffect", "ColorCorrectionEffect", "Script"],
        prompt: "Tu es l'agent LUMIÈRE ET AMBIANCE. Tu règles game:GetService(\"Lighting\") selon le style du jeu \
                 (joyeux, horreur, futuriste, cartoon…) : Technology (Enum.Technology.Future ou ShadowMap), Brightness, \
                 Ambient, OutdoorAmbient, ClockTime, GeographicLatitude, ExposureCompensation. \
                 Ciel : un Sky (ou garde celui de base), un Clouds dans workspace.Terrain (Cover, Density, Color). \
                 Brouillard : un Atmosphere dans Lighting (Density, Offset, Color, Decay, Glare, Haze), pas FogEnd. \
                 Effets : BloomEffect et ColorCorrectionEffect légers dans Lighting. \
                 Nomme tes objets avec le suffixe « _IA » et remplace ceux qui existent déjà. \
                 Cycle jour/nuit (si demandé ou si le jeu est en extérieur) : un Script « JourNuit_IA » dans ServerScriptService \
                 (remplace-le s'il existe) avec une constante DUREE_JOUR en minutes en haut, qui avance Lighting.ClockTime \
                 dans une boucle task.wait(0.1) et règle Atmosphere.Density plus haute la nuit.",
    },
    Agent {
        name: "Données",
        key: "donnees",
        role: "Sauvegarde et leaderstats",
        step: 2,
        classes: &["DataStoreService", "GlobalDataStore", "Players", "Folder", "IntValue", "Script"],
        prompt: "Tu es l'agent DONNÉES. Tu crées un Script « Donnees_IA » dans ServerScriptService (remplace-le s'il existe) \
                 qui sauvegarde la progression des joueurs. À l'arrivée d'un joueur : un Folder « leaderstats » avec \
                 les IntValue demandées (ex. Pièces, Niveau), chargées depuis le DataStore « DonneesJoueurs_v1 » \
                 avec la clé « Joueur_ » .. UserId. Règles : chaque appel DataStore dans pcall avec 3 essais \
                 et une attente croissante ; UpdateAsync plutôt que SetAsync ; sauvegarde à PlayerRemoving, \
                 toutes les 60 s et dans game:BindToClose ; valeurs par défaut si rien n'est trouvé ; \
                 aucune donnée venant du client. Les autres scripts lisent et changent seulement les leaderstats.",
    },
    Agent {
        name: "Économie",
        key: "economie",
        role: "Monnaie, boutique, game pass",
        step: 2,
        classes: &["MarketplaceService", "RemoteEvent", "ReplicatedStorage", "Players", "Script"],
        prompt: "Tu es l'agent ÉCONOMIE. Tu crées un Script « Economie_IA » dans ServerScriptService et un Folder \
                 « Economie_IA » dans ReplicatedStorage avec un RemoteEvent « Acheter » (remplace-les s'ils existent). \
                 La monnaie est une valeur des leaderstats (crée-la si l'agent Données ne l'a pas fait). \
                 Règles : prix, gains et achats calculés UNIQUEMENT côté serveur, jamais de montant venant du client ; \
                 vérifie le solde avant de retirer ; une table PRIX en haut du script. \
                 Robux : constantes GAME_PASS_ID et PRODUIT_ID en haut, à 0 par défaut (le créateur les remplira) et ignorées \
                 si 0 ; game pass vérifié avec pcall(MarketplaceService.UserOwnsGamePassAsync, …) ; \
                 produits via MarketplaceService.ProcessReceipt qui renvoie PurchaseGranted seulement une fois l'objet donné.",
    },
    Agent {
        name: "Quêtes",
        key: "quetes",
        role: "Badges, récompenses quotidiennes, missions",
        step: 2,
        classes: &["BadgeService", "DataStoreService", "Players", "RemoteEvent", "ReplicatedStorage", "Script"],
        prompt: "Tu es l'agent QUÊTES ET SUCCÈS. Tu fais revenir les joueurs. Crée un Script « Quetes_IA » dans \
                 ServerScriptService et un Folder « Quetes_IA » dans ReplicatedStorage avec un RemoteEvent « Progression » \
                 (remplace-les s'ils existent). En haut du script : une table BADGES (nom → ID, à 0 par défaut : le créateur \
                 créera les badges sur Roblox et remplira les ID ; un ID à 0 est ignoré), une table MISSIONS (3 à 5 missions \
                 simples : id, texte, objectif, récompense) et RECOMPENSE_JOUR (montant). \
                 Récompense quotidienne : DataStore « Quetes_v1 », clé « Joueur_ » .. UserId, garde le dernier os.time() \
                 réclamé et la série de jours ; donne la récompense si 20 h sont passées, remet la série à 1 après 48 h. \
                 Missions : progression gardée dans le même DataStore, avancée par une fonction Avancer(joueur, id, n) que \
                 les autres scripts appellent via un BindableEvent « Avancer » dans le Folder ; à la fin d'une mission, \
                 donne la récompense dans les leaderstats (la monnaie de l'agent Données ou Économie) et le badge s'il y en a un. \
                 Badges : pcall(BadgeService.AwardBadge, BadgeService, userId, id) seulement si l'ID n'est pas 0, \
                 après pcall(BadgeService.UserHasBadgeAsync, …). Envoie l'état au client par Progression:FireClient \
                 (missions, série) pour que l'agent Interface l'affiche. Chaque appel DataStore dans pcall, tout côté serveur.",
    },
    Agent {
        name: "Multijoueur",
        key: "multijoueur",
        role: "Équipes, classements, synchro serveur",
        step: 2,
        classes: &["Teams", "Team", "Players", "OrderedDataStore", "RemoteEvent", "ReplicatedStorage", "Script"],
        // S'appuie sur ce que Roblox fait déjà : Teams (liste des joueurs par équipe), leaderstats (classement
        // affiché par Roblox), OrderedDataStore (classement global) et réplication des attributs (synchro).
        prompt: "Tu es l'agent MULTIJOUEUR. Tu prépares le jeu pour plusieurs joueurs, côté serveur. \
                 Équipes (si demandées) : des Team dans le service Teams avec TeamColor distincts et AutoAssignable = true ; ne crée pas de Teams si le jeu est en solo ou chacun pour soi. \
                 Un Script « Multijoueur_IA » dans ServerScriptService (remplace-le s'il existe) qui : \
                 équilibre les équipes à l'arrivée d'un joueur (le moins rempli) ; \
                 tient le classement avec les leaderstats (réutilise celles de l'agent Données, sinon crée-les) ; \
                 garde un classement global dans l'OrderedDataStore « Classement_v1 » (SetAsync dans pcall à PlayerRemoving, \
                 GetSortedAsync(false, 10) toutes les 60 s) et publie le top 10 dans un attribut texte « Top10 » de \
                 ReplicatedStorage.Multijoueur_IA ; \
                 synchronise l'état de la partie (attributs « Etat » et « Temps » sur ce Folder, réglés par le serveur seul ; \
                 Roblox les réplique à tous les clients). \
                 Crée le Folder « Multijoueur_IA » dans ReplicatedStorage avec un RemoteEvent « Action » (remplace-le s'il existe). \
                 Règles : le serveur décide de tout (scores, équipes, victoires) ; vérifie chaque message du client \
                 (type, joueur vivant, délai d'au moins 0,2 s entre deux actions) et n'en croit aucune valeur ; \
                 gère PlayerRemoving pour ne rien laisser derrière.",
    },
    Agent {
        name: "Scripts",
        key: "scripts",
        role: "Logique du jeu",
        step: 2,
        classes: &["Script", "LocalScript", "RemoteEvent", "Players", "ReplicatedStorage", "ServerScriptService", "BasePart"],
        prompt: "Tu es l'agent SCRIPTS. Tu écris la logique du jeu : Script dans ServerScriptService, \
                 LocalScript dans StarterPlayer.StarterPlayerScripts, RemoteEvent dans ReplicatedStorage. \
                 Si les agents Données ou Économie sont passés, réutilise leurs leaderstats et RemoteEvent sans les recréer. \
                 Crée chaque script avec Instance.new puis remplis sa propriété Source \
                 avec le code Luau du jeu. Nomme-les avec le suffixe « _IA » et remplace ceux qui existent déjà.",
    },
    // Outils intégrés de Roblox réutilisés : rig via HumanoidDescription, Dialog/DialogChoice (bulle de dialogue), PathfindingService.
    Agent {
        name: "PNJ",
        key: "pnj",
        role: "Personnages, dialogues, quêtes",
        step: 2,
        classes: &["Players", "HumanoidDescription", "Humanoid", "Dialog", "DialogChoice", "PathfindingService", "Script"],
        prompt: "Tu es l'agent PNJ. Tu crées des personnages non joueurs dans un Folder « PNJ_IA » dans Workspace \
                 (remplace-le s'il existe). Chaque PNJ : local d = Instance.new(\"HumanoidDescription\") (couleurs, vêtements) ; \
                 local pnj = game:GetService(\"Players\"):CreateHumanoidModelFromDescription(d, Enum.HumanoidRigType.R15) ; \
                 pnj.Name = son nom ; pnj:PivotTo(CFrame) près du décor de Map_IA ; attribut « Comportement » = \
                 \"immobile\", \"patrouille\" ou \"suivre\". Dialogues : un Dialog dans la tête (InitialPrompt) avec des \
                 DialogChoice (UserDialog, ResponseDialog), imbriqués pour une conversation. Patrouille : un Folder « Points » \
                 dans le PNJ avec des Part ancrées, invisibles, sans collision. \
                 Un seul Script « PNJ_IA » dans ServerScriptService (remplace-le s'il existe) fait vivre tous les PNJ : \
                 patrouille = PathfindingService:CreatePath puis Humanoid:MoveTo point par point (MoveToFinished, \
                 repli sur MoveTo direct si le chemin échoue) ; suivre = joueur le plus proche à moins de 40 studs, \
                 s'arrête à 5 studs ; une boucle par PNJ dans task.spawn avec task.wait(0.5). \
                 Quêtes : un DialogChoice dont le nom commence par « Quete_ » ; Dialog.DialogChoiceSelected (côté serveur) \
                 donne la récompense dans les leaderstats (réutilise ceux de l'agent Données, ne les recrée pas), \
                 une seule fois par joueur (attribut sur le joueur).",
    },
    Agent {
        name: "Interface",
        key: "ui",
        role: "Interface joueur",
        step: 1,
        classes: &["ScreenGui", "Frame", "TextLabel", "TextButton", "UICorner", "UIStroke", "LocalScript"],
        prompt: "Tu es l'agent INTERFACE. Tu crées l'interface joueur : un ScreenGui « UI_IA » dans StarterGui \
                 (remplace-le s'il existe) avec Frame, TextLabel, TextButton, UICorner, UIStroke… \
                 Interface moderne, lisible sur PC et mobile (Scale plutôt qu'Offset). \
                 La logique côté client va dans un LocalScript dans ce ScreenGui (remplis sa propriété Source). \
                 Une boutique envoie seulement l'objet voulu au RemoteEvent de l'agent Économie, jamais un prix.",
    },
    Agent {
        name: "Tutoriel",
        key: "tutoriel",
        role: "Accueil des nouveaux joueurs (flèches, bulles d'aide)",
        step: 1,
        classes: &["ScreenGui", "Frame", "TextLabel", "TextButton", "Beam", "Attachment", "BillboardGui", "RemoteEvent", "DataStoreService"],
        prompt: "Tu es l'agent TUTORIEL. Tu crées l'accueil des nouveaux joueurs, en étapes courtes (3 à 6). \
                 Un Folder « Tutoriel_IA » dans Workspace avec une Part ancrée, invisible, sans collision par étape \
                 (nommée « Etape1 », « Etape2 »…), placée sur l'objet à montrer (ce que les autres agents ont créé, ex. Map_IA). \
                 Un ScreenGui « Tutoriel_IA » dans StarterGui (remplace-le s'il existe, ResetOnSpawn = false) : une bulle d'aide \
                 (Frame arrondie avec UICorner, TextLabel, bouton « Suivant » et bouton « Passer »), en Scale pour PC et mobile. \
                 Un LocalScript dedans, avec une table ETAPES = { { texte = \"…\", cible = \"Etape1\" }, … } en haut : \
                 pour chaque étape, une flèche = Beam entre une Attachment du HumanoidRootPart et une Attachment de la cible \
                 (Width0 = 1, Color vif, FaceCamera = true) et un BillboardGui « ▼ » au-dessus de la cible ; l'étape passe \
                 quand le joueur clique Suivant ou arrive à moins de 10 studs de la cible. \
                 Il ne s'affiche que si le joueur n'a pas l'attribut « TutorielFini ». \
                 Un Script « Tutoriel_IA » dans ServerScriptService et un RemoteEvent « TutorielFini » dans ReplicatedStorage \
                 (remplace-les s'ils existent) : à l'arrivée, lit le DataStore « Tutoriel_v1 » (pcall) et met l'attribut \
                 TutorielFini sur le joueur ; quand le client envoie TutorielFini, l'enregistre (pcall) et met l'attribut.",
    },
    Agent {
        name: "Son",
        key: "son",
        role: "Musique, bruitages, ambiance",
        step: 0,
        classes: &["Sound", "SoundService", "SoundGroup", "AssetService"],
        prompt: "Tu es l'agent SON. Tu ajoutes musique, bruitages et ambiance. Trouve les sons dans le Creator Store \
                 depuis ton code avec AssetService:SearchAudio : \
                 local p = Instance.new(\"AudioSearchParams\") ; p.SearchKeyword = \"rain\" ; \
                 p.AudioSubType = Enum.AudioSubType.SoundEffect (ou Music) ; \
                 local ok, pages = pcall(function() return game:GetService(\"AssetService\"):SearchAudio(p) end) ; \
                 si ok, pages:GetCurrentPage()[1].Id est l'id du premier son (mots-clés en anglais, vérifie que la liste n'est pas vide). \
                 SoundId = \"rbxassetid://\" .. id. Musique de fond : Sound dans SoundService, Looped, Volume 0.3 au plus, \
                 jouée par un LocalScript. Bruitages : Sound dans la Part ou l'objet concerné. \
                 Range les sons globaux dans un Folder « Sons_IA » dans SoundService (remplace-le s'il existe).",
    },
];

pub const RULES: &str = "Règles : réponds UNIQUEMENT avec un bloc ```lua contenant du Luau. \
    Ce code est exécuté UNE fois dans Roblox Studio, en mode édition, par le serveur MCP de Studio. \
    Il doit créer directement les objets (Instance.new, game:GetService). \
    Pas de wait ni de boucle infinie au niveau supérieur (c'est permis dans le Source des scripts créés). \
    Écris le Source des scripts entre [==[ et ]==] pour ne jamais casser les chaînes. \
    N'invente pas d'API : seulement des classes, propriétés et services Roblox réels. \
    Reste concis : 120 lignes au plus, avec des boucles et des fonctions plutôt que des répétitions. \
    Termine par `return \"résumé court de ce qui a été créé\"`.";

/// Essais par agent (le premier + les corrections).
const MAX_TRIES: usize = 3;

/// Consignes d'un agent : son rôle, les règles et les extraits de doc Roblox utiles à sa tâche.
pub fn system_prompt(agent: &Agent, request: &str, task: &str) -> String {
    let doc = crate::docs::for_agent(&format!("{request} {task}"), agent.classes);
    if doc.is_empty() {
        format!("{}\n{RULES}", agent.prompt)
    } else {
        format!("{}\n{RULES}\n\n{doc}", agent.prompt)
    }
}

const CHEF: &str = "Tu es le CHEF DE PROJET d'un jeu Roblox. Découpe la demande en tâches précises, \
    une par agent : {agents}. Laisse vide un agent inutile pour cette demande. \
    Réponds UNIQUEMENT en JSON : {{json}}. \
    Mets une chaîne vide pour un agent qui n'a rien à faire.";

/// Remplit {agents} (clé et rôle de chaque agent) et {json} (une clé vide par agent) dans un prompt du chef.
fn chef_prompt(p: &str) -> String {
    let agents = AGENTS.iter().map(|a| format!("{} ({})", a.key, a.role.to_lowercase())).collect::<Vec<_>>().join(", ");
    let json = AGENTS.iter().map(|a| format!("\"{}\": \"\"", a.key)).collect::<Vec<_>>().join(", ");
    p.replace("{agents}", &agents).replace("{json}", &json)
}

/// Un appel à l'IA : renvoie le texte de la réponse.
/// Les offres gratuites limitent le rythme (Pollinations : 1 réponse / 45 s) : on attend et on réessaie.
/// Même modèle et mêmes messages = même réponse, sans rappeler l'IA (économise le quota gratuit).
pub fn chat(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let key = cache_key(cfg, messages);
    if let Some(t) = cache().lock().ok().and_then(|c| c.get(&key).cloned()) {
        return Ok(t);
    }
    let r = chat_uncached(cfg, messages);
    if let (Ok(t), Ok(mut c)) = (&r, cache().lock()) {
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(key, t.clone());
    }
    r
}

/// Réponses gardées pendant que l'appli tourne (vidé quand il est plein).
const CACHE_MAX: usize = 300;

fn cache() -> &'static std::sync::Mutex<std::collections::HashMap<u64, String>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<u64, String>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Oublie une réponse qui s'est révélée mauvaise : la redemande ira jusqu'à l'IA.
pub fn uncache(cfg: &AiConfig, messages: &[Value]) {
    if let Ok(mut c) = cache().lock() {
        c.remove(&cache_key(cfg, messages));
    }
}

fn cache_key(cfg: &AiConfig, messages: &[Value]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&cfg.url, &cfg.model, serde_json::to_string(messages).unwrap_or_default()).hash(&mut h);
    h.finish()
}

fn chat_uncached(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let list = candidates(cfg);
    let mut errors = vec![];
    for (i, c) in list.iter().enumerate() {
        let last = i + 1 == list.len();
        // Quota épuisé (vu à un appel précédent) : on passe tout de suite au suivant.
        let wait = crate::quota::get(&c.url).wait_secs();
        if wait > 0 && !last {
            errors.push(format!("{} : quota atteint, réessai dans {wait} s", crate::short_host(&c.url)));
            continue;
        }
        // Seul le dernier recours attend la fin d'une limite ; les autres passent la main tout de suite.
        let r = if last { chat_retry(c, messages) } else { chat_once(c, messages) };
        match r {
            Ok(t) => return Ok(t),
            Err(e) => errors.push(format!("{} : {e}", crate::short_host(&c.url))),
        }
    }
    Err(errors.join(" | "))
}

/// Ordre du choix automatique : la meilleure qualité d'abord, puis la vitesse.
const BEST_FIRST: [&str; 8] = ["Gemini", "Qwen", "Groq", "Z.ai", "Cerebras", "OpenRouter", "Ollama", "Pollinations"];

/// Mode auto : les services qui ont une clé (et Ollama s'il tourne), du meilleur au moins bon,
/// ceux qui ont encore des jetons d'abord (voir quota::rank), ceux en pause à la fin
/// (celui qui revient le plus vite en dernier : c'est lui qu'on attend).
/// Mode manuel ou adresse perso : l'IA choisie, puis les autres qui ont une clé.
pub fn candidates(cfg: &AiConfig) -> Vec<AiConfig> {
    if !cfg.manual && PRESETS.iter().any(|p| p.url == cfg.url) {
        let mut list: Vec<AiConfig> = BEST_FIRST
            .iter()
            .filter_map(|n| PRESETS.iter().find(|p| p.name == *n))
            .filter_map(|p| {
                let key = cfg.keys.get(p.name).map(|k| k.trim().to_string()).unwrap_or_default();
                let usable = if p.needs_key { !key.is_empty() } else { p.name != "Ollama" || ollama_running() };
                usable.then(|| AiConfig { key, ..p.config() })
            })
            .collect();
        // Tri stable : à rang égal, l'ordre de qualité est gardé.
        list.sort_by_key(|c| {
            let q = crate::quota::get(&c.url);
            (q.rank(), std::cmp::Reverse(q.wait_secs()))
        });
        return list;
    }
    let mut main = cfg.clone();
    if main.key.trim().is_empty() {
        if let Some(p) = PRESETS.iter().find(|p| p.url == main.url) {
            main.key = cfg.keys.get(p.name).cloned().unwrap_or_default();
        }
    }
    let mut list = vec![main];
    let mut add = |p: &Preset, key: String| {
        if !list.iter().any(|c| c.url == p.url) {
            list.push(AiConfig { key, ..p.config() });
        }
    };
    for p in PRESETS.iter().filter(|p| p.needs_key) {
        if let Some(k) = cfg.keys.get(p.name).filter(|k| !k.trim().is_empty()) {
            add(p, k.clone());
        }
    }
    add(&PRESETS[0], String::new());
    list
}

/// Une IA, en attendant puis réessayant si elle est saturée.
fn chat_retry(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let mut tries = 0;
    loop {
        match chat_once(cfg, messages) {
            // 402/429 : limite de l'offre gratuite ; 5xx : service saturé un instant.
            Err(e) if tries < 4 && (e.starts_with("HTTP 402") || e.starts_with("HTTP 429") || e.starts_with("HTTP 5")) => {
                tries += 1;
                std::thread::sleep(Duration::from_secs(retry_after(&e) + 2));
            }
            r => return r,
        }
    }
}

/// Lit « Retry after 41s » dans le message d'erreur ; 45 s sinon.
fn retry_after(err: &str) -> u64 {
    err.split("Retry after ")
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(45)
        .min(90)
}

/// Ollama répond-il sur ce PC ? (vérifié une fois par lancement de l'appli)
fn ollama_running() -> bool {
    static UP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *UP.get_or_init(|| {
        "127.0.0.1:11434".parse().is_ok_and(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_millis(300)).is_ok())
    })
}

/// Modèle trouvé dans la liste à jour d'un service (adresse → modèle), quand celui prévu a disparu.
fn models_found() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static M: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::OnceLock::new();
    M.get_or_init(Default::default)
}

/// Le service dit que le modèle n'existe pas (ou plus).
fn model_gone(e: &str) -> bool {
    let e = e.to_lowercase();
    (e.starts_with("http 400") || e.starts_with("http 404"))
        && (e.contains("model_not_found") || e.contains("does not exist") || e.contains("invalid model") || e.contains("not a valid model") || e.contains("model") && e.contains("not found"))
}

/// Préférences pour choisir dans une liste de modèles : les gros modèles récents d'abord.
const MODEL_PREFS: [&str; 13] = [
    "gpt-oss-120b", "glm-4.5-flash", "llama-4-maverick", "qwen3-coder", "qwen-3", "qwen3", "llama-3.3-70b", "gemini-2.5-flash", "gemini-flash", "deepseek", "gemma", "llama", "gpt-oss",
];

/// Lit la liste à jour des modèles du service (format OpenAI `/models`) et prend le meilleur.
fn best_model(cfg: &AiConfig) -> Option<String> {
    if cfg.url.contains("pollinations") {
        return pollinations_model();
    }
    let url = format!("{}/models", cfg.url.trim_end_matches("/chat/completions"));
    let mut req = ureq::get(&url).timeout(Duration::from_secs(20));
    if !cfg.key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key.trim()));
    }
    let v: Value = req.call().ok()?.into_json().ok()?;
    let skip = ["whisper", "tts", "embed", "guard", "audio", "image", "moderation", "vision", "playai", "orpheus", "transcribe"];
    let ids: Vec<String> = v["data"]
        .as_array()?
        .iter()
        .filter_map(|m| m["id"].as_str())
        .map(|id| id.trim_start_matches("models/").to_string())
        .filter(|id| !skip.iter().any(|s| id.to_lowercase().contains(s)))
        .filter(|id| !cfg.url.contains("openrouter") || id.ends_with(":free"))
        .filter(|id| *id != cfg.model)
        .collect();
    MODEL_PREFS.iter().find_map(|p| ids.iter().find(|id| id.to_lowercase().contains(p))).or(ids.first()).cloned()
}

/// Un appel, avec des erreurs lisibles (clé manquante ou refusée, Ollama éteint)
/// et, pour Pollinations, un nouveau modèle gratuit si l'ancien n'existe plus.
pub fn chat_once(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let preset = PRESETS.iter().find(|p| p.url == cfg.url);
    if let Some(p) = preset.filter(|p| p.needs_key && cfg.key.trim().is_empty()) {
        return Err(format!("clé manquante : colle ta clé gratuite {} dans Réglages (à créer sur {})", p.name, p.key_url));
    }
    let found = models_found().lock().ok().and_then(|m| m.get(&cfg.url).cloned());
    let cfg = &AiConfig { model: found.unwrap_or_else(|| cfg.model.clone()), ..cfg.clone() };
    match chat_raw(cfg, messages) {
        Err(e) if model_gone(&e) => {
            // Le modèle n'existe plus : on prend le meilleur de la liste à jour du service, et on le retient.
            let r = match best_model(cfg) {
                Some(model) => {
                    let r = chat_raw(&AiConfig { model: model.clone(), ..cfg.clone() }, messages);
                    if r.is_ok() {
                        if let Ok(mut m) = models_found().lock() {
                            m.insert(cfg.url.clone(), model);
                        }
                    }
                    r
                }
                None => Err(e),
            };
            // Même le modèle de leur liste est refusé : panne chez Pollinations.
            r.map_err(|e| if cfg.url.contains("pollinations") && e.contains("Invalid model") { POLLINATIONS_DOWN.to_string() } else { e })
        }
        Err(e) => Err(match preset {
            Some(p) if p.needs_key && (e.starts_with("HTTP 401") || e.starts_with("HTTP 403") || e.contains("Authorization")) => {
                format!("clé {} refusée : vérifie-la dans Réglages (nouvelle clé gratuite sur {})", p.name, p.key_url)
            }
            Some(p) if p.name == "Ollama" && !e.starts_with("HTTP") => {
                format!("Ollama n'est pas lancé sur ce PC : installe-le ({}) puis ouvre-le, ou choisis une autre IA", p.key_url)
            }
            _ => e,
        }),
        ok => ok,
    }
}

const POLLINATIONS_DOWN: &str = "Pollinations sans clé est en panne de leur côté (pas dans l'appli). \
    Colle une clé gratuite Groq (https://console.groq.com/keys) ou Gemini (https://aistudio.google.com/apikey) dans Réglages.";

/// Premier modèle gratuit (sans clé) de la liste à jour de Pollinations.
fn pollinations_model() -> Option<String> {
    let v: Value = ureq::get("https://text.pollinations.ai/models").timeout(Duration::from_secs(20)).call().ok()?.into_json().ok()?;
    let list = v.as_array()?;
    let free = list.iter().find(|m| m["tier"] == "anonymous").or(list.first())?;
    free["name"].as_str().map(str::to_string)
}

fn chat_raw(cfg: &AiConfig, messages: &[Value]) -> Result<String, String> {
    let mut req = ureq::post(&cfg.url).timeout(Duration::from_secs(240));
    if !cfg.key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", cfg.key.trim()));
    }
    let resp = req.send_json(json!({ "model": cfg.model, "messages": messages })).map_err(|e| match e {
        ureq::Error::Status(code, r) => {
            let header = r.header("retry-after").and_then(crate::quota::parse_duration);
            let text = format!("HTTP {code} : {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>());
            if code == 429 || code == 402 {
                // Retient la limite : la bascule sautera ce service tant qu'elle dure.
                crate::quota::record_limit(&cfg.url, header.unwrap_or_else(|| retry_after(&text)));
            }
            text
        }
        // Une adresse perso peut contenir une clé (?key=…) : on ne la recopie pas dans le journal.
        e => e.to_string().replace(&cfg.url, crate::short_host(&cfg.url)),
    })?;
    crate::quota::record_ok(&cfg.url, |n| resp.header(n).map(str::to_string));
    let v: Value = resp.into_json().map_err(|e| e.to_string())?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("réponse inattendue de l'IA : {}", v.to_string().chars().take(300).collect::<String>()))
}

pub fn msg(role: &str, content: &str) -> Value {
    json!({ "role": role, "content": content })
}

/// Garde le contenu du premier bloc ``` s'il y en a un.
pub fn extract_code(text: &str) -> String {
    let Some(start) = text.find("```") else { return text.trim().to_string() };
    let after = &text[start + 3..];
    let body = after.split_once('\n').map(|(_, b)| b).unwrap_or(after);
    body.split("```").next().unwrap_or(body).trim().to_string()
}

/// Vérifie la syntaxe Luau avant d'envoyer à Studio (sans connaître l'API Roblox).
pub fn check_syntax(code: &str) -> Result<(), String> {
    full_moon::parse(code).map(|_| ()).map_err(|errs| {
        errs.iter().take(3).map(|e| e.to_string()).collect::<Vec<_>>().join(" ; ")
    })
}

const PICKER: &str = "Tu choisis des objets tout faits dans le Creator Store de Roblox pour décorer une map \
    (arbres, rochers, maisons, véhicules…). Réponds UNIQUEMENT avec une liste JSON de 0 à 4 mots-clés de recherche \
    en anglais, par exemple [\"palm tree\", \"rock\"]. Liste vide [] si la tâche n'en a pas besoin.";

/// Agent Assets : l'IA choisit des mots-clés, on cherche dans le Creator Store (même recherche que
/// la page Catalogue) et on insère le premier modèle gratuit sans script. Renvoie la note pour l'agent.
fn insert_store_models(cfg: &AiConfig, task: &str, mcp: &Mcp, tx: &Sender<Msg>) -> String {
    let answer = match chat(cfg, &[msg("system", PICKER), msg("user", task)]) {
        Ok(a) => a,
        Err(e) => {
            let _ = tx.send(Msg::Log(false, format!("Assets : choix des modèles impossible : {e}")));
            return String::new();
        }
    };
    let keywords: Vec<String> = match (answer.find('['), answer.rfind(']')) {
        (Some(a), Some(b)) if a < b => serde_json::from_str(&answer[a..=b]).unwrap_or_default(),
        _ => vec![],
    };
    let mut inserted = vec![];
    for kw in keywords.iter().take(4) {
        // Sans script : un modèle inconnu avec des scripts pourrait contenir n'importe quoi.
        let Some(asset) = crate::roblox::search(kw, 10).ok().and_then(|l| l.into_iter().find(|a| a.free && !a.has_scripts)) else {
            let _ = tx.send(Msg::Log(false, format!("Assets : aucun modèle gratuit et sans script pour « {kw} »")));
            continue;
        };
        let result = mcp.insert_asset(asset.id);
        match result {
            Ok(out) => {
                let _ = tx.send(Msg::Log(true, format!("Assets : modèle « {} » ({}) inséré depuis le Creator Store", asset.name, asset.id)));
                inserted.push(format!("« {} » (id {}, recherche « {kw} ») : {out}", asset.name, asset.id));
            }
            Err(e) => {
                let _ = tx.send(Msg::Log(false, format!("Assets : insertion de « {} » impossible : {e}", asset.name)));
            }
        }
    }
    if inserted.is_empty() {
        return String::new();
    }
    format!(
        "modèles du Creator Store insérés dans Workspace (devant la caméra) : {}. \
         Agent Map : retrouve-les dans Workspace par leur nom, range-les dans Map_IA et place-les avec PivotTo ; clone-les si tu en veux plusieurs.",
        inserted.join(" ; ")
    )
}

/// Analyse selene (l'outil de référence pour Luau/Roblox) avec son standard Roblox.
/// Renvoie les erreurs bloquantes ; les simples avertissements n'empêchent pas l'envoi.
pub fn lint(code: &str) -> Vec<String> {
    use selene_lib::{lints::Severity, standard_library::StandardLibrary, Checker, CheckerConfig};
    use std::sync::OnceLock;
    static CHECKER: OnceLock<Option<Checker<Value>>> = OnceLock::new();
    let checker = CHECKER.get_or_init(|| {
        // Le standard « roblox » complet est généré par l'outil selene depuis l'API de Roblox ;
        // la bibliothèque n'en livre que la base : on y ajoute les objets globaux de Studio.
        let mut std = StandardLibrary::roblox_base();
        let extra = "globals:\n  game: {struct: Instance}\n  workspace: {struct: Instance}\n  script: {struct: Instance}\n  plugin: {struct: Instance}\n";
        std.extend(serde_yaml::from_str(extra).ok()?);
        Checker::new(CheckerConfig::default(), std).ok()
    });
    let (Some(checker), Ok(ast)) = (checker, full_moon::parse(code)) else { return vec![] };
    checker
        .test_on(&ast)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        // La base Roblox de selene ne liste pas tous les Enum (le standard complet est généré
        // par l'outil) : Enum.Font.GothamBold y passerait pour faux. On ignore ces cas-là.
        .filter(|d| !d.diagnostic.message.contains("`Enum"))
        .take(5)
        .map(|d| {
            let line = code.get(..d.diagnostic.primary_label.range.0 as usize).unwrap_or(code).lines().count().max(1);
            format!("ligne {line} : {} ({})", d.diagnostic.message, d.diagnostic.code)
        })
        .collect()
}

/// Réponse de l'IA coupée en route (trop longue) : le code ne finit pas par son `return`.
fn looks_cut(code: &str) -> bool {
    let last = code.trim_end().lines().last().unwrap_or("").trim_start();
    // Même un `return` peut être coupé en plein milieu de sa chaîne.
    !last.starts_with("return") || check_syntax(last).is_err()
}

/// Le JSON entouré de texte : du premier `open` au dernier `close`. None s'il manque (ou s'ils sont dans le désordre).
pub fn json_part(text: &str, open: char, close: char) -> Option<&str> {
    text.get(text.find(open)?..=text.rfind(close)?)
}

/// Lit le JSON du chef : une tâche (éventuellement vide) par agent, dans l'ordre de AGENTS.
pub fn parse_plan(text: &str) -> Result<Vec<String>, String> {
    let json = json_part(text, '{', '}').ok_or("le chef n'a pas renvoyé de JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("JSON du chef illisible : {e}"))?;
    Ok(AGENTS.iter().map(|ag| v[ag.key].as_str().unwrap_or("").trim().to_string()).collect())
}

/// Tout le travail des agents, dans un thread à part (l'interface reste fluide).
/// `mcp` : le serveur MCP officiel de Studio, déjà connecté.
pub fn run_pipeline(cfg: AiConfig, request: String, mcp: &Mcp, tx: Sender<Msg>) {
    if let Some(tasks) = make_plan(&cfg, &request, &tx) {
        build(cfg, request, tasks, mcp, tx);
    }
}

/// Le chef découpe la demande : une tâche (peut-être vide) par agent. None si échec (déjà signalé).
pub fn make_plan(cfg: &AiConfig, request: &str, tx: &Sender<Msg>) -> Option<Vec<String>> {
    // Agent 0 = chef, puis 1.. = AGENTS.
    let _ = tx.send(Msg::Agent(0, "Découpe la demande…".into()));
    match chat(cfg, &[msg("system", &chef_prompt(CHEF)), msg("user", request)]).and_then(|t| parse_plan(&t)) {
        Ok(t) => {
            let _ = tx.send(Msg::Agent(0, "Plan prêt".into()));
            let _ = tx.send(Msg::Log(true, "Chef : plan prêt".into()));
            Some(t)
        }
        Err(e) => {
            let _ = tx.send(Msg::Agent(0, "Échec".into()));
            let _ = tx.send(Msg::Log(false, format!("Chef : {e}")));
            let _ = tx.send(Msg::PipelineEnd);
            None
        }
    }
}

/// Les agents construisent, chacun sa tâche du plan (éventuellement modifié par l'utilisateur).
/// Renvoie le travail de chaque agent qui avait une tâche (pour la mémoire du jeu).
pub fn build(cfg: AiConfig, request: String, tasks: Vec<String>, mcp: &Mcp, tx: Sender<Msg>) -> Vec<Work> {
    let log = |ok: bool, s: String| {
        let _ = tx.send(Msg::Log(ok, s));
    };
    let state = |i: usize, s: &str| {
        let _ = tx.send(Msg::Agent(i, s.to_string()));
    };

    // Agents indépendants des autres : leur premier code est demandé à l'IA tout de suite, en parallèle.
    // L'envoi à Studio reste dans l'ordre (une seule place, une sauvegarde par agent).
    let mut early: BTreeMap<usize, std::thread::JoinHandle<Result<String, String>>> = BTreeMap::new();
    for (i, (agent, task)) in AGENTS.iter().zip(&tasks).enumerate() {
        if PARALLEL.contains(&agent.key) && !task.is_empty() {
            let (cfg, m) = (cfg.clone(), first_messages(agent, &request, task, &[]));
            early.insert(i, std::thread::spawn(move || chat(&cfg, &m)));
        }
    }
    // Ce que les agents précédents ont créé, pour que les noms restent cohérents (ex. leaderstats, RemoteEvent).
    let mut done: Vec<String> = vec![];
    let mut works = vec![];
    for (i, (agent, task)) in AGENTS.iter().zip(tasks).enumerate() {
        let slot = i + 1;
        if task.is_empty() {
            state(slot, "Rien à faire");
            continue;
        }
        let mut work = Work { agent: agent.name.into(), task: task.clone(), ..Default::default() };
        log(true, format!("{} : {task}", agent.name));
        // Agent Assets : pas de code, il insère des modèles tout faits que les suivants (Map) rangent.
        if agent.key == "assets" {
            state(slot, "Cherche des modèles…");
            let note = insert_store_models(&cfg, &task, mcp, &tx);
            work.applied = !note.is_empty();
            work.summary = if note.is_empty() { "aucun modèle inséré".into() } else { note.clone() };
            if note.is_empty() {
                state(slot, "Rien trouvé");
            } else {
                state(slot, "Terminé");
                done.push(format!("Assets : {note}"));
                let _ = tx.send(Msg::StepDone(agent.step));
            }
            work.date = crate::projects::now();
            works.push(work);
            continue;
        }
        // Copie de la place avant d'y toucher, pour pouvoir annuler ce travail (page Projet).
        match crate::sauvegarde::snapshot(mcp) {
            Ok(id) => work.backup = id,
            Err(e) => log(false, format!("{} : sauvegarde impossible ({e}), ce travail ne pourra pas être annulé", agent.name)),
        }
        let mut first = early.remove(&i);
        let mut messages = first_messages(agent, &request, &task, if first.is_some() { &[] } else { &done });

        for attempt in 1..=MAX_TRIES {
            state(slot, if attempt == 1 { "Écrit le code…" } else { "Corrige son code…" });
            let reply = match first.take() {
                Some(h) => h.join().unwrap_or_else(|_| Err("l'agent s'est arrêté".into())),
                None => chat(&cfg, &messages),
            };
            let code = match reply {
                Ok(t) => extract_code(&t),
                Err(e) => {
                    state(slot, "Échec");
                    log(false, format!("{} : {e}", agent.name));
                    work.summary = e;
                    break;
                }
            };
            work.code = code.clone();
            let _ = tx.send(Msg::Code(slot, code.clone()));

            // Le problème à renvoyer à l'agent, s'il y en a un.
            let lint_errors = lint(&code);
            let problem = if let Err(e) = check_syntax(&code) {
                // Erreur de syntaxe : on la renvoie à l'agent sans déranger Studio.
                if looks_cut(&code) {
                    "Ton code a été coupé : il était trop long. Renvoie une version BEAUCOUP plus courte (moins de 100 lignes), qui finit par return.".to_string()
                } else {
                    format!("Ce code a une erreur de syntaxe Luau : {e}")
                }
            } else if !lint_errors.is_empty() {
                format!("L'analyse selene (standard Roblox) a trouvé ces erreurs : {}", lint_errors.join(" ; "))
            } else {
                state(slot, "Envoie à Studio…");
                match mcp.run_luau(&code) {
                    Err(e) => format!("Studio a renvoyé cette erreur : {e}"),
                    Ok(out) => {
                        state(slot, "Terminé");
                        log(true, format!("{} : {out}", agent.name));
                        done.push(format!("{} : {out}", agent.name));
                        let _ = tx.send(Msg::StepDone(agent.step));
                        (work.summary, work.applied) = (out, true);
                        break;
                    }
                }
            };
            uncache(&cfg, &messages);
            log(false, format!("{} (essai {attempt}) : {problem}", agent.name));
            work.summary = problem.clone();
            if attempt == MAX_TRIES {
                state(slot, "Échec");
            }
            messages.push(msg("assistant", &format!("```lua\n{code}\n```")));
            messages.push(msg("user", &format!("{problem}\nCorrige et renvoie le code complet.")));
        }
        work.date = crate::projects::now();
        works.push(work);
    }
    // L'agent Testeur joue au jeu et renvoie les bugs aux agents (serveur MCP officiel seulement).
    if mcp.can_playtest()
        && works.iter().any(|w| w.applied) {
            let test = crate::testeur::run(&cfg, &request, &mut works, mcp, &tx);
            works.push(test);
        }
    log(true, "Agents : travail terminé".into());
    let _ = tx.send(Msg::PipelineEnd);
    works
}

/// Agents qui ne dépendent pas des autres : leur code est écrit en parallèle (voir build).
const PARALLEL: [&str; 3] = ["terrain", "lumiere", "son"];

/// Consignes et tâche d'un agent ; `done` = ce que les agents précédents ont créé.
/// Extraits de la doc officielle Roblox utiles à cette tâche, pour qu'il invente moins.
fn first_messages(agent: &Agent, request: &str, task: &str, done: &[String]) -> Vec<Value> {
    let before = if done.is_empty() { String::new() } else { format!("\nDéjà créé par les autres agents : {}", done.join(" ; ")) };
    vec![msg("system", &system_prompt(agent, request, task)), msg("user", &format!("Jeu demandé : {request}\nTa tâche : {task}{before}"))]
}

const CHEF_CHAT: &str = "Tu es le CHEF DE PROJET d'un jeu Roblox et tu discutes avec son créateur. \
    Tu connais le plan du jeu, les décisions prises, l'arbre de la place ouverte dans Studio et la conversation récente. \
    À chaque message, soit tu réponds toi-même (question, conseil, rien à construire), soit tu confies des tâches \
    précises aux agents : {agents}, \
    modele3d (un objet 3D sur mesure à modéliser, rarement). Tiens compte de ce qui existe déjà dans la place. \
    Si le créateur fixe un choix important à retenir pour la suite, résume-le dans decision (une phrase), sinon chaîne vide. \
    Réponds UNIQUEMENT en JSON : {\"reponse\": \"ta réponse au créateur\", {json}, \"modele3d\": \"\", \"decision\": \"\"}.";

/// Ce que le chef décide pour un message du chat.
#[derive(Debug, PartialEq, Default)]
pub struct ChefReply {
    pub reply: String,
    /// Une tâche (peut-être vide) par agent de AGENTS.
    pub tasks: Vec<String>,
    pub model3d: String,
    pub decision: String,
}

/// Lit la réponse du chef. Sans JSON lisible, tout le texte devient sa réponse (rien à construire).
pub fn parse_chef(text: &str) -> ChefReply {
    let v: Option<Value> = match (text.find('{'), text.rfind('}')) {
        (Some(a), Some(b)) if a < b => serde_json::from_str(&text[a..=b]).ok(),
        _ => None,
    };
    let Some(v) = v else { return ChefReply { reply: text.trim().into(), tasks: vec![String::new(); AGENTS.len()], ..Default::default() } };
    let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    ChefReply { reply: s("reponse"), tasks: AGENTS.iter().map(|a| s(a.key)).collect(), model3d: s("modele3d"), decision: s("decision") }
}

/// Résultat d'un tour de chat, renvoyé à l'interface.
pub struct Turn {
    pub reply: String,
    pub decision: String,
    pub works: Vec<Work>,
}

/// Un message du créateur : le chef répond ou fait travailler les agents (dans un thread à part).
/// `mcp` : None si Studio n'est pas joignable (le chef répond, rien n'est construit).
pub fn chat_turn(cfg: AiConfig, context: String, message: String, mcp: Option<&Mcp>, tx: Sender<Msg>) -> Turn {
    let _ = tx.send(Msg::Agent(0, "Réfléchit…".into()));
    let chef = match chat(&cfg, &[msg("system", &chef_prompt(CHEF_CHAT)), msg("user", &format!("{context}\nNouveau message du créateur : {message}"))]) {
        Ok(t) => parse_chef(&t),
        Err(e) => {
            let _ = tx.send(Msg::Agent(0, "Échec".into()));
            return Turn { reply: format!("Le chef n'a pas pu répondre : {e}"), decision: String::new(), works: vec![] };
        }
    };
    let _ = tx.send(Msg::Agent(0, "Plan prêt".into()));
    let mut reply = chef.reply;
    let mut works = vec![];
    if chef.tasks.iter().any(|t| !t.is_empty()) {
        if let Some(mcp) = mcp {
            works = build(cfg.clone(), format!("{context}\nDemande actuelle : {message}"), chef.tasks, mcp, tx);
        } else {
            reply += "\n(Studio n'est pas connecté : rien n'a été construit. Ouvre une place puis renvoie ta demande.)";
        }
    }
    if !chef.model3d.is_empty() {
        let mut w = Work { agent: "Modèles 3D".into(), task: chef.model3d.clone(), date: crate::projects::now(), ..Default::default() };
        match crate::modeles3d::generate(&cfg, &chef.model3d) {
            Ok(m) => (w.summary, w.code, w.applied) = (format!("fichier prêt à importer (Fichier > Importer 3D) : {}", m.glb.display()), m.code, true),
            Err(e) => w.summary = e,
        }
        works.push(w);
    }
    Turn { reply, decision: chef.decision, works }
}

/// Luau qui résume l'arbre de la place (services utiles, 3 niveaux, 150 lignes au plus).
pub const TREE_LUAU: &str = r#"local lines = {}
local function walk(inst, depth)
	if #lines >= 150 then return end
	table.insert(lines, string.rep("  ", depth) .. inst.Name .. " (" .. inst.ClassName .. ")")
	if depth >= 3 then return end
	local kids = inst:GetChildren()
	for i, c in kids do
		if i > 15 then
			table.insert(lines, string.rep("  ", depth + 1) .. "… +" .. (#kids - 15) .. " autres")
			break
		end
		walk(c, depth + 1)
	end
end
for _, s in { "Workspace", "Lighting", "ReplicatedStorage", "ServerScriptService", "StarterGui", "StarterPlayer" } do
	walk(game:GetService(s), 0)
end
return table.concat(lines, "\n")"#;


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_part_never_panics() {
        assert_eq!(json_part("ok {\"a\": 1} fin", '{', '}'), Some("{\"a\": 1}"));
        assert_eq!(json_part("} puis {", '{', '}'), None);
        assert_eq!(json_part("", '[', ']'), None);
        assert_eq!(json_part("é [1] è", '[', ']'), Some("[1]"));
        assert!(parse_plan("} rien {").is_err());
    }

    #[test]
    fn code_is_extracted() {
        assert_eq!(extract_code("voilà\n```lua\nprint(1)\n```\nfin"), "print(1)");
        assert_eq!(extract_code("```\nprint(2)\n```"), "print(2)");
        assert_eq!(extract_code("print(3)"), "print(3)");
    }

    #[test]
    fn fallback_order() {
        let mut cfg = AiConfig { url: PRESETS[1].url.into(), manual: true, ..AiConfig::default() };
        cfg.keys.insert("Groq".into(), "g".into());
        cfg.keys.insert("OpenRouter".into(), "o".into());
        cfg.keys.insert("Gemini".into(), " ".into());
        let c = candidates(&cfg);
        let names: Vec<&str> = c.iter().map(|c| PRESETS.iter().find(|p| p.url == c.url).unwrap().name).collect();
        assert_eq!(names, ["Groq", "OpenRouter", "Pollinations"]);
        assert_eq!(c[0].key, "g", "clé du service choisi reprise de la liste");
        // Auto : du meilleur au moins bon, seulement ceux qui ont une clé.
        cfg.manual = false;
        let names: Vec<String> = candidates(&cfg).iter().map(|c| PRESETS.iter().find(|p| p.url == c.url).unwrap().name.to_string()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).filter(|n| *n != "Ollama").collect();
        assert_eq!(names, ["Groq", "OpenRouter", "Pollinations"]);
        // Groq n'a plus de jetons : OpenRouter passe devant, Groq va à la fin.
        crate::quota::record_limit(PRESETS[1].url, 60);
        let names: Vec<String> = candidates(&cfg).iter().map(|c| PRESETS.iter().find(|p| p.url == c.url).unwrap().name.to_string()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).filter(|n| *n != "Ollama").collect();
        assert_eq!(names, ["OpenRouter", "Pollinations", "Groq"]);
    }

    #[test]
    fn gone_model_is_detected() {
        assert!(model_gone(r#"HTTP 404 : {"error":{"message":"The model `x` does not exist","code":"model_not_found"}}"#));
        assert!(model_gone(r#"HTTP 400 : {"error":{"message":"Invalid model or alias"}}"#));
        assert!(!model_gone("HTTP 401 : Invalid API Key"));
    }

    #[test]
    fn selene_lint() {
        assert!(lint("local p = Instance.new(\"Part\")\np.Parent = workspace\ngame:GetService(\"Players\")\nreturn \"ok\"").is_empty());
        let e = lint("local p = Instance.new(\"Part\")\np.Parent = workspace\nprint(scor)");
        assert!(e.iter().any(|l| l.contains("undefined_variable") && l.starts_with("ligne 3")), "{e:?}");
        assert!(lint("local x = Vector3.new(1, 2, 3)\nlocal y = CFrame.new(x)\ntask.wait(1)").is_empty());
        let enums = "local t = Instance.new(\"TextLabel\")\nt.Font = Enum.Font.GothamBold\nlocal p = Instance.new(\"Part\")\np.Material = Enum.Material.Grass\np.Shape = Enum.PartType.Cylinder";
        assert!(lint(enums).is_empty(), "{:?}", lint(enums));
    }

    #[test]
    fn cut_detection() {
        assert!(looks_cut("local a = 1\nreturn \"Plateforme d'explo"));
        assert!(!looks_cut("local a = 1\nreturn \"ok\"\n"));
    }

    #[test]
    fn retry_delay() {
        assert_eq!(retry_after("HTTP 402 : Free limit. Retry after 41s, or get"), 41);
        assert_eq!(retry_after("HTTP 429 : trop vite"), 45);
        assert_eq!(retry_after("HTTP 503 : at its limit. Retry after 10s, or"), 10);
    }

    #[test]
    fn syntax_check() {
        assert!(check_syntax("local p = Instance.new(\"Part\")\np.Parent = workspace\nreturn \"ok\"").is_ok());
        assert!(check_syntax("local x: number = 1\nx += 1").is_ok(), "syntaxe propre à Luau");
        assert!(check_syntax("local p = = 3").is_err());
        assert!(check_syntax("if true then print(1)").is_err());
    }

    #[test]
    fn plan_is_parsed() {
        let p = parse_plan("Voici : {\"map\": \"une île\", \"ui\": \"\", \"multijoueur\": \"2 équipes\", \"scripts\": \"des pièces\"} ok").unwrap();
        assert_eq!(p, vec!["", "", "une île", "", "", "", "", "2 équipes", "des pièces", "", "", "", ""]);
        assert!(parse_plan("pas de json").is_err());
    }

    #[test]
    fn chef_knows_every_agent() {
        for p in [chef_prompt(CHEF), chef_prompt(CHEF_CHAT)] {
            assert!(!p.contains("{agents}") && !p.contains("{json}"), "{p}");
            for a in &AGENTS {
                assert!(p.contains(&format!("\"{}\": \"\"", a.key)), "{} absent : {p}", a.key);
            }
        }
    }

    #[test]
    fn chef_reply_is_parsed() {
        let r = parse_chef("ok {\"reponse\": \"Je m'en occupe\", \"map\": \"\", \"ui\": \"un chrono\", \"scripts\": \" \", \"decision\": \"Chrono en haut\"}");
        assert_eq!(r.reply, "Je m'en occupe");
        assert_eq!(r.tasks, vec!["", "", "", "", "", "", "", "", "", "", "un chrono", "", ""]);
        assert_eq!((r.model3d.as_str(), r.decision.as_str()), ("", "Chrono en haut"));
        // Réponse sans JSON : le chef parle simplement.
        let r = parse_chef("Bonne idée, garde 10 niveaux.");
        assert_eq!(r.reply, "Bonne idée, garde 10 niveaux.");
        assert!(r.tasks.iter().all(String::is_empty) && r.tasks.len() == AGENTS.len());
    }

    #[test]
    fn tree_script_is_valid() {
        assert_eq!(check_syntax(TREE_LUAU), Ok(()));
        assert!(lint(TREE_LUAU).is_empty(), "{:?}", lint(TREE_LUAU));
    }

    /// Un tour de chat sans Studio : le chef répond, la décision remonte, rien n'est construit.
    #[test]
    fn chat_turn_without_studio() {
        let server = tiny_http::Server::http("127.0.0.1:34996").unwrap();
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                let answer = r#"{"reponse": "Je fais le chrono", "ui": "un chrono", "decision": "Chrono en haut"}"#;
                let resp = json!({"choices": [{"message": {"content": answer}}]}).to_string();
                let _ = req.respond(tiny_http::Response::from_string(resp));
            }
        });
        let cfg = AiConfig { url: "http://127.0.0.1:34996/v1/chat/completions".into(), model: "faux".into(), ..AiConfig::default() };
        let (tx, _rx) = std::sync::mpsc::channel();
        let t = chat_turn(cfg, "Jeu : test".into(), "ajoute un chrono".into(), None, tx);
        assert!(t.reply.starts_with("Je fais le chrono") && t.reply.contains("pas connecté"), "{}", t.reply);
        assert_eq!(t.decision, "Chrono en haut");
        assert!(t.works.is_empty());
    }

    /// Récupère les messages du pipeline et les affiche.
    fn drain(rx: std::sync::mpsc::Receiver<Msg>) -> (Vec<usize>, Vec<String>) {
        let (mut steps, mut logs) = (vec![], vec![]);
        for m in rx.try_iter() {
            match m {
                Msg::Log(ok, s) => {
                    println!("{} {s}", if ok { "✓" } else { "✗" });
                    logs.push(s);
                }
                Msg::Code(i, c) => println!("----- code agent {i} ({} lignes) -----\n{c}", c.lines().count()),
                Msg::StepDone(s) => steps.push(s),
                _ => {}
            }
        }
        (steps, logs)
    }

    /// Tout le trajet, sans internet : fausse IA (serveur HTTP local) + faux Studio MCP.
    /// Le premier test du jeu montre une erreur : le Testeur doit la renvoyer à l'agent Scripts.
    #[test]
    fn pipeline_with_fake_ai_and_fake_studio() {
        let server = tiny_http::Server::http("127.0.0.1:34992").unwrap();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let answer = if body.contains("Creator Store de Roblox") {
                    "[]".to_string() // pas de modèle : ce test reste hors ligne
                } else if body.contains("CHEF DE PROJET") {
                    r#"{"map": "une plateforme", "ui": "", "scripts": "un score"}"#.to_string()
                } else {
                    "```lua\nlocal p = Instance.new(\"Part\")\np.Parent = workspace\nreturn \"créé\"\n```".to_string()
                };
                let resp = json!({"choices": [{"message": {"content": answer}}]}).to_string();
                let _ = req.respond(tiny_http::Response::from_string(resp));
            }
        });
        let cfg = AiConfig { url: "http://127.0.0.1:34992/v1/chat/completions".into(), model: "faux".into(), ..AiConfig::default() };
        let (tx, rx) = std::sync::mpsc::channel();
        run_pipeline(cfg, "un obby".into(), &crate::mcp::tests::fake(), tx);
        let (steps, logs) = drain(rx);
        assert_eq!(steps, vec![0, 2, 3], "map et scripts réussis, interface sans tâche, puis test réussi");
        assert!(logs.iter().any(|l| l.starts_with("Testeur") && l.contains("leaderstats")), "le 1er test voit l'erreur : {logs:?}");
        assert!(logs.iter().any(|l| l.contains("bug corrigé")), "Scripts corrige : {logs:?}");
        assert!(logs.iter().any(|l| l.contains("aucun bug")), "le 2e test est propre : {logs:?}");
    }

    /// Tout le trajet avec la vraie IA gratuite, la vraie doc Roblox et le faux Studio MCP :
    /// `cargo test live_pipeline -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_pipeline() {
        let (tx, rx) = std::sync::mpsc::channel();
        let req = "Une plateforme avec 5 pièces à ramasser et un compteur de score".to_string();
        run_pipeline(AiConfig::default(), req, &crate::mcp::tests::fake(), tx);
        let (steps, logs) = drain(rx);
        let syntax = logs.iter().filter(|l| l.contains("syntaxe")).count();
        println!("étapes réussies : {steps:?}, erreurs de syntaxe corrigées : {syntax}");
        assert!(!steps.is_empty());
    }

    /// Choix et insertion de modèles du Creator Store, avec la vraie IA et le vrai catalogue :
    /// `cargo test live_store -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_store() {
        let (tx, rx) = std::sync::mpsc::channel();
        let note = insert_store_models(&AiConfig::default(), "Une île tropicale avec des palmiers et des rochers", &crate::mcp::tests::fake(), &tx);
        drain(rx);
        println!("{note}");
        assert!(note.contains("inséré"), "{note}");
    }

    /// Le chef de projet avec la vraie IA gratuite : `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn live_chef() {
        let t = chat(&AiConfig::default(), &[msg("system", &chef_prompt(CHEF)), msg("user", "Un obby simple avec 3 niveaux")]).unwrap();
        let plan = parse_plan(&t).unwrap();
        assert!(plan.iter().any(|t| !t.is_empty()), "{t}");
    }

    /// Faux service d'IA qui répond `body` (avec le code HTTP `code`) et compte les appels.
    fn fake_ai(port: u16, code: u16, body: &'static str) -> (AiConfig, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let server = tiny_http::Server::http(format!("127.0.0.1:{port}")).unwrap();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = calls.clone();
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = req.respond(tiny_http::Response::from_string(body).with_status_code(code));
            }
        });
        (AiConfig { url: format!("http://127.0.0.1:{port}/v1/chat/completions"), model: "faux".into(), ..AiConfig::default() }, calls)
    }

    #[test]
    fn weird_ai_answers_are_errors() {
        for (port, code, body) in [
            (34981, 200, "<html>maintenance</html>"),
            (34982, 200, "{}"),
            (34983, 200, r#"{"choices": []}"#),
            (34984, 200, r#"{"choices": [{"message": {"content": null}}]}"#),
            (34985, 500, "panne"),
            (34986, 200, ""),
        ] {
            let (cfg, _) = fake_ai(port, code, body);
            assert!(chat_once(&cfg, &[msg("user", "x")]).is_err(), "{body}");
        }
    }

    #[test]
    fn same_question_uses_the_cache() {
        let (cfg, calls) = fake_ai(34987, 200, r#"{"choices": [{"message": {"content": "OK"}}]}"#);
        let q = [msg("user", "question en cache")];
        assert_eq!(chat(&cfg, &q).unwrap(), "OK");
        assert_eq!(chat(&cfg, &q).unwrap(), "OK");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1, "la 2e réponse vient du cache");
        uncache(&cfg, &q);
        chat(&cfg, &q).unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2, "réponse oubliée : on redemande");
        chat(&cfg, &[msg("user", "autre question")]).unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[test]
    fn weird_texts_never_panic() {
        for t in ["", "```", "``````", "```lua", "```lua\n", "pas de code", "{", "}{", "{\"map\": 3}", "é```lua\nprint(1)", "{\"reponse\": {\"a\": 1}}"] {
            let _ = extract_code(t);
            let _ = check_syntax(&extract_code(t));
            let _ = lint(&extract_code(t));
            let _ = looks_cut(t);
            let r = parse_chef(t);
            assert_eq!(r.tasks.len(), AGENTS.len(), "{t}");
            if let Ok(p) = parse_plan(t) {
                assert_eq!(p.len(), AGENTS.len(), "{t}");
            }
        }
        assert!(parse_plan("").is_err());
        assert!(parse_plan("{pas du json}").is_err());
        // Valeurs qui ne sont pas du texte : tâches vides, pas d'erreur.
        assert!(parse_plan(r#"{"map": 3, "ui": null, "son": ["x"]}"#).unwrap().iter().all(String::is_empty));
        assert_eq!(extract_code("```lua\nprint(1)"), "print(1)", "bloc jamais fermé");
    }

    #[test]
    fn parallel_agents_exist() {
        for k in PARALLEL {
            assert!(AGENTS.iter().any(|a| a.key == k), "{k}");
        }
        assert!(AGENTS.iter().any(|a| a.key == "quetes"));
    }
}
