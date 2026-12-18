// Cache la console noire sous Windows en mode release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod bibliotheque;
mod docs;
mod gameplan;
mod evenements;
mod equilibrage;
mod monetisation;
mod essai;
mod maj;
mod mcp;
mod modeles3d;
mod projects;
mod publier;
mod references;
mod retours;
mod quota;
mod roblox;
mod securite;
mod performance;
mod rojo;
mod testeur;
mod sauvegarde;
mod theme;
mod thumbnails;
mod traduction;

use eframe::egui::{self, Color32, RichText};
use projects::{Project, Saved, STEPS};
use roblox::{fmt_num, Asset, GameStats};
use serde_json::json;
use std::sync::mpsc::{channel, Receiver, Sender};
use theme::*;

/// Nom de l'ancien plugin maison, supprimé au démarrage (tout passe par le MCP de Studio).
const OLD_PLUGIN_FILE: &str = "RobloxIA.lua";

const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const YELLOW: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
/// Fenêtre assez haute pour la grande carte d'état du menu (sinon carte réduite, le menu garde la place).
const TALL: f32 = 820.0;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            // Plein écran au départ : une taille fixe (1280×800) dépassait des petits écrans (1366×768).
            .with_maximized(true)
            .with_min_inner_size([640.0, 480.0])
            .with_title("Roblox IA"),
        ..Default::default()
    };
    eframe::run_native(
        "Roblox IA",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

/// Messages envoyés par les threads de travail (IA, réseau) à l'interface.
pub enum Msg {
    Log(bool, String),
    /// État d'un agent (0 = chef, 1.. = ai::AGENTS).
    Agent(usize, String),
    Code(usize, String),
    /// Étape du projet actuel réussie par un agent.
    StepDone(usize),
    PipelineEnd,
    Catalog(Result<Vec<Asset>, String>),
    /// (position du projet, ID Roblox demandé, résultat) : l'ID évite de ranger sur le mauvais projet.
    Stats(usize, String, Result<GameStats, String>),
    Imported(Result<Vec<(String, u64)>, String>),
    /// Plan du chef, à relire et modifier avant de construire.
    Plan(Vec<String>),
    Analytics(usize, u64, Result<Vec<roblox::Series>, String>),
    Model(Result<modeles3d::Model, String>),
    Sculta(Result<String, String>),
    /// (position du projet, son nom, arbre de la place) : le nom évite de ranger sur le mauvais jeu.
    Tree(usize, String, Result<String, String>),
    /// Fin d'un tour de chat de la page Projet.
    Chat(usize, String, ai::Turn),
    /// Place ouverte dans Studio (relue toutes les 10 s), ou pourquoi Studio est injoignable.
    Place(Result<serde_json::Value, String>),
    /// Fiche de jeu écrite par le chef (plan pas encore validé).
    PlanSheet(usize, String, Result<String, String>),
    /// Page Publier (vérification, icône, description).
    Publish(publier::Event),
    Traduction(traduction::Traduction),
    /// (position du projet, son nom, image de référence analysée).
    Reference(usize, String, Result<references::Reference, String>),
    /// (position du projet, son nom, travail de l'agent Événements).
    Event(usize, String, projects::Work),
    /// (position du projet, son nom, réglages proposés par l'agent Équilibrage).
    Balance(usize, String, Result<Vec<String>, String>),
    /// (position du projet, son nom, tâches tirées des retours des joueurs).
    Retours(usize, String, Result<Vec<String>, String>),
    /// (position du projet, son nom, offres proposées par l'agent Monétisation).
    Offers(usize, String, Result<Vec<monetisation::Offer>, String>),
    /// (position du projet, son nom, position de l'offre, ID créé sur Roblox).
    OfferCreated(usize, String, usize, Result<u64, String>),
    /// (position du projet, son nom, ID de la sauvegarde remise, résultat).
    Restored(usize, String, String, Result<String, String>),
    /// Morceau gardé (ou erreur) / résultat d'une insertion depuis la bibliothèque.
    Saved(Result<bibliotheque::Piece, String>),
    Inserted(Result<String, String>),
    /// Essai guidé : (étape essai::STEPS, résultat).
    Essai(usize, Result<String, String>),
    /// (position du projet, son nom, version enregistrée) : page Historique.
    Version(usize, String, projects::Version),
    /// Scripts lus et failles trouvées par l'agent Sécurité.
    Security(Result<(Vec<securite::Script>, Vec<securite::Issue>), String>),
    /// Fin des corrections de l'agent Sécurité (journal de chaque script).
    SecurityFixed(Vec<String>),
    /// Mesure de l'agent Performance.
    Perf(Result<performance::Mesure, String>),
    /// Dernière version sur GitHub (None : l'appli est à jour).
    Update(Result<Option<maj::Release>, String>),
    /// Installateur lancé : l'appli se ferme pour le laisser faire.
    UpdateStarted(Result<(), String>),
}

/// Demande envoyée au chef quand le créateur valide le plan avec « Valider et tout construire ».
const BUILD_ALL: &str = "Construis maintenant tout le jeu décrit dans le plan validé, en une fois : \
    décor, interface et règles. Donne une tâche complète à chaque agent concerné.";

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Project,
    Agents,
    Models,
    Translate,
    Events,
    Build,
    Code,
    Catalog,
    Games,
    Dashboard,
    History,
    Check,
    Publish,
    Library,
    Settings,
    Log,
}

struct App {
    page: Page,
    log: Vec<(bool, String)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    saved: Saved,
    last_saved: String,
    save_check: std::time::Instant,
    // Agents
    request: String,
    agents_busy: bool,
    agent_state: [String; ai::AGENTS.len() + 1],
    agent_code: [String; ai::AGENTS.len() + 1],
    /// Montrer le plan du chef avant de construire.
    plan_first: bool,
    /// Projet visé par la construction en cours (fixé au lancement).
    run_project: usize,
    plan: Option<Vec<String>>,
    // Catalogue
    query: String,
    category: usize,
    catalog: Option<Result<Vec<Asset>, String>>,
    catalog_busy: bool,
    // Jeux
    new_project: String,
    /// Compte d'objets de la place ouverte (lu par le MCP de Studio), ou pourquoi Studio est injoignable.
    place: Result<serde_json::Value, String>,
    /// Phrase du mode « nouveau jeu depuis une phrase ».
    idea: String,
    // Construire / code
    part_name: String,
    color: [f32; 3],
    size: [f32; 3],
    position: [f32; 3],
    anchored: bool,
    code: String,
    // Modèles 3D
    model_request: String,
    model: Option<modeles3d::Model>,
    model_tex: Option<egui::TextureHandle>,
    model_busy: bool,
    // Événements
    event_pick: Option<usize>,
    event_extra: String,
    event_busy: bool,
    event_last: Option<projects::Work>,
    // Projet
    chat_input: String,
    new_decision: String,
    /// Travail dont l'annulation attend une confirmation (page Projet).
    confirm_undo: Option<usize>,
    tree_busy: bool,
    // Publier
    publish: publier::State,
    // Traduction
    langs: String,
    description: String,
    translation: Option<traduction::Traduction>,
    translate_busy: bool,
    /// Images de référence en cours d'analyse.
    refs_busy: usize,
    balance_busy: bool,
    retours_busy: bool,
    offers_busy: bool,
    // Bibliothèque
    piece_name: String,
    library_filter: String,
    library_busy: bool,
    /// Essai guidé (page Réglages) : résultat de chaque étape, None = pas encore faite.
    essai: [Option<Result<String, String>>; essai::STEPS.len()],
    essai_busy: bool,
    // Historique
    version_label: String,
    /// Version dont le retour attend une confirmation.
    confirm_version: Option<String>,
    // Vérifier (Sécurité, Performance)
    scripts: Vec<securite::Script>,
    issues: Option<Result<Vec<securite::Issue>, String>>,
    security_busy: bool,
    security_log: Vec<String>,
    perf: Option<Result<performance::Mesure, String>>,
    perf_busy: bool,
    /// Mode « corriger ce bug » (page Projet).
    bug_input: String,
    /// Stats des jeux demandées au premier passage sur Mes jeux ou le Tableau de bord (démarrage plus rapide).
    stats_loaded: bool,
    /// Mise à jour trouvée sur GitHub, et vérification en cours.
    update: Option<Result<Option<maj::Release>, String>>,
    update_busy: bool,
    /// L'installateur est lancé : fermer la fenêtre.
    quit: bool,
}

impl App {
    fn new() -> Self {
        let saved = Saved::load();
        let mut log = vec![];
        // L'ancien plugin maison ne sert plus : on l'enlève pour qu'il n'appelle plus l'appli.
        if let Some(path) = plugins_dir().map(|d| d.join(OLD_PLUGIN_FILE)).filter(|p| p.exists()) {
            if std::fs::remove_file(&path).is_ok() {
                log.push((true, "Ancien plugin Roblox IA supprimé : tout passe par le serveur MCP de Studio.".into()));
            }
        }
        let (tx, rx) = channel();
        watch_studio(tx.clone());
        let last_saved = saved.to_json();
        let mut app = Self {
            page: Page::Agents,
            log,
            tx,
            rx,
            saved,
            last_saved,
            save_check: std::time::Instant::now(),
            request: "Un obby sur une île tropicale avec 10 niveaux, un chrono et un classement des meilleurs temps.".into(),
            agents_busy: false,
            agent_state: Default::default(),
            agent_code: Default::default(),
            plan_first: true,
            run_project: 0,
            plan: None,
            query: String::new(),
            category: 0,
            catalog: None,
            catalog_busy: false,
            new_project: String::new(),
            place: Err("Recherche de Studio…".into()),
            idea: String::new(),
            part_name: "PartIA".into(),
            color: [0.55, 0.36, 0.96],
            size: [8.0, 1.0, 8.0],
            position: [0.0, 5.0, 0.0],
            anchored: true,
            code: "print(\"Bonjour depuis Roblox IA !\")".into(),
            model_request: "Un coffre au trésor en bois avec des renforts dorés.".into(),
            model: None,
            model_tex: None,
            model_busy: false,
            event_pick: None,
            event_extra: String::new(),
            event_busy: false,
            event_last: None,
            chat_input: String::new(),
            new_decision: String::new(),
            confirm_undo: None,
            tree_busy: false,
            publish: Default::default(),
            langs: traduction::DEFAULT_LANGS.into(),
            description: String::new(),
            translation: None,
            translate_busy: false,
            refs_busy: 0,
            balance_busy: false,
            retours_busy: false,
            offers_busy: false,
            piece_name: String::new(),
            library_filter: String::new(),
            library_busy: false,
            essai: Default::default(),
            essai_busy: false,
            version_label: String::new(),
            confirm_version: None,
            scripts: vec![],
            issues: None,
            security_busy: false,
            security_log: vec![],
            perf: None,
            perf_busy: false,
            bug_input: String::new(),
            stats_loaded: false,
            update: None,
            update_busy: false,
            quit: false,
        };
        // Vérifie les mises à jour en fond (dépôt privé : seulement si un jeton GitHub est rempli).
        if !app.saved.github_token.trim().is_empty() {
            app.check_update();
        }
        app
    }

    fn info(&mut self, msg: String) {
        self.log.push((true, msg));
    }

    fn current_project(&mut self) -> Option<&mut Project> {
        let i = self.saved.current;
        self.saved.projects.get_mut(i)
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Log(ok, s) => self.log.push((ok, s)),
            Msg::Agent(i, s) => self.agent_state[i] = s,
            Msg::Code(i, c) => self.agent_code[i] = c,
            Msg::StepDone(step) => {
                if let Some(p) = self.saved.projects.get_mut(self.run_project) {
                    p.steps[step] = true;
                }
            }
            Msg::PipelineEnd => self.agents_busy = false,
            Msg::Update(r) => {
                self.update_busy = false;
                match &r {
                    Ok(Some(rel)) => self.info(format!("Mise à jour disponible : version {}", rel.version)),
                    Ok(None) => self.info(format!("L'appli est à jour (version {})", maj::VERSION)),
                    Err(e) => self.log.push((false, format!("Mise à jour : {e}"))),
                }
                self.update = Some(r);
            }
            Msg::UpdateStarted(r) => {
                self.update_busy = false;
                match r {
                    Ok(()) => self.quit = true,
                    Err(e) => self.log.push((false, format!("Mise à jour : {e}"))),
                }
            }
            Msg::Essai(i, r) => {
                self.essai_busy = r.is_ok() && i + 1 < essai::STEPS.len();
                self.log.push((r.is_ok(), format!("Essai guidé, {} : {}", essai::STEPS[i].0, r.as_ref().unwrap_or_else(|e| e))));
                self.essai[i] = Some(r);
            }
            Msg::Place(Ok(v)) => {
                if self.place.is_err() {
                    self.info(format!("Studio connecté : « {} »", v["place"].as_str().unwrap_or("?")));
                }
                self.apply_place(v);
            }
            Msg::Place(Err(e)) => self.place = Err(e),
            Msg::Analytics(i, universe, r) => {
                if let Some(p) = self.saved.projects.get_mut(i).filter(|p| matches!(&p.stats, Some(Ok(s)) if s.universe_id == universe)) {
                    p.analytics = Some(r);
                }
            }
            Msg::Plan(p) => {
                self.plan = Some(p);
                self.agents_busy = false;
            }
            Msg::Catalog(r) => {
                self.catalog = Some(r);
                self.catalog_busy = false;
            }
            Msg::Publish(e) => self.handle_publish(e),
            Msg::Balance(i, name, r) => {
                self.balance_busy = false;
                match r {
                    Ok(list) => {
                        if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                            p.balance = list;
                        }
                    }
                    Err(e) => self.log.push((false, format!("Agent Équilibrage : {e}"))),
                }
            }
            Msg::Retours(i, name, r) => {
                self.retours_busy = false;
                match r {
                    Ok(list) => {
                        if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                            p.retours = list;
                        }
                    }
                    Err(e) => self.log.push((false, format!("Agent Retours des joueurs : {e}"))),
                }
            }
            Msg::Offers(i, name, r) => {
                self.offers_busy = false;
                match r {
                    Ok(list) => {
                        if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                            p.offers = list;
                        }
                    }
                    Err(e) => self.log.push((false, format!("Agent Monétisation : {e}"))),
                }
            }
            Msg::OfferCreated(i, name, k, r) => match r {
                Ok(id) => {
                    if let Some(o) = self.saved.projects.get_mut(i).filter(|p| p.name == name).and_then(|p| p.offers.get_mut(k)) {
                        o.id = Some(id);
                        self.log.push((true, format!("{} « {} » créé sur Roblox (ID {id}).", o.kind(), o.name)));
                    }
                }
                Err(e) => self.log.push((false, format!("Agent Monétisation : {e}"))),
            },
            Msg::Stats(i, id, r) => {
                if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.roblox_id.trim() == id) {
                    if let Ok(s) = &r {
                        publier::record(&mut p.history, s, &projects::now()[..10]);
                    }
                    p.stats = Some(r);
                }
            }
            Msg::Model(r) => {
                self.model_busy = false;
                match r {
                    Ok(m) => {
                        self.info(format!("Modèle 3D prêt : {}", m.glb.display()));
                        self.model_tex = None;
                        self.model = Some(m);
                    }
                    Err(e) => self.log.push((false, format!("Agent Modèles 3D : {e}"))),
                }
            }
            Msg::Event(i, name, work) => {
                self.event_busy = false;
                self.log.push((work.applied, format!("Événements : {}", work.summary)));
                if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                    p.add_work(work.clone());
                }
                self.event_last = Some(work);
            }
            Msg::Sculta(r) => {
                self.model_busy = false;
                match r {
                    Ok(s) => self.info(s),
                    Err(e) => self.log.push((false, e)),
                }
            }
            Msg::Saved(r) => {
                self.library_busy = false;
                match r {
                    Ok(p) => {
                        self.info(format!("Gardé dans la bibliothèque : {} ({})", p.name, p.kind));
                        self.piece_name.clear();
                        self.saved.library.insert(0, p);
                    }
                    Err(e) => self.log.push((false, format!("Bibliothèque : {e}"))),
                }
            }
            Msg::Inserted(r) => {
                self.library_busy = false;
                match r {
                    Ok(s) => self.info(format!("Bibliothèque : {s}")),
                    Err(e) => self.log.push((false, format!("Bibliothèque : {e}"))),
                }
            }
            Msg::Tree(i, name, r) => {
                self.tree_busy = false;
                match r {
                    Ok(tree) => {
                        if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                            p.place_tree = tree;
                            p.place_tree_date = projects::now();
                        }
                    }
                    Err(e) => self.log.push((false, format!("Arbre de la place : {e}"))),
                }
            }
            Msg::Chat(i, name, turn) => {
                self.agents_busy = false;
                let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) else { return };
                if !turn.reply.is_empty() {
                    p.add_chat("chef", "", &turn.reply);
                }
                for w in turn.works {
                    let text = format!("{} {} : {}", if w.applied { "✔" } else { "✖" }, w.task, w.summary);
                    p.add_chat("agent", &w.agent, &text);
                    p.add_work(w);
                }
                if !turn.decision.is_empty() {
                    p.add_decision(&turn.decision);
                    p.add_chat("chef", "", &format!("Décision retenue : {}", turn.decision));
                }
            }
            Msg::PlanSheet(i, name, r) => {
                self.agents_busy = false;
                let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) else { return };
                match r {
                    Ok(sheet) => {
                        p.plan = sheet;
                        p.add_chat("chef", "", "Voici la fiche de jeu, plus bas. Modifie-la ou demande-moi des changements, puis clique « Valider et tout construire » : les agents construisent tout et le jeu est testé.");
                    }
                    Err(e) => p.add_chat("chef", "", &format!("Je n'ai pas pu écrire le plan : {e}")),
                }
            }
            Msg::Traduction(t) => {
                self.translate_busy = false;
                match &t.ui {
                    Ok(s) => self.info(format!("Agent Traduction : {s}")),
                    Err(e) => self.log.push((false, format!("Agent Traduction (interface) : {e}"))),
                }
                self.translation = Some(t);
            }
            Msg::Reference(i, name, r) => {
                self.refs_busy = self.refs_busy.saturating_sub(1);
                match r {
                    Ok(r) => match self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                        Some(p) => p.references.push(r),
                        None => self.log.push((false, "Image de référence : le jeu a changé de nom, image ignorée.".into())),
                    },
                    Err(e) => self.log.push((false, format!("Image de référence : {e}"))),
                }
            }
            Msg::Restored(i, name, id, r) => {
                self.agents_busy = false;
                let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) else { return };
                match r {
                    // ID vide : version enregistrée sans retour en arrière (page Historique).
                    Ok(out) if id.is_empty() => self.log.push((true, format!("Historique : {out}"))),
                    Ok(out) => {
                        p.mark_undone(&id);
                        p.add_chat("chef", "", &format!("Annulé : {out}. Les travaux faits depuis sont défaits aussi."));
                    }
                    Err(e) => p.add_chat("chef", "", &format!("Annulation impossible : {e}")),
                }
            }
            Msg::Version(i, name, v) => {
                if let Some(p) = self.saved.projects.get_mut(i).filter(|p| p.name == name) {
                    p.add_version(&v.id, &v.label, &v.changes);
                }
            }
            Msg::Security(r) => {
                self.security_busy = false;
                self.issues = Some(r.map(|(scripts, issues)| {
                    self.scripts = scripts;
                    issues
                }));
            }
            Msg::SecurityFixed(log) => {
                self.security_busy = false;
                for l in &log {
                    self.log.push((l.starts_with('✔'), format!("Agent Sécurité : {l}")));
                }
                self.security_log = log;
                self.issues = None;
            }
            Msg::Perf(r) => {
                self.perf_busy = false;
                self.perf = Some(r);
            }
            Msg::Imported(Err(e)) => self.log.push((false, format!("Import des jeux : {e}"))),
            Msg::Imported(Ok(games)) => {
                let mut added = 0;
                for (name, place) in games {
                    if !self.saved.projects.iter().any(|p| p.roblox_id.trim() == place.to_string()) {
                        let mut p = Project::new(&name);
                        p.roblox_id = place.to_string();
                        p.steps[4] = true;
                        self.saved.projects.push(p);
                        added += 1;
                    }
                }
                self.info(format!("Import : {added} jeu(x) ajouté(s)."));
                self.refresh_all_stats();
            }
        }
    }

    /// Une action dans Studio, dans un thread : le résultat va au journal.
    fn studio_do(&mut self, what: String, f: impl FnOnce(&mcp::Mcp) -> Result<String, String> + Send + 'static) {
        self.info(format!("Studio : {what}…"));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let Some(m) = connect_studio(&tx) else { return };
            let r = f(&m);
            let _ = tx.send(Msg::Log(r.is_ok(), format!("Studio : {what} : {}", r.unwrap_or_else(|e| e))));
        });
    }

    fn start_agents(&mut self) {
        if mcp::bat_path().is_none() {
            self.log.push((false, "Agents : active d'abord le serveur MCP de Studio (Studio > Assistant > Gérer les serveurs MCP > « Enable Studio as MCP server »).".into()));
            self.page = Page::Log;
            return;
        }
        self.agents_busy = true;
        self.run_project = self.saved.current;
        self.agent_state = Default::default();
        self.agent_code = Default::default();
        self.plan = None;
        let style = self.saved.projects.get(self.saved.current).map(|p| references::context(&p.references)).unwrap_or_default();
        let req = if style.is_empty() { self.request.clone() } else { format!("{}\n{style}", self.request) };
        let tx = self.tx.clone();
        let cfg = self.saved.ai.clone();
        let plan_first = self.plan_first;
        std::thread::spawn(move || {
            if plan_first {
                if let Some(p) = ai::make_plan(&cfg, &req, &tx) {
                    let _ = tx.send(Msg::Plan(p));
                }
            } else if let Some(mcp) = connect_studio(&tx) {
                ai::run_pipeline(cfg, req, &mcp, tx)
            } else {
                let _ = tx.send(Msg::PipelineEnd);
            }
        });
    }

    /// Construit avec le plan relu par l'utilisateur.
    fn build_plan(&mut self, tasks: Vec<String>) {
        self.agents_busy = true;
        self.run_project = self.saved.current;
        let (cfg, req, tx) = (self.saved.ai.clone(), self.request.clone(), self.tx.clone());
        std::thread::spawn(move || match connect_studio(&tx) {
            Some(mcp) => {
                ai::build(cfg, req, tasks, &mcp, tx);
            }
            None => {
                let _ = tx.send(Msg::PipelineEnd);
            }
        });
    }

    fn search_catalog(&mut self) {
        self.catalog_busy = true;
        let (q, cat, tx) = (self.query.clone(), roblox::CATEGORIES[self.category].1, self.tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Catalog(roblox::search(&q, cat)));
        });
    }

    fn refresh_stats(&mut self, i: usize) {
        let Some(p) = self.saved.projects.get_mut(i) else { return };
        let Ok(id) = p.roblox_id.trim().parse::<u64>() else {
            p.stats = None;
            return;
        };
        let (tx, key) = (self.tx.clone(), p.roblox_id.trim().to_string());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Stats(i, key, roblox::game_stats(id)));
        });
    }

    /// Coche les étapes que la place ouverte a déjà commencées (sans jamais décocher).
    fn apply_place(&mut self, v: serde_json::Value) {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        let (parts, guis, scripts, place_id) = (n("parts"), n("guis"), n("scripts"), n("placeId"));
        let mut fill_id = false;
        if let Some(p) = self.current_project() {
            p.steps[0] |= parts > 10;
            p.steps[1] |= guis > 0;
            p.steps[2] |= scripts > 0;
            if place_id > 0 && p.roblox_id.trim().is_empty() {
                p.roblox_id = place_id.to_string();
                fill_id = true;
            }
        }
        if fill_id {
            self.refresh_stats(self.saved.current);
        }
        self.place = Ok(v);
    }

    fn refresh_all_stats(&mut self) {
        for i in 0..self.saved.projects.len() {
            self.refresh_stats(i);
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(20.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Roblox").size(22.0).strong().color(VIOLET));
            ui.label(RichText::new("IA").size(22.0).strong().color(BLUE));
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Studio, piloté par l'IA").color(MUTED));
        });
        ui.add_space(20.0);

        // Le menu défile si la fenêtre est trop basse pour toutes les pages.
        egui::ScrollArea::vertical().max_height((ui.available_height() - if ui.ctx().screen_rect().height() >= TALL { 150.0 } else { 90.0 }).max(120.0)).show(ui, |ui| {
            for (page, icon, label) in [
                (Page::Project, "📁", "Projet"),
                (Page::Agents, "✨", "Agents IA"),
                (Page::Models, "🎨", "Modèles 3D"),
                (Page::Translate, "🌐", "Traduction"),
                (Page::Events, "🎉", "Événements"),
                (Page::Catalog, "🏪", "Catalogue"),
                (Page::Dashboard, "📋", "Tableau de bord"),
                (Page::Games, "📊", "Mes jeux"),
                (Page::History, "🕘", "Historique"),
                (Page::Check, "🛡", "Sécurité et perf"),
                (Page::Publish, "🚀", "Publier"),
                (Page::Library, "📚", "Bibliothèque"),
                (Page::Build, "⬛", "Construire"),
                (Page::Code, "⌨", "Code Luau"),
                (Page::Settings, "⚙", "Réglages"),
                (Page::Log, "☰", "Journal"),
            ] {
                if nav_button(ui, self.page == page, icon, label).clicked() {
                    self.page = page;
                }
                ui.add_space(4.0);
            }
        });

        // Pousse la carte d'état en bas du menu.
        let card_h = if ui.ctx().screen_rect().height() >= TALL { 140.0 } else { 80.0 };
        ui.add_space((ui.available_height() - card_h).max(0.0));
        let (dot, title, detail) = match &self.place {
            Ok(v) => (GREEN, "Studio connecté", v["place"].as_str().unwrap_or("?").to_string()),
            Err(e) => (YELLOW, "En attente de Studio", e.clone()),
        };
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                theme::dot(ui, dot);
                ui.label(RichText::new(title).strong());
            });
            // Fenêtre basse : carte réduite, pour laisser la place au menu.
            if ui.ctx().screen_rect().height() >= TALL {
                ui.label(RichText::new(detail).color(MUTED).small());
                ui.label(RichText::new("Via le serveur MCP officiel de Studio").color(BLUE).small());
            }
        });
    }

    fn page_agents(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Agents IA", "Décris ton jeu : le chef découpe le travail, chaque agent construit sa partie dans Studio.");
        card(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.request).desired_rows(4).desired_width(f32::INFINITY).hint_text("Ex. : un simulateur de pizzeria avec une boutique…"));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Projet").color(MUTED));
                let names: Vec<String> = self.saved.projects.iter().map(|p| p.name.clone()).collect();
                let current = names.get(self.saved.current).cloned().unwrap_or_default();
                // Pas de changement de projet pendant que les agents travaillent.
                ui.add_enabled_ui(!self.agents_busy, |ui| {
                    egui::ComboBox::from_id_salt("projet").selected_text(current).show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut self.saved.current, i, n);
                        }
                    });
                });
                ui.add_space(12.0);
                if self.agents_busy {
                    ui.spinner();
                    ui.label(RichText::new("Les agents travaillent…").color(MUTED));
                } else if primary_button(ui, "Lancer les agents").clicked() {
                    self.start_agents();
                }
                ui.checkbox(&mut self.plan_first, "Voir le plan avant de construire");
            });
            ui.horizontal_wrapped(|ui| {
                let first = ai::candidates(&self.saved.ai).into_iter().next().unwrap_or_else(|| self.saved.ai.clone());
                let how = if self.saved.ai.manual { "choisie dans Réglages" } else { "choisie toute seule, la meilleure qui a encore des jetons" };
                ui.label(RichText::new(format!("IA : {} ({how}).", short_host(&first.url))).color(MUTED).small());
                quota_gauge(ui, &first.url);
            });
            if first_is_pollinations(&self.saved.ai) {
                ui.label(RichText::new("L'IA gratuite sans clé ne répond qu'une fois toutes les 45 s : compte ~4 min. Une clé Groq ou Gemini gratuite va bien plus vite.").color(MUTED).small());
            }
        });
        ui.add_space(12.0);

        // Mode Plan : chaque tâche du chef se modifie, se vide (agent sauté) ou se remplit.
        let mut go = None;
        if let Some(plan) = &mut self.plan {
            card(ui, |ui| {
                ui.label(RichText::new("Plan du chef : modifie, vide ou ajoute une tâche, puis construis.").strong());
                // Une ligne par agent : nom à largeur fixe, puis la tâche sur toute la largeur restante
                // (dans une Grid, le champ n'avait presque pas de place : une lettre par ligne).
                for (agent, task) in ai::AGENTS.iter().zip(plan.iter_mut()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_sized([110.0, 20.0], egui::Label::new(RichText::new(agent.name).color(VIOLET).strong()));
                        let w = (ui.available_width() - 70.0).max(200.0);
                        ui.add(egui::TextEdit::multiline(task).desired_rows(2).desired_width(w).hint_text("vide = cet agent ne fait rien"));
                        if ui.small_button("Vider").clicked() {
                            task.clear();
                        }
                    });
                    ui.add_space(4.0);
                }
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, "Construire").clicked() {
                        go = Some(Some(plan.clone()));
                    }
                    if secondary_button(ui, "Annuler").clicked() {
                        go = Some(None);
                    }
                });
            });
            ui.add_space(12.0);
        }
        match go {
            Some(Some(tasks)) => {
                self.plan = None;
                self.build_plan(tasks);
            }
            Some(None) => self.plan = None,
            None => {}
        }

        // Chef puis un agent par carte, de 1 à 4 cartes par ligne selon la largeur.
        let names: Vec<&str> = std::iter::once("Chef de projet").chain(ai::AGENTS.iter().map(|a| a.name)).collect();
        let roles: Vec<&str> = std::iter::once("Découpe la demande").chain(ai::AGENTS.iter().map(|a| a.role)).collect();
        let per_row = ((ui.available_width() / 230.0) as usize).clamp(1, 4);
        for row in 0..names.len().div_ceil(per_row) {
            ui.columns(per_row, |cols| {
                for (c, ui) in cols.iter_mut().enumerate() {
                    let i = row * per_row + c;
                    if i >= names.len() {
                        break;
                    }
                    let state = &self.agent_state[i];
                    let color = match state.as_str() {
                        "" | "Rien à faire" | "Rien trouvé" => MUTED,
                        "Terminé" | "Plan prêt" => GREEN,
                        "Échec" | "Studio absent" => RED,
                        _ => YELLOW,
                    };
                    card(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            theme::dot(ui, color);
                            ui.label(RichText::new(names[i]).strong());
                        });
                        ui.label(RichText::new(roles[i]).color(MUTED).small());
                        ui.label(if state.is_empty() { "En attente" } else { state });
                        if !self.agent_code[i].is_empty() {
                            egui::CollapsingHeader::new("Voir le code").id_salt(("code", i)).show(ui, |ui| {
                                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                    ui.label(RichText::new(&self.agent_code[i]).monospace().small());
                                });
                            });
                        }
                    });
                }
            });
            ui.add_space(8.0);
        }
        ui.label(RichText::new("Si Studio renvoie une erreur, l'agent corrige son code. Puis le Testeur joue au jeu et renvoie les bugs aux agents (3 corrections au plus). Chaque travail s'annule depuis la page Projet (copie de sauvegarde prise avant).").color(MUTED).small());
    }

    /// Lit l'arbre de la place ouverte dans Studio pour le jeu actif.
    fn refresh_tree(&mut self) {
        let Some(p) = self.saved.projects.get(self.saved.current) else { return };
        self.tree_busy = true;
        let (i, name, tx) = (self.saved.current, p.name.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let tree = connect_studio(&tx).ok_or("Studio n'est pas joignable".to_string()).and_then(|m| m.run_luau(ai::TREE_LUAU));
            let _ = tx.send(Msg::Tree(i, name, tree));
        });
    }

    /// Analyse une image glissée dans la fenêtre (dans un thread) et l'ajoute au jeu actif.
    fn add_reference(&mut self, path: std::path::PathBuf) {
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get(i) else { return };
        self.refs_busy += 1;
        let (name, cfg, tx) = (p.name.clone(), self.saved.ai.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Reference(i, name, references::add(&cfg, &path)));
        });
    }

    /// Envoie le message du chat au chef.
    fn send_chat(&mut self) {
        let text = self.chat_input.trim().to_string();
        self.chat_input.clear();
        self.ask_chef(text);
    }

    /// Mode « depuis une phrase » : crée le jeu, puis le chef écrit son plan à partir de la phrase.
    fn game_from_idea(&mut self) {
        let idea = self.idea.trim().to_string();
        if idea.is_empty() {
            return;
        }
        let name: String = idea.chars().take(40).collect();
        self.saved.projects.push(Project::new(name.trim()));
        self.saved.current = self.saved.projects.len() - 1;
        self.idea.clear();
        self.ask_chef(idea);
    }

    /// Message au chef pour le jeu actif, avec la mémoire du jeu (dans un thread).
    fn ask_chef(&mut self, text: String) {
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get_mut(i) else { return };
        if text.is_empty() {
            return;
        }
        // Plan pas encore validé : le message sert à écrire la fiche de jeu, rien n'est construit.
        if !p.plan_ok() {
            p.add_chat("user", "", &text);
            self.agents_busy = true;
            let (name, plan, cfg, tx) = (p.name.clone(), p.plan.clone(), self.saved.ai.clone(), self.tx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::PlanSheet(i, name, gameplan::write(&cfg, &plan, &text)));
            });
            return;
        }
        // Contexte pris avant d'ajouter le message (il est envoyé à part).
        let context = p.context();
        let (name, old_tree) = (p.name.clone(), p.place_tree.clone());
        p.add_chat("user", "", &text);
        self.agents_busy = true;
        self.run_project = i;
        self.agent_state = Default::default();
        self.agent_code = Default::default();
        let (cfg, tx) = (self.saved.ai.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let mcp = if mcp::bat_path().is_some() { connect_studio(&tx) } else { None };
            // L'arbre est relu à chaque message pour que le chef voie la place telle qu'elle est.
            let tree = match mcp.as_ref().map(|m| m.run_luau(ai::TREE_LUAU)) {
                Some(Ok(t)) => {
                    let _ = tx.send(Msg::Tree(i, name.clone(), Ok(t.clone())));
                    t
                }
                _ => old_tree,
            };
            let context = format!("{context}Arbre de la place dans Studio :\n{}\n", if tree.is_empty() { "(inconnu)" } else { &tree });
            let turn = ai::chat_turn(cfg, context, text, mcp.as_ref(), tx.clone());
            let _ = tx.send(Msg::Chat(i, name, turn));
        });
    }

    /// Mode « corriger ce bug » : le Testeur reproduit le bug dans Studio et le fait corriger (dans un thread).
    fn fix_bug(&mut self) {
        let bug = self.bug_input.trim().to_string();
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get_mut(i) else { return };
        if bug.is_empty() {
            return;
        }
        self.bug_input.clear();
        // Dernier travail réussi de chaque agent : c'est lui qu'on corrige.
        let mut works: Vec<projects::Work> = vec![];
        for w in p.work.iter().rev().filter(|w| w.applied && !w.undone) {
            if !works.iter().any(|x| x.agent == w.agent) {
                works.push(w.clone());
            }
        }
        let (context, name) = (p.context(), p.name.clone());
        p.add_chat("user", "", &format!("Bug à corriger : {bug}"));
        self.agents_busy = true;
        self.run_project = i;
        let (cfg, tx) = (self.saved.ai.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let (reply, works) = match connect_studio(&tx) {
                Some(m) if m.can_playtest() => ("Le Testeur a fini, voici ce qu'il a fait.".to_string(), testeur::fix_bug(&cfg, &context, &bug, works, &m, &tx)),
                Some(_) => ("Ce Studio ne sait pas lancer de partie par MCP : impossible de reproduire le bug.".to_string(), vec![]),
                None => ("Studio n'est pas connecté : ouvre la place puis renvoie le bug.".to_string(), vec![]),
            };
            let _ = tx.send(Msg::Chat(i, name, ai::Turn { reply, decision: String::new(), works }));
        });
    }

    fn check_update(&mut self) {
        self.update_busy = true;
        let (token, tx) = (self.saved.github_token.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Update(maj::latest(&token)));
        });
    }

    /// Bandeau en haut de chaque page quand une nouvelle version est sortie.
    fn update_banner(&mut self, ui: &mut egui::Ui) {
        let Some(Ok(Some(rel))) = self.update.clone() else { return };
        let mut install = false;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Nouvelle version {} disponible (tu as {}).", rel.version, maj::VERSION)).strong().color(GREEN));
                if self.update_busy {
                    ui.spinner();
                    ui.label(RichText::new("Téléchargement…").color(MUTED));
                } else if primary_button(ui, "Installer et redémarrer").clicked() {
                    install = true;
                }
            });
        });
        ui.add_space(12.0);
        if install {
            self.update_busy = true;
            let (token, tx) = (self.saved.github_token.clone(), self.tx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::UpdateStarted(maj::download_and_install(&rel, &token)));
            });
        }
    }

    /// Remet la place comme avant le travail `k` du jeu actif (dans un thread).
    fn undo_work(&mut self, k: usize) {
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get(i) else { return };
        let Some(id) = p.work.get(k).map(|w| w.backup.clone()).filter(|b| !b.is_empty()) else { return };
        self.agents_busy = true;
        let (name, tx) = (p.name.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let r = match connect_studio(&tx) {
                Some(m) => sauvegarde::restore(&m, &id),
                None => Err("Studio n'est pas connecté".into()),
            };
            let _ = tx.send(Msg::Restored(i, name, id.clone(), r));
        });
    }

    fn page_project(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Projet", "La mémoire du jeu : plan, place, décisions, travail des agents, et le chat avec le chef.");
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Jeu actif").color(MUTED));
            let names: Vec<String> = self.saved.projects.iter().map(|p| p.name.clone()).collect();
            let current = names.get(self.saved.current).cloned().unwrap_or_default();
            ui.add_enabled_ui(!self.agents_busy, |ui| {
                egui::ComboBox::from_id_salt("projet-actif").selected_text(current).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.saved.current, i, n);
                    }
                });
            });
            ui.label(RichText::new("(ajoute ou importe des jeux dans Mes jeux)").color(MUTED).small());
        });
        ui.horizontal_wrapped(|ui| {
            let r = ui.add_enabled(!self.agents_busy, egui::TextEdit::singleline(&mut self.idea).desired_width(fit(ui, 420.0)).hint_text("Nouveau jeu en une phrase : « un obby dans l'espace »"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !self.agents_busy && (secondary_button(ui, "Créer le jeu").clicked() || enter) {
                self.game_from_idea();
            }
        });
        ui.add_space(8.0);
        let busy = self.agents_busy;
        let tree_busy = self.tree_busy;
        let refs_busy = self.refs_busy;
        // Images glissées dans la fenêtre pendant que la page Projet est ouverte.
        let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for path in dropped {
            self.add_reference(path);
        }
        let (mut send, mut refresh, mut skeleton, mut build_all, mut undo, mut fix_bug) = (false, false, false, false, None, false);
        let confirm_undo = &mut self.confirm_undo;
        let Some(p) = self.saved.projects.get_mut(self.saved.current) else { return };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Chat
            card(ui, |ui| {
                ui.label(RichText::new("Chat avec le chef").strong());
                egui::ScrollArea::vertical().id_salt("chat").max_height(320.0).stick_to_bottom(true).show(ui, |ui| {
                    if p.chat.is_empty() {
                        ui.label(RichText::new("Demande une chose à la fois : « ajoute un chrono en haut », « refais le sol en sable »…").color(MUTED));
                    }
                    for m in &p.chat {
                        let (who, color) = match m.role.as_str() {
                            "user" => ("Toi", BLUE),
                            "agent" => (m.agent.as_str(), GREEN),
                            _ => ("Chef", VIOLET),
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(who).strong().color(color));
                            ui.label(RichText::new(&m.date).color(MUTED).small());
                        });
                        ui.label(&m.text);
                        ui.add_space(6.0);
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let r = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.chat_input).desired_width(ui.available_width() - 110.0).hint_text("Ton message au chef…"));
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if busy {
                        ui.spinner();
                        ui.label(RichText::new("Le chef travaille…").color(MUTED));
                    } else if primary_button(ui, "Envoyer").clicked() || enter {
                        send = true;
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.bug_input).desired_width(ui.available_width() - 150.0).hint_text("Un bug ? Décris-le : le Testeur le reproduit dans Studio puis le corrige"));
                    if !busy && secondary_button(ui, "Corriger ce bug").clicked() {
                        fix_bug = true;
                    }
                });
            });
            ui.add_space(12.0);
            // Plan de jeu : validé avant toute construction.
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Plan de jeu").strong());
                    if p.plan_ok() {
                        ui.label(RichText::new("✔ validé").color(GREEN));
                    } else {
                        ui.label(RichText::new("à valider avant de construire").color(YELLOW));
                    }
                });
                // Un modèle ne remplace qu'un plan vide ou un autre modèle pas modifié.
                let replaceable = p.plan.trim().is_empty() || gameplan::TEMPLATES.iter().any(|t| t.plan == p.plan);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Partir d'un modèle :").color(MUTED));
                    for t in &gameplan::TEMPLATES {
                        if ui.add_enabled(!busy && replaceable, egui::Button::new(t.name)).clicked() {
                            (p.plan, p.template) = (t.plan.into(), t.name.into());
                        }
                    }
                    ui.label(RichText::new("ou décris ton idée au chef dans le chat.").color(MUTED).small());
                });
                ui.add_enabled(!busy, egui::TextEdit::multiline(&mut p.plan).desired_rows(6).desired_width(f32::INFINITY).hint_text("Genre, boucle de jeu, écrans, objets, règles…"));
                ui.horizontal_wrapped(|ui| {
                    if !busy && !p.plan_ok() && !p.plan.trim().is_empty() {
                        // Mode « depuis une phrase » : un clic, et tout le plan se construit puis se teste.
                        if primary_button(ui, "Valider et tout construire").clicked() {
                            p.plan_validated = p.plan.clone();
                            build_all = true;
                        }
                        if secondary_button(ui, "Valider seulement").clicked() {
                            p.plan_validated = p.plan.clone();
                            p.add_chat("chef", "", "Plan validé. Dis-moi quoi construire en premier.");
                        }
                    }
                    if let Some(t) = gameplan::template(&p.template).filter(|_| p.plan_ok() && !busy) {
                        if secondary_button(ui, &format!("Poser le squelette {} dans Studio", t.name)).clicked() {
                            skeleton = true;
                        }
                    }
                });
            });
            ui.add_space(12.0);
            // Images de référence
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Images de référence").strong());
                    if refs_busy > 0 {
                        ui.spinner();
                        ui.label(RichText::new("L'IA regarde l'image…").color(MUTED).small());
                    }
                });
                ui.label(RichText::new("Glisse ici la capture d'un jeu que tu aimes (PNG ou JPEG) : l'IA en tire le style, que le chef et les agents Map et Interface suivront. Il faut une clé gratuite Gemini ou Groq.").color(MUTED).small());
                let mut remove = None;
                for (k, r) in p.references.iter_mut().enumerate() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::Image::new(format!("file://{}", r.file.replace('\\', "/"))).max_width(160.0).max_height(100.0));
                        ui.vertical(|ui| {
                            ui.add(egui::TextEdit::multiline(&mut r.style).desired_rows(4).desired_width(f32::INFINITY));
                            if ui.small_button("Supprimer").clicked() {
                                remove = Some(k);
                            }
                        });
                    });
                }
                if let Some(k) = remove {
                    let r = p.references.remove(k);
                    let _ = std::fs::remove_file(r.file);
                }
            });
            ui.add_space(12.0);
            // Arbre de la place
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Arbre de la place").strong());
                    if !p.place_tree_date.is_empty() {
                        ui.label(RichText::new(format!("lu le {}", p.place_tree_date)).color(MUTED).small());
                    }
                    if tree_busy {
                        ui.spinner();
                    } else if ui.small_button("Rafraîchir depuis Studio").clicked() {
                        refresh = true;
                    }
                });
                if p.place_tree.is_empty() {
                    ui.label(RichText::new("Pas encore lu : ouvre la place dans Studio puis rafraîchis.").color(MUTED));
                } else {
                    egui::ScrollArea::vertical().id_salt("arbre").max_height(220.0).show(ui, |ui| {
                        ui.label(RichText::new(&p.place_tree).monospace().small());
                    });
                }
            });
            ui.add_space(12.0);
            // Décisions
            card(ui, |ui| {
                ui.label(RichText::new("Décisions").strong());
                let mut remove = None;
                for (k, d) in p.decisions.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&d.text);
                        ui.label(RichText::new(&d.date).color(MUTED).small());
                        if ui.small_button("Supprimer").clicked() {
                            remove = Some(k);
                        }
                    });
                }
                if let Some(k) = remove {
                    p.decisions.remove(k);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_decision).desired_width(fit(ui, 360.0)).hint_text("Ex. : thème île tropicale"));
                    if secondary_button(ui, "Ajouter").clicked() {
                        p.add_decision(&self.new_decision);
                        self.new_decision.clear();
                    }
                });
            });
            ui.add_space(12.0);
            // Travail des agents, regroupé par agent (le plus récent en haut).
            card(ui, |ui| {
                ui.label(RichText::new("Travail des agents").strong());
                if p.work.is_empty() {
                    ui.label(RichText::new("Rien encore : écris au chef ci-dessus.").color(MUTED));
                }
                let mut agents: Vec<&str> = p.work.iter().map(|w| w.agent.as_str()).collect();
                agents.sort();
                agents.dedup();
                for agent in agents {
                    let list: Vec<(usize, &projects::Work)> = p.work.iter().enumerate().rev().filter(|(_, w)| w.agent == agent).collect();
                    egui::CollapsingHeader::new(format!("{agent} ({})", list.len())).id_salt(("travail", agent)).show(ui, |ui| {
                        for (k, w) in list {
                            ui.horizontal_wrapped(|ui| {
                                let (state, color) = match (w.undone, w.applied) {
                                    (true, _) => ("annulé", MUTED),
                                    (_, true) => ("appliqué", GREEN),
                                    _ => ("erreur", RED),
                                };
                                ui.label(RichText::new(state).color(color).small());
                                ui.label(RichText::new(&w.date).color(MUTED).small());
                                ui.label(&w.task);
                                if !w.backup.is_empty() && !w.undone && !busy {
                                    if *confirm_undo == Some(k) {
                                        if ui.small_button("Confirmer l'annulation").on_hover_text("Les travaux faits après celui-ci sont défaits aussi.").clicked() {
                                            undo = Some(k);
                                        }
                                        if ui.small_button("Non").clicked() {
                                            *confirm_undo = None;
                                        }
                                    } else if ui.small_button("Annuler").on_hover_text("Remet la place comme juste avant ce travail.").clicked() {
                                        *confirm_undo = Some(k);
                                    }
                                }
                            });
                            ui.label(RichText::new(&w.summary).color(MUTED).small());
                            if !w.code.is_empty() {
                                egui::CollapsingHeader::new("Code").id_salt(("code-travail", k)).show(ui, |ui| {
                                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                        ui.label(RichText::new(&w.code).monospace().small());
                                    });
                                });
                            }
                            ui.add_space(6.0);
                        }
                    });
                }
            });
        });
        if send {
            self.send_chat();
        }
        if fix_bug {
            self.fix_bug();
        }
        if refresh {
            self.refresh_tree();
        }
        if skeleton {
            self.place_skeleton();
        }
        if build_all {
            self.ask_chef(BUILD_ALL.into());
        }
        if let Some(k) = undo {
            self.confirm_undo = None;
            self.undo_work(k);
        }
    }

    /// Pose dans Studio le décor et le script du modèle de départ du jeu actif.
    fn place_skeleton(&mut self) {
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get(i) else { return };
        let Some(t) = gameplan::template(&p.template) else { return };
        self.agents_busy = true;
        self.run_project = i;
        let (name, tx) = (p.name.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let mcp = if mcp::bat_path().is_some() { connect_studio(&tx) } else { None };
            let code = t.luau();
            let mut w = projects::Work { agent: "Modèle de départ".into(), task: format!("squelette {}", t.name), code: code.clone(), date: projects::now(), ..Default::default() };
            match mcp.as_ref().map_or(Err("Studio n'est pas connecté".into()), |m| m.run_luau(&code)) {
                Ok(out) => {
                    (w.summary, w.applied) = (out, true);
                    // Décor (Map) et règles (Scripts) sont posés.
                    let _ = tx.send(Msg::StepDone(0));
                    let _ = tx.send(Msg::StepDone(2));
                }
                Err(e) => w.summary = e,
            }
            let _ = tx.send(Msg::Chat(i, name, ai::Turn { reply: String::new(), decision: String::new(), works: vec![w] }));
        });
    }

    fn page_catalog(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Catalogue", "Cherche dans le Creator Store et insère en un clic dans Studio.");
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.query).desired_width(fit(ui, 320.0)).hint_text("arbre, voiture, épée…"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                for (i, (name, _)) in roblox::CATEGORIES.iter().enumerate() {
                    ui.selectable_value(&mut self.category, i, *name);
                }
                if (primary_button(ui, "Chercher").clicked() || enter) && !self.query.trim().is_empty() {
                    self.search_catalog();
                }
                if self.catalog_busy {
                    ui.spinner();
                }
            });
        });
        ui.add_space(12.0);
        let mut insert = None;
        match &self.catalog {
            None => {
                ui.label(RichText::new("Tape un mot-clé puis Entrée.").color(MUTED));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(format!("Erreur : {e}")).color(RED));
            }
            Some(Ok(list)) if list.is_empty() => {
                ui.label(RichText::new("Aucun résultat.").color(MUTED));
            }
            Some(Ok(list)) => {
                let models = roblox::CATEGORIES[self.category].1 == 10 || roblox::CATEGORIES[self.category].1 == 40;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for a in list {
                        card(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                thumb(ui, a.thumb.as_deref());
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&a.name).strong());
                                    let mut info = format!("par {}{}", a.creator, if a.verified { " ✔" } else { "" });
                                    if let Some(p) = a.up_percent {
                                        info += &format!(" · {p} % d'avis positifs ({} votes)", fmt_num(a.votes as u64));
                                    }
                                    info += if a.free { " · gratuit" } else { " · payant" };
                                    if a.has_scripts {
                                        info += " · contient des scripts";
                                    }
                                    ui.label(RichText::new(info).color(MUTED).small());
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.hyperlink_to("Voir", format!("https://create.roblox.com/store/asset/{}", a.id));
                                    if ui.button("Copier l'ID").clicked() {
                                        ui.ctx().copy_text(a.id.to_string());
                                    }
                                    if models && secondary_button(ui, "Insérer dans Studio").clicked() {
                                        insert = Some((a.id, a.name.clone()));
                                    }
                                });
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
            }
        }
        if let Some((id, name)) = insert {
            self.studio_do(format!("insérer « {name} » ({id})"), move |m| m.insert_asset(id));
        }
    }

    fn page_games(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Mes jeux", "Avancement de chaque jeu, et stats Roblox une fois publié.");
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_project).desired_width(fit(ui, 260.0)).hint_text("Nom du nouveau jeu"));
            if secondary_button(ui, "Ajouter").clicked() && !self.new_project.trim().is_empty() {
                self.saved.projects.push(Project::new(self.new_project.trim()));
                self.new_project.clear();
            }
            if secondary_button(ui, "Actualiser les stats").clicked() {
                self.refresh_all_stats();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Ton ID utilisateur Roblox").color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut self.saved.roblox_user_id).desired_width(fit(ui, 140.0)).hint_text("dans l'URL de ton profil"));
            if secondary_button(ui, "Importer mes jeux publiés").clicked() {
                match self.saved.roblox_user_id.trim().parse::<u64>() {
                    Ok(id) => {
                        let tx = self.tx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(Msg::Imported(roblox::user_games(id)));
                        });
                    }
                    Err(_) => self.log.push((false, "Import : l'ID utilisateur doit être un nombre.".into())),
                }
            }
        });
        if let Ok(v) = &self.place {
            let n = |k: &str| v[k].as_u64().unwrap_or(0);
            ui.label(
                RichText::new(format!(
                    "Place ouverte dans Studio « {} » : {} pièces · {} scripts · {} interfaces",
                    v["place"].as_str().unwrap_or("?"),
                    n("parts"),
                    n("scripts"),
                    n("guis")
                ))
                .color(BLUE),
            );
        }
        ui.label(
            RichText::new("Retours des joueurs : glisse ici l'export CSV (Creator Dashboard > Retours > Exporter), il est lu pour le projet actuel.")
                .color(MUTED)
                .small(),
        );
        let dropped: Option<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"))));
        if let Some(path) = dropped {
            self.ask_retours(self.saved.current, Some(path));
        }
        ui.add_space(8.0);

        let mut delete = None;
        let mut refresh = None;
        let mut retours = None;
        let retours_busy = self.retours_busy;
        let mut deep = None;
        let mut balance = None;
        let mut give = None;
        let balance_busy = self.balance_busy;
        let mut offers = None;
        let mut create = None;
        let mut wire = None;
        let offers_busy = self.offers_busy;
        let has_key = !self.saved.analytics_key.trim().is_empty();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            publier::compare_view(ui, &self.saved.projects);
            for (i, p) in self.saved.projects.iter_mut().enumerate() {
                card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(fit(ui, 240.0)).font(egui::TextStyle::Heading));
                        if self.saved.current == i {
                            ui.label(RichText::new("projet actuel").color(VIOLET).small());
                        } else if ui.small_button("Choisir pour les agents").clicked() {
                            self.saved.current = i;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Supprimer").clicked() {
                                delete = Some(i);
                            }
                        });
                    });
                    progress_bar(ui, p.progress());
                    ui.horizontal_wrapped(|ui| {
                        for (s, done) in STEPS.iter().zip(p.steps.iter_mut()) {
                            ui.checkbox(done, *s);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("ID Roblox").color(MUTED));
                        ui.add(egui::TextEdit::singleline(&mut p.roblox_id).desired_width(fit(ui, 160.0)).hint_text("ID de place"));
                        if ui.small_button("Stats").clicked() {
                            refresh = Some(i);
                        }
                    });
                    match &p.stats {
                        None => {
                            ui.label(RichText::new("Pas encore publié : mets l'ID de place (le nombre dans l'URL du jeu) pour voir les stats.").color(MUTED).small());
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(e).color(RED).small());
                        }
                        Some(Ok(s)) => {
                            stats_row(ui, s);
                            let dau = p.analytics.as_ref().and_then(|a| a.as_ref().ok()).and_then(|a| a.first());
                            publier::history_view(ui, i, &p.history, dau);
                            ui.horizontal_wrapped(|ui| {
                                if has_key {
                                    if ui.small_button("Stats avancées (30 jours)").clicked() {
                                        deep = Some((i, s.universe_id));
                                    }
                                } else {
                                    ui.label(RichText::new("Joueurs par jour, rétention et revenus : ajoute une clé Analytics dans Réglages.").color(MUTED).small());
                                }
                            });
                            match &p.analytics {
                                None => {}
                                Some(Err(e)) => {
                                    ui.label(RichText::new(format!("Stats avancées : {e}")).color(RED).small());
                                }
                                Some(Ok(series)) => analytics_view(ui, i, series),
                            }
                            ui.horizontal_wrapped(|ui| {
                                if balance_busy {
                                    ui.spinner();
                                    ui.label(RichText::new("L'agent Équilibrage lit les chiffres…").color(MUTED).small());
                                } else if ui.small_button("⚖ Conseils d'équilibrage").on_hover_text("L'IA lit ces stats et propose des réglages : difficulté, prix, récompenses.").clicked() {
                                    balance = Some(i);
                                }
                                if retours_busy {
                                    ui.spinner();
                                    ui.label(RichText::new("L'agent Retours lit les avis et les badges…").color(MUTED).small());
                                } else if ui.small_button("💬 Retours des joueurs").on_hover_text("L'IA lit les badges du jeu (et l'export CSV des avis si tu le glisses ici) et en tire des tâches.").clicked() {
                                    retours = Some(i);
                                }
                            });
                            for b in &p.balance {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("Donner aux agents").clicked() {
                                        give = Some((i, b.clone()));
                                    }
                                    ui.label(RichText::new(b).small());
                                });
                            }
                            if !p.retours.is_empty() {
                                ui.label(RichText::new("Tâches tirées des retours des joueurs").strong().small());
                            }
                            for t in &p.retours {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("Donner aux agents").clicked() {
                                        give = Some((i, format!("Retour des joueurs à corriger dans le jeu existant (ne reconstruis pas le reste) : {t}")));
                                    }
                                    ui.label(RichText::new(t).small());
                                });
                            }
                            ui.horizontal_wrapped(|ui| {
                                if offers_busy {
                                    ui.spinner();
                                    ui.label(RichText::new("L'agent Monétisation prépare les offres…").color(MUTED).small());
                                } else if ui.small_button("💰 Monétisation").on_hover_text("L'IA propose des Game Passes et des Developer Products, avec des prix tirés de ces stats.").clicked() {
                                    offers = Some(i);
                                }
                            });
                            for (k, o) in p.offers.iter_mut().enumerate() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(o.kind()).color(VIOLET).small());
                                    match o.id {
                                        Some(id) => {
                                            ui.label(RichText::new(format!("{} · {} R$ · ID {id}", o.name, o.price)).small());
                                        }
                                        None => {
                                            ui.add(egui::TextEdit::singleline(&mut o.name).desired_width(fit(ui, 160.0)));
                                            ui.add(egui::DragValue::new(&mut o.price).range(1..=1_000_000).suffix(" R$"));
                                            if has_key && ui.small_button("Créer sur Roblox").clicked() {
                                                create = Some((i, s.universe_id, k, o.clone()));
                                            }
                                        }
                                    }
                                    ui.label(RichText::new(&o.description).color(MUTED).small());
                                });
                            }
                            if !p.offers.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    if !has_key {
                                        ui.label(RichText::new("Pour créer les offres sur Roblox : clé avec game-pass:write et developer-product:write dans Réglages.").color(MUTED).small());
                                    }
                                    if p.offers.iter().any(|o| o.id.is_some()) && ui.small_button("Brancher dans le jeu").on_hover_text("L'agent Économie ajoute les boutons d'achat et leurs effets.").clicked() {
                                        wire = Some((i, monetisation::wiring(&p.offers)));
                                    }
                                });
                            }
                        }
                    }
                    ui.add(egui::TextEdit::singleline(&mut p.notes).desired_width(f32::INFINITY).hint_text("Notes : prochaine chose à faire…"));
                });
                ui.add_space(8.0);
            }
        });
        if let Some(i) = refresh {
            self.refresh_stats(i);
        }
        if let Some(i) = balance {
            self.ask_balance(i);
        }
        if let Some(i) = retours {
            self.ask_retours(i, None);
        }
        if let Some(i) = offers {
            self.ask_offers(i);
        }
        if let Some((i, universe, k, o)) = create {
            let (key, name, tx) = (self.saved.analytics_key.clone(), self.saved.projects[i].name.clone(), self.tx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::OfferCreated(i, name, k, monetisation::create(&key, universe, &o)));
            });
        }
        if let Some((i, w)) = wire {
            self.saved.current = i;
            self.request = w;
            self.page = Page::Agents;
        }
        if let Some((i, b)) = give {
            self.saved.current = i;
            self.request = if b.starts_with("Retour des joueurs") { b } else { format!("Réglage d'équilibrage à appliquer au jeu existant (ne reconstruis pas le reste) : {b}") };
            self.page = Page::Agents;
        }
        if let Some((i, universe)) = deep {
            let (key, tx) = (self.saved.analytics_key.clone(), self.tx.clone());
            std::thread::spawn(move || {
                let r = roblox::METRICS.iter().map(|(m, _)| roblox::analytics(&key, universe, m, 30)).collect();
                let _ = tx.send(Msg::Analytics(i, universe, r));
            });
        }
        if let Some(i) = delete {
            self.saved.projects.remove(i);
            // Le projet actuel garde le même jeu même si sa position recule.
            if i < self.saved.current {
                self.saved.current -= 1;
            } else if self.saved.current >= self.saved.projects.len() {
                self.saved.current = 0;
            }
            // Idem pour le jeu que les agents construisent en ce moment.
            if i < self.run_project {
                self.run_project -= 1;
            } else if i == self.run_project {
                self.run_project = usize::MAX; // jeu effacé : ses étapes ne vont à aucun autre
            }
            self.refresh_all_stats();
        }
    }

    /// Agent Équilibrage : envoie le plan et les stats du jeu à l'IA, réponse dans Msg::Balance.
    fn ask_balance(&mut self, i: usize) {
        let Some(p) = self.saved.projects.get(i) else { return };
        let Some(Ok(stats)) = &p.stats else { return };
        let analytics = match &p.analytics {
            Some(Ok(series)) => Some(series.clone()),
            _ => None,
        };
        let facts = equilibrage::facts(stats, analytics.as_deref());
        let (cfg, context, name, tx) = (self.saved.ai.clone(), p.context(), p.name.clone(), self.tx.clone());
        self.balance_busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Balance(i, name, equilibrage::advise(&cfg, &context, &facts)));
        });
    }

    /// Agent Retours des joueurs : avis (CSV glissé) + badges -> tâches, réponse dans Msg::Retours.
    fn ask_retours(&mut self, i: usize, csv: Option<std::path::PathBuf>) {
        if self.retours_busy {
            return;
        }
        let Some(p) = self.saved.projects.get(i) else { return };
        let stats = match &p.stats {
            Some(Ok(s)) => Some(s.clone()),
            _ => None,
        };
        let (cfg, context, name, tx) = (self.saved.ai.clone(), p.context(), p.name.clone(), self.tx.clone());
        self.retours_busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Retours(i, name, retours::analyse(&cfg, &context, stats.as_ref(), csv.as_deref())));
        });
    }

    /// Agent Monétisation : mêmes chiffres que l'Équilibrage, réponse dans Msg::Offers.
    fn ask_offers(&mut self, i: usize) {
        let Some(p) = self.saved.projects.get(i) else { return };
        let Some(Ok(stats)) = &p.stats else { return };
        let analytics = match &p.analytics {
            Some(Ok(series)) => Some(series.clone()),
            _ => None,
        };
        let facts = equilibrage::facts(stats, analytics.as_deref());
        let (cfg, context, name, tx) = (self.saved.ai.clone(), p.context(), p.name.clone(), self.tx.clone());
        self.offers_busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Offers(i, name, monetisation::propose(&cfg, &context, &facts)));
        });
    }

    /// Teste une seule IA (sans bascule), résultat dans le journal.
    fn test_ai(&mut self, name: String, cfg: ai::AiConfig) {
        let tx = self.tx.clone();
        self.info(format!("Test de {name} en cours…"));
        std::thread::spawn(move || {
            let r = ai::chat_once(&cfg, &[json!({"role": "user", "content": "Réponds juste : OK, je suis prêt."})]);
            let _ = tx.send(match r {
                Ok(t) => Msg::Log(true, format!("{name} OK : {}", t.trim())),
                Err(e) => Msg::Log(false, format!("{name} en erreur : {e}")),
            });
        });
        self.page = Page::Log;
    }

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Réglages", "Les IA des agents. Si celle choisie échoue, l'appli bascule toute seule sur les autres qui ont une clé.");
        let mut test = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.essai_card(ui);
            ui.add_space(12.0);
            card(ui, |ui| {
                ui.label(RichText::new(format!("Mises à jour (version {})", maj::VERSION)).strong());
                ui.label(RichText::new("L'appli cherche la dernière version sur GitHub à chaque démarrage. Le dépôt est privé : colle un jeton GitHub qui peut lire le dépôt (permission Contents : lecture).").color(MUTED).small());
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.saved.github_token).password(true).desired_width(fit(ui, 360.0)).hint_text("jeton GitHub"));
                    if self.update_busy {
                        ui.spinner();
                    } else if secondary_button(ui, "Vérifier maintenant").clicked() {
                        self.check_update();
                    }
                });
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                ui.checkbox(&mut self.saved.ai.manual, "Choisir l'IA moi-même");
                ui.label(RichText::new(if self.saved.ai.manual {
                    "Clique « Utiliser » sur l'IA voulue. Si elle échoue, l'appli bascule sur les autres qui ont une clé."
                } else {
                    "Automatique : l'appli prend la meilleure IA qui a une clé (Gemini, puis Qwen, Groq, Z.ai, Cerebras, OpenRouter, Ollama s'il tourne, Pollinations), avec le modèle à jour, et bascule toute seule si elle échoue. Colle juste tes clés gratuites."
                }).color(MUTED).small());
                ui.add_space(8.0);
                // Une IA par bloc (nom et aide, puis clé et boutons qui reviennent à la ligne si la fenêtre est étroite).
                ui.vertical(|ui| {
                    for p in &ai::PRESETS {
                        let used = self.saved.ai.manual && self.saved.ai.url == p.url;
                        ui.vertical(|ui| {
                            ui.label(RichText::new(p.name).strong().color(if used { VIOLET } else { TEXT }));
                            ui.label(RichText::new(p.help).color(MUTED).small());
                            ui.hyperlink_to(RichText::new(if p.needs_key { "Obtenir la clé gratuite" } else { "Site" }).small(), p.key_url);
                        });
                        ui.horizontal_wrapped(|ui| {
                        if p.needs_key {
                            let key = self.saved.ai.keys.entry(p.name.to_string()).or_default();
                            ui.add(egui::TextEdit::singleline(key).password(true).desired_width(fit(ui, 220.0)).hint_text("clé API"));
                        } else {
                            ui.label(RichText::new("pas de clé").color(MUTED).small());
                        }
                        if used {
                            ui.label(RichText::new("utilisée").color(VIOLET).small());
                        } else if secondary_button(ui, "Utiliser").clicked() {
                            let keys = std::mem::take(&mut self.saved.ai.keys);
                            self.saved.ai = ai::AiConfig { keys, manual: true, ..p.config() };
                        }
                        if ui.small_button("Tester").clicked() {
                            let key = self.saved.ai.keys.get(p.name).cloned().unwrap_or_default();
                            test = Some((p.name.to_string(), ai::AiConfig { key, ..p.config() }));
                        }
                        ui.horizontal_wrapped(|ui| {
                            quota_gauge(ui, p.url);
                            // Seul OpenRouter donne son quota du jour sans faire d'appel à l'IA.
                            if p.name == "OpenRouter" && ui.small_button("⟳").on_hover_text("Lire le quota du jour").clicked() {
                                let key = self.saved.ai.keys.get(p.name).cloned().unwrap_or_default();
                                let tx = self.tx.clone();
                                std::thread::spawn(move || {
                                    let r = quota::refresh_openrouter(p.url, &key);
                                    let _ = tx.send(match r {
                                        Ok(q) => Msg::Log(true, format!("OpenRouter : {} requêtes gratuites restantes aujourd'hui", q.remaining.unwrap_or(0))),
                                        Err(e) => Msg::Log(false, format!("OpenRouter, quota illisible : {e}")),
                                    });
                                });
                            }
                        });
                        });
                        ui.separator();
                    }
                });
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                ui.label(RichText::new("IA personnalisée (toute adresse au format OpenAI, utilisée en premier)").strong());
                egui::Grid::new("ai").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label(RichText::new("Adresse").color(MUTED));
                    ui.add(egui::TextEdit::singleline(&mut self.saved.ai.url).desired_width(fit(ui, 520.0)));
                    ui.end_row();
                    ui.label(RichText::new("Modèle").color(MUTED));
                    ui.add(egui::TextEdit::singleline(&mut self.saved.ai.model).desired_width(fit(ui, 260.0)));
                    ui.end_row();
                    ui.label(RichText::new("Clé API").color(MUTED));
                    ui.add(egui::TextEdit::singleline(&mut self.saved.ai.key).password(true).desired_width(fit(ui, 360.0)).hint_text("vide = clé de la liste ci-dessus"));
                    ui.end_row();
                });
                ui.add_space(8.0);
                if primary_button(ui, "Tester avec bascule").clicked() {
                    let (cfg, tx) = (self.saved.ai.clone(), self.tx.clone());
                    self.info("Test de l'IA (avec bascule) en cours…".into());
                    std::thread::spawn(move || {
                        let r = ai::chat(&cfg, &[json!({"role": "user", "content": "Réponds juste : OK, je suis prêt."})]);
                        let _ = tx.send(match r {
                            Ok(t) => Msg::Log(true, format!("IA OK : {}", t.trim())),
                            Err(e) => Msg::Log(false, format!("IA en erreur : {e}")),
                        });
                    });
                    self.page = Page::Log;
                }
                ui.label(RichText::new("Les clés restent sur ce PC (%APPDATA%\\RobloxIA\\donnees.json).").color(MUTED).small());
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                ui.label(RichText::new("Stats avancées Roblox (joueurs par jour, rétention, revenus)").strong());
                ui.label(RichText::new("1. Ouvre la page des clés API Roblox (lien ci-dessous) et crée une clé.").color(MUTED).small());
                ui.label(RichText::new("2. Dans « Access Permissions », ajoute « universe-analytics », choisis ton jeu et coche universe.analytics:read.").color(MUTED).small());
                ui.label(RichText::new("3. Colle la clé ici, puis « Stats avancées » dans Mes jeux.").color(MUTED).small());
                ui.label(RichText::new("Pour que l'agent Monétisation crée les offres : coche aussi game-pass:write et developer-product:write sur ton jeu.").color(MUTED).small());
                ui.hyperlink_to("Créer une clé API Roblox", "https://create.roblox.com/dashboard/credentials");
                ui.add(egui::TextEdit::singleline(&mut self.saved.analytics_key).password(true).desired_width(fit(ui, 420.0)).hint_text("clé API Open Cloud"));
            });
        });
        if let Some((name, cfg)) = test {
            self.test_ai(name, cfg);
        }
    }

    /// Essai guidé : vérifie le MCP de Studio puis pose et joue un petit obby test.
    fn essai_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            ui.label(RichText::new("Essai guidé avec Studio").strong());
            ui.label(RichText::new("Vérifie toute la chaîne : serveur MCP, Luau, construction d'un petit obby, puis une partie test. À faire sur une Baseplate vide.").color(MUTED).small());
            ui.add_space(6.0);
            for (i, (name, help)) in essai::STEPS.iter().enumerate() {
                let (mark, color, detail) = match &self.essai[i] {
                    Some(Ok(d)) => ("✔", GREEN, d.clone()),
                    Some(Err(e)) => ("✖", RED, format!("{e}\n{help}")),
                    None if self.essai_busy && (i == 0 || matches!(self.essai[i - 1], Some(Ok(_)))) => ("…", TEXT, String::new()),
                    None => ("○", MUTED, String::new()),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(mark).color(color));
                    ui.label(RichText::new(*name).color(color));
                });
                if !detail.is_empty() {
                    ui.label(RichText::new(detail).color(MUTED).small());
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if !self.essai_busy && primary_button(ui, "Lancer l'essai").clicked() {
                    self.essai = Default::default();
                    self.essai_busy = true;
                    let tx = self.tx.clone();
                    std::thread::spawn(move || essai::run(&tx));
                }
                ui.hyperlink_to("Doc : activer le MCP de Studio", "https://create.roblox.com/docs/studio/mcp");
            });
        });
    }

    fn page_library(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Bibliothèque", "Garde les meilleurs morceaux d'un jeu (scripts, interface, modèles 3D) pour les remettre dans le suivant.");
        let studio = mcp::bat_path().is_some();
        let busy = self.library_busy;
        card(ui, |ui| {
            ui.label("Sélectionne un ou plusieurs objets dans Studio, donne un nom, puis garde-les.");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.piece_name).hint_text("Nom (ex. Boutique, Chrono, Checkpoint)").desired_width(fit(ui, 320.0)));
                if ui.add_enabled_ui(studio && !busy, |ui| primary_button(ui, "Garder la sélection")).inner.clicked() {
                    self.library_busy = true;
                    let from = self.saved.projects.get(self.saved.current).map(|p| p.name.clone()).unwrap_or_default();
                    let (name, tx) = (self.piece_name.clone(), self.tx.clone());
                    std::thread::spawn(move || {
                        let r = connect_studio(&tx).ok_or("Studio n'est pas connecté".to_string()).and_then(|m| bibliotheque::save_selection(&m, &name, &from));
                        let _ = tx.send(Msg::Saved(r));
                    });
                }
                if secondary_button(ui, "Ouvrir le dossier").clicked() {
                    if let Some(d) = bibliotheque::dir() {
                        let _ = std::fs::create_dir_all(&d);
                        let _ = std::process::Command::new("explorer").arg(d).spawn();
                    }
                }
                if busy {
                    ui.spinner();
                }
            });
            if !studio {
                ui.label(RichText::new("Studio n'est pas connecté.").color(YELLOW).small());
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label("Tout le jeu en fichiers Rojo (scripts en .luau, le reste en .rbxm), à garder sur GitHub.");
            ui.add_space(6.0);
            let game = self.saved.projects.get(self.saved.current).map(|p| p.name.clone()).unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled_ui(studio && !busy, |ui| primary_button(ui, "Exporter vers Rojo")).inner.clicked() {
                    self.library_busy = true;
                    let (game, tx) = (game.clone(), self.tx.clone());
                    std::thread::spawn(move || {
                        let r = connect_studio(&tx).ok_or("Studio n'est pas connecté".to_string()).and_then(|m| rojo::export(&m, &game));
                        let _ = tx.send(Msg::Inserted(r));
                    });
                }
                if secondary_button(ui, "Ouvrir le dossier").clicked() {
                    if let Some(d) = rojo::dir(&game) {
                        let _ = std::fs::create_dir_all(&d);
                        let _ = std::process::Command::new("explorer").arg(d).spawn();
                    }
                }
            });
            ui.label(RichText::new("Il faut Rojo 7.7 ou plus. Le terrain et les réglages des services ne sont pas exportés.").color(MUTED).small());
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Filtrer :");
            for k in ["", "Script", "Interface", "Modèle"] {
                let label = if k.is_empty() { "Tout" } else { k };
                if ui.selectable_label(self.library_filter == k, label).clicked() {
                    self.library_filter = k.into();
                }
            }
        });
        ui.add_space(8.0);
        if self.saved.library.is_empty() {
            ui.label(RichText::new("Rien de gardé pour l'instant.").color(MUTED));
            return;
        }
        let (mut insert, mut delete) = (None, None);
        for (i, p) in self.saved.library.iter().enumerate().filter(|(_, p)| self.library_filter.is_empty() || p.kind == self.library_filter) {
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&p.name).strong());
                        ui.label(RichText::new(format!("{} · va dans {} · de « {} » · {}", p.kind, p.service, p.from, p.date)).color(MUTED).small());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secondary_button(ui, "Supprimer").clicked() {
                            delete = Some(i);
                        }
                        if ui.add_enabled_ui(studio && !busy, |ui| primary_button(ui, "Mettre dans le jeu")).inner.clicked() {
                            insert = Some(i);
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
        if let Some(p) = insert.map(|i| self.saved.library[i].clone()) {
            self.library_busy = true;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let r = connect_studio(&tx).ok_or("Studio n'est pas connecté".to_string()).and_then(|m| bibliotheque::insert(&m, &p));
                let _ = tx.send(Msg::Inserted(r));
            });
        }
        if let Some(i) = delete {
            let p = self.saved.library.remove(i);
            bibliotheque::delete(&p);
            self.info(format!("Supprimé de la bibliothèque : {}", p.name));
        }
    }

    fn page_models(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Modèles 3D", "Décris un objet : l'IA le modélise avec Sculta, tu l'importes dans Studio.");
        card(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.model_request).desired_rows(3).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let busy = self.model_busy;
                if ui.add_enabled_ui(!busy, |ui| primary_button(ui, "Créer le modèle")).inner.clicked() {
                    self.model_busy = true;
                    let (cfg, req, tx) = (self.saved.ai.clone(), self.model_request.clone(), self.tx.clone());
                    self.info("Agent Modèles 3D lancé…".into());
                    std::thread::spawn(move || {
                        let _ = tx.send(Msg::Model(modeles3d::generate(&cfg, &req)));
                    });
                }
                if ui.add_enabled_ui(!busy, |ui| secondary_button(ui, "Installer Sculta")).inner.clicked() {
                    self.model_busy = true;
                    let tx = self.tx.clone();
                    self.info("Installation de Sculta…".into());
                    std::thread::spawn(move || {
                        let _ = tx.send(Msg::Sculta(modeles3d::install()));
                    });
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        ui.add_space(12.0);
        let Some(m) = &self.model else { return };
        if self.model_tex.is_none() {
            self.model_tex = load_png(ui.ctx(), &m.png);
        }
        card(ui, |ui| {
            ui.label(RichText::new(&m.name).strong());
            if let Some(tex) = &self.model_tex {
                ui.add(egui::Image::new(tex).max_width(ui.available_width().min(640.0)));
            }
            ui.label(RichText::new("Dans Studio : Fichier > Importer 3D, puis choisis le fichier .glb.").color(MUTED));
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, "Montrer le fichier").clicked() {
                    // Ouvre l'explorateur avec le .glb sélectionné, prêt à glisser dans l'importeur de Studio.
                    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", m.glb.display())).spawn();
                }
                ui.label(RichText::new(format!("aussi en .obj : {}", m.obj.display())).color(MUTED).small());
            });
            egui::CollapsingHeader::new("Voir le code Sculta").show(ui, |ui| {
                ui.label(RichText::new(&m.code).monospace().small());
            });
        });
    }

    fn page_translate(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Traduction", "L'agent traduit l'interface ouverte dans Studio et la description du jeu.");
        card(ui, |ui| {
            ui.label(RichText::new("Langues (codes Roblox)").color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut self.langs).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            ui.label(RichText::new("Description du jeu (facultatif)").color(MUTED));
            ui.add(egui::TextEdit::multiline(&mut self.description).desired_rows(3).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let busy = self.translate_busy;
                if ui.add_enabled_ui(!busy, |ui| primary_button(ui, "Traduire")).inner.clicked() {
                    self.translate_busy = true;
                    let langs = traduction::parse_langs(&self.langs);
                    let (cfg, desc, tx) = (self.saved.ai.clone(), self.description.clone(), self.tx.clone());
                    self.info("Agent Traduction lancé…".into());
                    std::thread::spawn(move || {
                        let mcp = connect_studio(&tx);
                        let _ = tx.send(Msg::Traduction(traduction::run_agent(&cfg, &langs, &desc, &mcp)));
                    });
                }
                if busy {
                    ui.spinner();
                }
            });
            ui.label(RichText::new("Les textes de StarterGui vont dans LocalizationService > RobloxIA_Traductions : Roblox les affiche dans la langue du joueur.").color(MUTED).small());
        });
        ui.add_space(12.0);
        let Some(t) = &self.translation else { return };
        card(ui, |ui| {
            match &t.ui {
                Ok(s) => ui.label(RichText::new(format!("Interface : {s}")).color(GREEN)),
                Err(e) => ui.label(RichText::new(format!("Interface : {e}")).color(RED)),
            };
            if t.description.is_empty() {
                return;
            }
            ui.add_space(8.0);
            ui.label(RichText::new("À coller dans le Creator Dashboard > Localisation").color(MUTED));
            for (lang, text) in &t.description {
                ui.horizontal_wrapped(|ui| {
                    if secondary_button(ui, "Copier").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.label(RichText::new(lang).strong());
                    ui.label(text);
                });
            }
        });
    }

    fn page_events(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Événements", "Une mise à jour saisonnière qui s'allume toute seule pendant ses dates, pour faire revenir les joueurs.");
        let today = evenements::today();
        let list = evenements::upcoming(today);
        let pick = *self.event_pick.get_or_insert(list[0].0);
        card(ui, |ui| {
            for &(i, start, end) in &list {
                let ev = &evenements::EVENTS[i];
                let when = if start <= today { "en cours".to_string() } else { format!("dans {} jours", start - today) };
                ui.horizontal_wrapped(|ui| {
                    if ui.radio(pick == i, RichText::new(ev.name).strong()).clicked() {
                        self.event_pick = Some(i);
                    }
                    ui.label(RichText::new(format!("{} au {} · {when}", evenements::fmt_day(start), evenements::fmt_day(end))).color(MUTED));
                });
            }
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Idée de base : {}. Ajoute la tienne (facultatif) :", evenements::EVENTS[pick].idea)).color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut self.event_extra).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled_ui(!self.event_busy, |ui| primary_button(ui, "Préparer l'événement")).inner.clicked() {
                    self.start_event(pick);
                }
                if self.event_busy {
                    ui.spinner();
                }
            });
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new("Comment ça marche").strong());
            ui.label(RichText::new("L'IA crée le décor et l'activité dans un dossier rangé dans ServerStorage. Le script du même nom dans ServerScriptService le met dans Workspace seulement pendant les dates (heure UTC). Pour tester hors dates, coche l'attribut « Forcer » de ce script.").color(MUTED));
            ui.hyperlink_to("Annoncer l'événement aux joueurs (Événements du Creator Hub)", "https://create.roblox.com/docs/production/promotion/events-platform");
        });
        let Some(w) = &self.event_last else { return };
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new(&w.task).strong());
            ui.label(RichText::new(&w.summary).color(if w.applied { GREEN } else { RED }));
            egui::CollapsingHeader::new("Voir le code Luau").show(ui, |ui| {
                ui.label(RichText::new(&w.code).monospace().small());
            });
        });
    }

    fn start_event(&mut self, i: usize) {
        if mcp::bat_path().is_none() {
            self.log.push((false, "Événements : active d'abord le serveur MCP de Studio.".into()));
            self.page = Page::Log;
            return;
        }
        self.event_busy = true;
        let (pi, name, context) = match self.saved.projects.get(self.saved.current) {
            Some(p) => (self.saved.current, p.name.clone(), p.context()),
            None => (usize::MAX, String::new(), String::new()),
        };
        let (cfg, extra, tx) = (self.saved.ai.clone(), self.event_extra.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let mcp = connect_studio(&tx);
            let work = evenements::prepare(cfg, i, extra, context, mcp, tx.clone());
            let _ = tx.send(Msg::Event(pi, name, work));
        });
    }

    fn page_build(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Construire", "Crée une pièce dans la place ouverte.");
        card(ui, |ui| {
            egui::Grid::new("part").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label(RichText::new("Nom").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.part_name).desired_width(fit(ui, 240.0)));
                ui.end_row();
                ui.label(RichText::new("Couleur").color(MUTED));
                ui.color_edit_button_rgb(&mut self.color);
                ui.end_row();
                ui.label(RichText::new("Taille").color(MUTED));
                vec3_edit(ui, &mut self.size);
                ui.end_row();
                ui.label(RichText::new("Position").color(MUTED));
                vec3_edit(ui, &mut self.position);
                ui.end_row();
                ui.label(RichText::new("Ancrée").color(MUTED));
                ui.checkbox(&mut self.anchored, "");
                ui.end_row();
            });
            ui.add_space(20.0);
            if primary_button(ui, "Créer la pièce dans Studio").clicked() {
                let code = undoable(&part_luau(&self.part_name, self.color, self.size, self.position, self.anchored));
                self.studio_do(format!("créer « {} »", self.part_name), move |m| m.run_luau(&code));
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("Chaque ordre s'annule avec Ctrl+Z dans Studio.").color(MUTED));
    }

    fn page_code(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Code Luau", "Exécute du code directement dans Studio.");
        card(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut self.code)
                    .code_editor()
                    .desired_rows(14)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, "Exécuter dans Studio").clicked() {
                    let code = undoable(&self.code);
                    self.studio_do("exécuter le code".into(), move |m| m.run_luau(&code));
                }
                if secondary_button(ui, "Ping").clicked() {
                    self.studio_do("ping".into(), |m| m.run_luau("return \"pong depuis « \" .. game.Name .. \" »\""));
                }
            });
        });
    }

    /// Tous les jeux sur une page : avancement, stats publiques et ce qui reste à faire.
    fn page_dashboard(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Tableau de bord", "Tous tes jeux d'un coup d'œil : avancement, visites et ce qui reste à faire.");
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, "Actualiser les stats").clicked() {
                self.refresh_all_stats();
            }
        });
        let stats: Vec<Option<&GameStats>> = self.saved.projects.iter().map(|p| p.stats.as_ref().and_then(|r| r.as_ref().ok())).collect();
        let sum = |f: fn(&GameStats) -> u64| stats.iter().flatten().map(|s| f(s)).sum::<u64>();
        let built = self.saved.projects.iter().filter(|p| p.progress() >= 1.0).count();
        ui.label(
            RichText::new(format!(
                "{} jeux · {} terminés · {} visites · {} joueurs en ce moment · {} favoris",
                self.saved.projects.len(),
                built,
                fmt_num(sum(|s| s.visits)),
                fmt_num(sum(|s| s.playing)),
                fmt_num(sum(|s| s.favorites))
            ))
            .color(BLUE),
        );
        ui.add_space(8.0);
        let mut open = None;
        // Tableau large : défile aussi de côté si la fenêtre est étroite.
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("dashboard").striped(true).spacing([18.0, 10.0]).show(ui, |ui| {
                for h in ["Jeu", "Avancement", "Visites", "En ligne", "Favoris", "Reste à faire", "Dernier travail", ""] {
                    ui.label(RichText::new(h).strong().color(MUTED));
                }
                ui.end_row();
                for (i, p) in self.saved.projects.iter().enumerate() {
                    let name = if self.saved.current == i { format!("★ {}", p.name) } else { p.name.clone() };
                    ui.label(RichText::new(name).strong());
                    // Largeur fixe : dans une grille, la place libre est presque nulle au premier affichage
                    // (la barre devenait un rond et le % passait à la ligne). Le tableau défile de côté.
                    ui.horizontal(|ui| {
                        ui.add(egui::ProgressBar::new(p.progress()).desired_width(110.0).fill(VIOLET));
                        ui.label(format!("{:.0} %", p.progress() * 100.0));
                    });
                    match stats[i] {
                        Some(s) => {
                            ui.label(fmt_num(s.visits));
                            ui.label(fmt_num(s.playing));
                            ui.label(fmt_num(s.favorites));
                        }
                        None => {
                            let why = if p.roblox_id.trim().is_empty() { "pas publié" } else { "…" };
                            for _ in 0..3 {
                                ui.label(RichText::new(why).color(MUTED));
                            }
                        }
                    }
                    let todo: Vec<&str> = STEPS.iter().zip(p.steps).filter(|(_, d)| !d).map(|(s, _)| *s).collect();
                    let todo = if todo.is_empty() { "rien, bravo !".to_string() } else { todo.join(", ") };
                    let (todo, extra) = (todo, p.retours.len() + p.balance.len());
                    ui.label(if extra > 0 { format!("{todo} (+{extra} idées des retours)") } else { todo });
                    let last = p.work.last().map(|w| format!("{} · {}", w.agent, w.date)).unwrap_or_else(|| "—".into());
                    ui.label(RichText::new(last).color(MUTED).small());
                    if ui.small_button("Ouvrir").clicked() {
                        open = Some(i);
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(i) = open {
            self.saved.current = i;
            self.page = Page::Project;
        }
    }

    /// Frise des versions du jeu actuel, avec un retour en un clic.
    fn page_history(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Historique", "Chaque version du jeu actuel, ce qui a changé, et un retour en un clic (copie gardée dans la place).");
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get(i) else {
            ui.label("Ajoute d'abord un jeu dans Mes jeux.");
            return;
        };
        let busy = self.agents_busy;
        let mut save = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.version_label).desired_width(fit(ui, 320.0)).hint_text("Nom de la version (ex. « avant la boutique »)"));
            if ui.add_enabled(!busy, egui::Button::new("Enregistrer une version")).clicked() {
                save = true;
            }
        });
        ui.label(RichText::new(format!("La place garde les {} dernières versions (dans ServerStorage). Un retour enregistre d'abord la version actuelle : il s'annule aussi.", sauvegarde::MAX)).color(MUTED).small());
        ui.add_space(8.0);
        let timeline = p.timeline();
        let mut back = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if timeline.is_empty() {
                ui.label(RichText::new("Pas encore de version : elles arrivent avec le travail des agents.").color(MUTED));
            }
            for (v, available) in &timeline {
                ui.horizontal_wrapped(|ui| {
                    theme::dot(ui, if *available { VIOLET } else { MUTED });
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&v.label).strong());
                        ui.label(RichText::new(&v.date).color(MUTED).small());
                        if !v.changes.is_empty() {
                            ui.label(RichText::new(format!("Ensuite : {}", v.changes)).small());
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !available {
                            ui.label(RichText::new("plus gardée").color(MUTED).small());
                        } else if !busy {
                            if self.confirm_version.as_deref() == Some(v.id.as_str()) {
                                if ui.small_button("Oui, revenir").clicked() {
                                    back = Some(v.id.clone());
                                }
                                if ui.small_button("Non").clicked() {
                                    self.confirm_version = None;
                                }
                            } else if ui.small_button("Revenir ici").clicked() {
                                self.confirm_version = Some(v.id.clone());
                            }
                        }
                    });
                });
                ui.separator();
            }
        });
        if save {
            let label = if self.version_label.trim().is_empty() { "Version enregistrée à la main".to_string() } else { self.version_label.trim().to_string() };
            self.version_label.clear();
            self.save_version(label, None);
        }
        if let Some(id) = back {
            self.confirm_version = None;
            self.save_version("Version avant un retour en arrière".into(), Some(id));
        }
    }

    /// Enregistre la place comme une version, puis (si `back`) la remet comme dans la version `back`.
    fn save_version(&mut self, label: String, back: Option<String>) {
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get(i) else { return };
        self.agents_busy = true;
        let (name, tx) = (p.name.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let Some(m) = connect_studio(&tx) else {
                let _ = tx.send(Msg::Restored(i, name, String::new(), Err("Studio n'est pas connecté".into())));
                return;
            };
            match sauvegarde::snapshot(&m) {
                Ok(id) => {
                    let changes = if back.is_some() { "retour à une version plus ancienne".into() } else { String::new() };
                    let _ = tx.send(Msg::Version(i, name.clone(), projects::Version { id, date: String::new(), label, changes }));
                }
                Err(e) => {
                    let _ = tx.send(Msg::Log(false, format!("Historique : version impossible à enregistrer ({e})")));
                }
            }
            match back {
                Some(id) => {
                    let r = sauvegarde::restore(&m, &id);
                    let _ = tx.send(Msg::Restored(i, name, id, r));
                }
                None => {
                    let _ = tx.send(Msg::Restored(i, name, String::new(), Ok("version enregistrée".into())));
                }
            }
        });
    }

    /// Agents Sécurité et Performance : analyse de la place ouverte dans Studio.
    fn page_check(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Sécurité et performance", "Cherche les failles anti-triche et ce qui fait ramer la place, puis corrige.");
        let (i, tx) = (self.saved.current, self.tx.clone());
        let name = self.saved.projects.get(i).map(|p| p.name.clone()).unwrap_or_default();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| {
                ui.label(RichText::new("🛡 Agent Sécurité").strong().size(16.0));
                ui.label(RichText::new("RemoteEvent non vérifiés, argent modifiable par le client, backdoors des modèles gratuits (require, loadstring).").color(MUTED));
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.security_busy, egui::Button::new("Analyser les scripts")).clicked() {
                        self.security_busy = true;
                        let tx = tx.clone();
                        std::thread::spawn(move || {
                            let r = match connect_studio(&tx) {
                                Some(m) => securite::read_scripts(&m).map(|s| {
                                    let issues = securite::audit(&s);
                                    (s, issues)
                                }),
                                None => Err("Studio n'est pas connecté".into()),
                            };
                            let _ = tx.send(Msg::Security(r));
                        });
                    }
                    if self.security_busy {
                        ui.spinner();
                    }
                });
                match &self.issues {
                    Some(Err(e)) => {
                        ui.colored_label(RED, e);
                    }
                    Some(Ok(list)) if list.is_empty() => {
                        ui.colored_label(GREEN, format!("Aucune faille trouvée dans {} scripts.", self.scripts.len()));
                    }
                    Some(Ok(list)) => {
                        for issue in list {
                            ui.horizontal_wrapped(|ui| {
                                theme::dot(ui, if issue.severe { RED } else { YELLOW });
                                ui.label(RichText::new(&issue.path).strong());
                                ui.label(&issue.text);
                            });
                        }
                        if ui.add_enabled(!self.security_busy, egui::Button::new("Corriger avec l'IA")).on_hover_text("Copie la place avant (page Historique), puis réécrit chaque script fautif.").clicked() {
                            self.security_busy = true;
                            let (cfg, scripts, issues, tx, name) = (self.saved.ai.clone(), self.scripts.clone(), list.clone(), tx.clone(), name.clone());
                            std::thread::spawn(move || {
                                let Some(m) = connect_studio(&tx) else {
                                    let _ = tx.send(Msg::SecurityFixed(vec!["✖ Studio n'est pas connecté".into()]));
                                    return;
                                };
                                let (log, backup) = securite::fix_all(&cfg, &m, &scripts, &issues);
                                let changes = format!("{} script(s) corrigé(s)", log.iter().filter(|l| l.starts_with('✔')).count());
                                let _ = tx.send(Msg::Version(i, name, projects::Version { id: backup, date: String::new(), label: "Avant l'agent Sécurité".into(), changes }));
                                let _ = tx.send(Msg::SecurityFixed(log));
                            });
                        }
                    }
                    None => {}
                }
                for l in &self.security_log {
                    ui.label(RichText::new(l).small());
                }
            });
            ui.add_space(10.0);
            card(ui, |ui| {
                ui.label(RichText::new("⚡ Agent Performance").strong().size(16.0));
                ui.label(RichText::new("Compte pièces, scripts, lumières et effets, mesure la mémoire de Studio, et allège la map.").color(MUTED));
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.perf_busy, egui::Button::new("Mesurer")).clicked() {
                        self.perf_busy = true;
                        let tx = tx.clone();
                        std::thread::spawn(move || {
                            let r = match connect_studio(&tx) {
                                Some(m) => performance::measure(&m),
                                None => Err("Studio n'est pas connecté".into()),
                            };
                            let _ = tx.send(Msg::Perf(r));
                        });
                    }
                    if ui.add_enabled(!self.perf_busy, egui::Button::new("Alléger la map")).on_hover_text("Streaming, ombres des petites pièces, maillages en détail automatique, décor ancré. Annulable dans Historique.").clicked() {
                        self.perf_busy = true;
                        let (tx, name) = (tx.clone(), name.clone());
                        std::thread::spawn(move || {
                            let r = match connect_studio(&tx) {
                                Some(m) => performance::optimize(&m).inspect(|(out, backup)| {
                                    let v = projects::Version { id: backup.clone(), date: String::new(), label: "Avant l'agent Performance".into(), changes: out.clone() };
                                    let _ = tx.send(Msg::Version(i, name, v));
                                    let _ = tx.send(Msg::Log(true, format!("Agent Performance : {out}")));
                                }).and_then(|_| performance::measure(&m)),
                                None => Err("Studio n'est pas connecté".into()),
                            };
                            let _ = tx.send(Msg::Perf(r));
                        });
                    }
                    if self.perf_busy {
                        ui.spinner();
                    }
                });
                match &self.perf {
                    Some(Err(e)) => {
                        ui.colored_label(RED, e);
                    }
                    Some(Ok(m)) => {
                        ui.label(RichText::new(format!(
                            "{} objets · {} pièces ({} non ancrées, {} maillages, {} unions) · {} scripts · {} lumières · {} effets · streaming {} · {} Mo",
                            fmt_num(m.instances), fmt_num(m.parts), m.unanchored, m.meshes, m.unions, m.scripts, m.lights, m.effects,
                            if m.streaming { "oui" } else { "non" }, m.memory
                        )).color(BLUE));
                        if !m.heavy.is_empty() {
                            let h: Vec<String> = m.heavy.iter().map(|h| format!("{} ({})", h.name, fmt_num(h.count))).collect();
                            ui.label(RichText::new(format!("Plus lourds : {}", h.join(", "))).small());
                        }
                        for a in performance::advice(m) {
                            ui.label(format!("• {a}"));
                        }
                    }
                    None => {}
                }
            });
        });
    }

    fn page_log(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Journal", "Tout ce qui s'est passé entre l'appli, l'IA et Studio.");
        card(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for (ok, line) in &self.log {
                    let c = if *ok { TEXT } else { RED };
                    ui.label(RichText::new(line).color(c).monospace());
                }
            });
        });
    }
}

/// Entoure le code d'un enregistrement d'historique pour que Ctrl+Z l'annule dans Studio.
fn undoable(code: &str) -> String {
    format!(
        "local CHS = game:GetService(\"ChangeHistoryService\")\nlocal _, rec = pcall(CHS.TryBeginRecording, CHS, \"Roblox IA\")\nlocal ok, res = pcall(function()\n{code}\nend)\nif rec then\n\tCHS:FinishRecording(rec, if ok then Enum.FinishRecordingOperation.Commit else Enum.FinishRecordingOperation.Cancel)\nend\nif not ok then\n\terror(res, 0)\nend\nreturn if res ~= nil then tostring(res) else \"code exécuté\""
    )
}

/// Luau qui crée une pièce dans Workspace (page Construire).
fn part_luau(name: &str, color: [f32; 3], size: [f32; 3], pos: [f32; 3], anchored: bool) -> String {
    // {:?} donne une chaîne entre guillemets avec ses caractères échappés, lisible par Luau.
    format!(
        "local part = Instance.new(\"Part\")\npart.Name = {name:?}\npart.Size = Vector3.new({}, {}, {})\npart.Position = Vector3.new({}, {}, {})\npart.Anchored = {anchored}\npart.Color = Color3.new({}, {}, {})\npart.Parent = workspace\nreturn \"pièce « \" .. part.Name .. \" » créée dans Workspace\"",
        size[0], size[1], size[2], pos[0], pos[1], pos[2], color[0], color[1], color[2]
    )
}

/// Le serveur MCP officiel de Studio ; None (et une ligne au journal) s'il est injoignable.
fn connect_studio(tx: &Sender<Msg>) -> Option<mcp::Mcp> {
    mcp::Mcp::connect_official()
        .inspect_err(|e| {
            let _ = tx.send(Msg::Log(false, format!("Studio injoignable : {e}")));
        })
        .ok()
}

/// Voyant de connexion : toutes les 10 s, relit la place ouverte par le MCP de Studio.
/// Garde la même connexion tant qu'elle marche, pour ne pas relancer mcp.bat à chaque fois.
fn watch_studio(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let mut conn: Option<mcp::Mcp> = None;
        loop {
            if conn.is_none() {
                conn = mcp::Mcp::connect_official()
                    .inspect_err(|e| {
                        let _ = tx.send(Msg::Place(Err(e.clone())));
                    })
                    .ok();
            }
            if let Some(m) = &conn {
                let r = m.run_luau(mcp::PLACE_LUAU).and_then(|t| {
                    let json = ai::json_part(&t, '{', '}').unwrap_or(&t);
                    serde_json::from_str(json).map_err(|e| format!("réponse de Studio illisible : {e}"))
                });
                if r.is_err() {
                    conn = None;
                }
                if tx.send(Msg::Place(r)).is_err() {
                    return; // l'appli est fermée
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
    });
}

/// Stats avancées : chiffres clés + courbe des joueurs par jour.
fn analytics_view(ui: &mut egui::Ui, i: usize, series: &[roblox::Series]) {
    let avg = |s: &roblox::Series| if s.is_empty() { None } else { Some(s.iter().map(|p| p.1).sum::<f64>() / s.len() as f64) };
    // La rétention peut arriver en fraction (0,25) ou en pourcentage (25).
    let pct = |v: f64| if v <= 1.0 { v * 100.0 } else { v };
    let get = |k: usize| series.get(k).cloned().unwrap_or_default();
    let (dau, d1, d7, rev, minutes) = (get(0), get(1), get(2), get(3), get(4));
    ui.horizontal_wrapped(|ui| {
        let tiles = [
            ("Joueurs hier", dau.last().map(|p| fmt_num(p.1 as u64)).unwrap_or("—".into())),
            ("Moyenne / jour", avg(&dau).map(|v| fmt_num(v as u64)).unwrap_or("—".into())),
            ("Reviennent J+1", avg(&d1).map(|v| format!("{:.0} %", pct(v))).unwrap_or("—".into())),
            ("Reviennent J+7", avg(&d7).map(|v| format!("{:.0} %", pct(v))).unwrap_or("—".into())),
            ("Minutes / partie", avg(&minutes).map(|v| format!("{v:.1}")).unwrap_or("—".into())),
            ("Robux (30 j)", if rev.is_empty() { "—".into() } else { fmt_num(rev.iter().map(|p| p.1).sum::<f64>() as u64) }),
        ];
        for (label, value) in tiles {
            egui::Frame::none().fill(Color32::from_rgb(30, 27, 52)).rounding(10.0).inner_margin(10.0).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(label).color(MUTED).small());
                    ui.label(RichText::new(value).strong().color(VIOLET));
                });
            });
        }
    });
    if dau.len() > 1 {
        let points: egui_plot::PlotPoints = dau.iter().enumerate().map(|(x, p)| [x as f64, p.1]).collect();
        egui_plot::Plot::new(("dau", i))
            .height(140.0)
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .show_axes([false, true])
            .show(ui, |plot| plot.line(egui_plot::Line::new(points).color(BLUE).name("Joueurs par jour")));
    }
}

/// Miniature arrondie (ou case vide si Roblox n'en donne pas).
fn thumb(ui: &mut egui::Ui, url: Option<&str>) {
    let size = egui::vec2(56.0, 56.0);
    match url {
        Some(u) => {
            ui.add(egui::Image::new(u).fit_to_exact_size(size).rounding(8.0));
        }
        None => {
            let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(r, 8.0, Color32::from_rgb(34, 31, 58));
        }
    }
}

fn stats_row(ui: &mut egui::Ui, s: &GameStats) {
    ui.horizontal_wrapped(|ui| {
        thumb(ui, s.icon.as_deref());
        let likes = s.like_percent().map(|p| format!("{p} %")).unwrap_or_else(|| "—".into());
        for (label, value) in [
            ("Visites", fmt_num(s.visits)),
            ("Joueurs en ligne", fmt_num(s.playing)),
            ("Favoris", fmt_num(s.favorites)),
            ("J'aime", likes),
            ("Mis à jour", s.updated.clone()),
        ] {
            egui::Frame::none().fill(Color32::from_rgb(30, 27, 52)).rounding(10.0).inner_margin(10.0).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(label).color(MUTED).small());
                    ui.label(RichText::new(value).strong().color(BLUE));
                });
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("« {} » · créé le {}", s.name, s.created)).color(MUTED).small());
        ui.hyperlink_to("Ouvrir sur Roblox", format!("https://www.roblox.com/games/{}", s.place_id));
    });
}

/// Barre d'avancement en dégradé violet → bleu.
fn progress_bar(ui: &mut egui::Ui, fraction: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 5.0, Color32::from_rgb(34, 31, 58));
    if fraction > 0.0 {
        let mut done = rect;
        done.set_width(rect.width() * fraction);
        gradient_rect(ui.painter(), done, VIOLET, BLUE);
    }
    ui.label(RichText::new(format!("{:.0} % terminé", fraction * 100.0)).color(MUTED).small());
}

/// Jauge du quota d'une IA : barre si le service donne son plafond, sinon le nombre d'appels du jour.
fn quota_gauge(ui: &mut egui::Ui, url: &str) {
    let q = quota::get(url);
    let wait = q.wait_secs();
    if let Some(f) = q.fraction() {
        let color = if f < 0.1 { RED } else if f < 0.3 { YELLOW } else { GREEN };
        let text = format!("{} / {}", q.remaining.unwrap_or(0), q.limit.unwrap_or(0));
        ui.add(egui::ProgressBar::new(f).desired_width(fit(ui, 120.0)).fill(color).text(text))
            .on_hover_text("Requêtes restantes aujourd'hui (ou jetons, s'ils sont plus bas)");
    } else {
        ui.label(RichText::new(format!("{} appel(s) aujourd'hui", q.used_today)).color(MUTED).small());
    }
    if wait > 0 {
        let t = if wait >= 3600 { format!("{} h", wait / 3600) } else if wait >= 60 { format!("{} min", wait / 60) } else { format!("{wait} s") };
        ui.label(RichText::new(format!("en pause {t}, bascule")).color(YELLOW).small());
        // Le décompte doit bouger même sans autre événement.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }
}

/// Largeur voulue d'un champ, sans dépasser la place disponible (fenêtre étroite).
fn fit(ui: &egui::Ui, want: f32) -> f32 {
    want.min(ui.available_width() - 8.0).max(60.0)
}

fn first_is_pollinations(cfg: &ai::AiConfig) -> bool {
    ai::candidates(cfg).first().is_some_and(|c| c.url.contains("pollinations"))
}

pub fn short_host(url: &str) -> &str {
    url.split("//").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

/// %LOCALAPPDATA%\Roblox\Plugins sous Windows.
fn plugins_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| std::path::PathBuf::from(p).join("Roblox").join("Plugins"))
}

fn vec3_edit(ui: &mut egui::Ui, v: &mut [f32; 3]) {
    ui.horizontal_wrapped(|ui| {
        for (axis, val) in ["X", "Y", "Z"].iter().zip(v.iter_mut()) {
            ui.label(RichText::new(*axis).color(BLUE).strong());
            ui.add(egui::DragValue::new(val).speed(0.5).min_decimals(1));
            ui.add_space(8.0);
        }
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Rafraîchit l'écran régulièrement pour voir les réponses de Studio et des agents.
        ctx.request_repaint_after(std::time::Duration::from_millis(300));

        while let Ok(m) = self.rx.try_recv() {
            self.handle(m);
        }

        // Fenêtre étroite : menu plus étroit pour laisser la place à la page.
        let narrow = ctx.screen_rect().width() < 1000.0;
        egui::SidePanel::left("nav")
            .exact_width(if narrow { 180.0 } else { 220.0 })
            .resizable(false)
            .frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(14.0, 0.0)))
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::symmetric(if narrow { 16.0 } else { 32.0 }, 0.0)))
            .show(ctx, |ui| {
                // Liseré dégradé violet → bleu en haut de la fenêtre.
                let top = ui.max_rect();
                let bar = egui::Rect::from_min_size(egui::pos2(top.left() - 32.0, top.top()), egui::vec2(top.width() + 64.0, 3.0));
                gradient_rect(ui.painter(), bar, VIOLET, BLUE);
                ui.add_space(24.0);
                if !self.stats_loaded && matches!(self.page, Page::Games | Page::Dashboard) {
                    self.stats_loaded = true;
                    self.refresh_all_stats();
                }
                self.update_banner(ui);
                // Pages sans défilement à elles : on les fait défiler si la fenêtre est trop basse.
                let scroll = |ui: &mut egui::Ui, f: &mut dyn FnMut(&mut egui::Ui)| {
                    egui::ScrollArea::vertical().id_salt("page").auto_shrink([false, false]).show(ui, |ui| f(ui));
                };
                match self.page {
                    Page::Project => self.page_project(ui),
                    Page::Agents => scroll(ui, &mut |ui| self.page_agents(ui)),
                    Page::Models => scroll(ui, &mut |ui| self.page_models(ui)),
                    Page::Translate => scroll(ui, &mut |ui| self.page_translate(ui)),
                    Page::Events => scroll(ui, &mut |ui| self.page_events(ui)),
                    Page::Build => scroll(ui, &mut |ui| self.page_build(ui)),
                    Page::Code => scroll(ui, &mut |ui| self.page_code(ui)),
                    Page::Catalog => self.page_catalog(ui),
                    Page::Games => self.page_games(ui),
                    Page::Dashboard => self.page_dashboard(ui),
                    Page::History => self.page_history(ui),
                    Page::Check => self.page_check(ui),
                    Page::Publish => self.page_publish(ui),
                    Page::Library => scroll(ui, &mut |ui| self.page_library(ui)),
                    Page::Settings => self.page_settings(ui),
                    Page::Log => self.page_log(ui),
                }
            });

        if self.quit {
            self.save_if_changed();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Sauvegarde ce qui a changé, au plus toutes les 2 s (pas à chaque image ni à chaque touche).
        if self.save_check.elapsed() >= std::time::Duration::from_secs(2) {
            self.save_check = std::time::Instant::now();
            self.save_if_changed();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_if_changed();
    }
}

impl App {
    fn save_if_changed(&mut self) {
        let json = self.saved.to_json();
        if json != self.last_saved {
            Saved::save_json(&json);
            self.last_saved = json;
        }
    }
}

/// Charge l'aperçu PNG rendu par Sculta en texture egui.
fn load_png(ctx: &egui::Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("apercu-modele", color, Default::default()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn part_luau_is_valid() {
        let code = super::part_luau("Pièce \"test\"", [1.0, 0.5, 0.0], [4.0, 1.0, 4.0], [0.0, 5.0, 0.0], true);
        assert_eq!(crate::ai::check_syntax(&code), Ok(()));
        assert!(code.contains("part.Anchored = true"));
        assert_eq!(crate::ai::check_syntax(&super::undoable(&code)), Ok(()));
        assert_eq!(crate::ai::check_syntax(&super::undoable("print(1)")), Ok(()));
    }
}
