// Cache la console noire sous Windows en mode release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod bridge;
mod docs;
mod mcp;
mod projects;
mod roblox;
mod theme;

use bridge::Bridge;
use eframe::egui::{self, Color32, RichText};
use projects::{Project, Saved, STEPS};
use roblox::{fmt_num, Asset, GameStats};
use serde_json::json;
use std::sync::mpsc::{channel, Receiver, Sender};
use theme::*;

/// Le plugin Studio est intégré dans l'exe : un clic l'installe.
const PLUGIN_SOURCE: &str = include_str!("../plugin/RobloxIA.server.lua");
const PLUGIN_FILE: &str = "RobloxIA.lua";

const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const YELLOW: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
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
    Stats(usize, Result<GameStats, String>),
    Imported(Result<Vec<(String, u64)>, String>),
}

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Agents,
    Build,
    Code,
    Catalog,
    Games,
    Settings,
    Log,
}

struct App {
    bridge: Bridge,
    server_error: Option<String>,
    page: Page,
    log: Vec<(bool, String)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    saved: Saved,
    last_saved: String,
    // Agents
    request: String,
    agents_busy: bool,
    agent_state: [String; 4],
    agent_code: [String; 4],
    // Catalogue
    query: String,
    category: usize,
    catalog: Option<Result<Vec<Asset>, String>>,
    catalog_busy: bool,
    // Jeux
    new_project: String,
    /// Compte d'objets de la place ouverte, renvoyé par l'ordre « stats » du plugin.
    place: Option<serde_json::Value>,
    place_order: u64,
    was_connected: bool,
    // Construire / code
    part_name: String,
    color: [f32; 3],
    size: [f32; 3],
    position: [f32; 3],
    anchored: bool,
    code: String,
}

impl App {
    fn new() -> Self {
        let bridge = Bridge::default();
        let server_error = bridge.start_server().err();
        let mut log = vec![];
        if server_error.is_none() {
            log.push((true, format!("Serveur local prêt sur 127.0.0.1:{}", bridge::PORT)));
        }
        let (tx, rx) = channel();
        let saved = Saved::load();
        let last_saved = saved.to_json();
        let mut app = Self {
            bridge,
            server_error,
            page: Page::Agents,
            log,
            tx,
            rx,
            saved,
            last_saved,
            request: "Un obby sur une île tropicale avec 10 niveaux, un chrono et un classement des meilleurs temps.".into(),
            agents_busy: false,
            agent_state: Default::default(),
            agent_code: Default::default(),
            query: String::new(),
            category: 0,
            catalog: None,
            catalog_busy: false,
            new_project: String::new(),
            place: None,
            place_order: 0,
            was_connected: false,
            part_name: "PartIA".into(),
            color: [0.55, 0.36, 0.96],
            size: [8.0, 1.0, 8.0],
            position: [0.0, 5.0, 0.0],
            anchored: true,
            code: "print(\"Bonjour depuis Roblox IA !\")".into(),
        };
        app.refresh_all_stats();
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
                if let Some(p) = self.current_project() {
                    p.steps[step] = true;
                }
            }
            Msg::PipelineEnd => self.agents_busy = false,
            Msg::Catalog(r) => {
                self.catalog = Some(r);
                self.catalog_busy = false;
            }
            Msg::Stats(i, r) => {
                if let Some(p) = self.saved.projects.get_mut(i) {
                    p.stats = Some(r);
                }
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

    fn install_plugin(&mut self) {
        let Some(dir) = plugins_dir() else {
            self.log.push((false, "Dossier des plugins Roblox introuvable (LOCALAPPDATA absent).".into()));
            return;
        };
        let path = dir.join(PLUGIN_FILE);
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, PLUGIN_SOURCE)) {
            Ok(_) => self.info(format!("Plugin installé : {}. Redémarre Studio s'il était ouvert.", path.display())),
            Err(e) => self.log.push((false, format!("Échec de l'installation du plugin : {e}"))),
        }
    }

    fn start_agents(&mut self) {
        if self.bridge.studio_connected().is_none() && mcp::bat_path().is_none() {
            self.log.push((false, "Agents : connecte d'abord Studio (serveur MCP activé, ou plugin installé + place ouverte).".into()));
            self.page = Page::Log;
            return;
        }
        self.agents_busy = true;
        self.agent_state = Default::default();
        self.agent_code = Default::default();
        let (cfg, req, bridge, tx) = (self.saved.ai.clone(), self.request.clone(), self.bridge.clone(), self.tx.clone());
        std::thread::spawn(move || {
            // Le serveur MCP officiel de Studio d'abord ; le plugin maison sinon.
            let mcp = match mcp::bat_path().map(|_| mcp::Mcp::connect_official()) {
                Some(Ok(m)) => {
                    let _ = tx.send(Msg::Log(true, format!("Mode MCP officiel de Studio{}", if m.can_playtest() { " (avec test du jeu)" } else { "" })));
                    Some(m)
                }
                Some(Err(e)) => {
                    let _ = tx.send(Msg::Log(false, format!("MCP de Studio indisponible ({e}) : plugin maison utilisé")));
                    None
                }
                None => None,
            };
            ai::run_pipeline(cfg, req, bridge, mcp, tx)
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
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Stats(i, roblox::game_stats(id)));
        });
    }

    fn ask_place_stats(&mut self) {
        self.place_order = self.bridge.send("stats", json!({}));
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
        self.place = Some(v);
    }

    fn refresh_all_stats(&mut self) {
        for i in 0..self.saved.projects.len() {
            self.refresh_stats(i);
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Roblox").size(22.0).strong().color(VIOLET));
            ui.label(RichText::new("IA").size(22.0).strong().color(BLUE));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Studio, piloté par l'IA").color(MUTED));
        });
        ui.add_space(20.0);

        for (page, icon, label) in [
            (Page::Agents, "🤖", "Agents IA"),
            (Page::Catalog, "🛒", "Catalogue"),
            (Page::Games, "📊", "Mes jeux"),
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

        // Pousse la carte d'état en bas du menu.
        ui.add_space((ui.available_height() - 140.0).max(0.0));
        let (dot, title, detail) = match (&self.server_error, self.bridge.studio_connected()) {
            (Some(err), _) => (RED, "Serveur bloqué".to_string(), err.clone()),
            (None, Some(place)) => (GREEN, "Studio connecté".to_string(), place),
            (None, None) => (YELLOW, "En attente de Studio".to_string(), "Ouvre une place dans Studio".to_string()),
        };
        card(ui, |ui| {
            ui.horizontal(|ui| {
                theme::dot(ui, dot);
                ui.label(RichText::new(title).strong());
            });
            ui.label(RichText::new(detail).color(MUTED).small());
            let mode = if mcp::bat_path().is_some() { "Mode : MCP officiel de Studio" } else { "Mode : plugin maison" };
            ui.label(RichText::new(mode).color(BLUE).small());
            ui.add_space(8.0);
            if ui.add(egui::Button::new("Installer le plugin").wrap_mode(egui::TextWrapMode::Extend).min_size(egui::vec2(ui.available_width(), 30.0))).clicked() {
                self.install_plugin();
            }
        });
    }

    fn page_agents(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Agents IA", "Décris ton jeu : le chef découpe le travail, chaque agent construit sa partie dans Studio.");
        card(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.request).desired_rows(4).desired_width(f32::INFINITY).hint_text("Ex. : un simulateur de pizzeria avec une boutique…"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Projet").color(MUTED));
                let names: Vec<String> = self.saved.projects.iter().map(|p| p.name.clone()).collect();
                let current = names.get(self.saved.current).cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("projet").selected_text(current).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.saved.current, i, n);
                    }
                });
                ui.add_space(12.0);
                if self.agents_busy {
                    ui.spinner();
                    ui.label(RichText::new("Les agents travaillent…").color(MUTED));
                } else if primary_button(ui, "Lancer les agents").clicked() {
                    self.start_agents();
                }
            });
            ui.label(RichText::new(format!("IA : {} ({}). À changer dans Réglages.", self.saved.ai.model, short_host(&self.saved.ai.url))).color(MUTED).small());
            if self.saved.ai.url.contains("pollinations") {
                ui.label(RichText::new("L'IA gratuite sans clé ne répond qu'une fois toutes les 45 s : compte ~4 min. Une clé Groq ou Gemini gratuite va bien plus vite.").color(MUTED).small());
            }
        });
        ui.add_space(12.0);

        let names = ["Chef de projet", ai::AGENTS[0].name, ai::AGENTS[1].name, ai::AGENTS[2].name];
        let roles = ["Découpe la demande", "Décor et terrain", "Interface joueur", "Logique du jeu"];
        ui.columns(4, |cols| {
            for (i, ui) in cols.iter_mut().enumerate() {
                let state = &self.agent_state[i];
                let color = match state.as_str() {
                    "" | "Rien à faire" => MUTED,
                    "Terminé" | "Plan prêt" => GREEN,
                    "Échec" | "Studio absent" => RED,
                    _ => YELLOW,
                };
                card(ui, |ui| {
                    ui.horizontal(|ui| {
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
        ui.label(RichText::new("Si Studio renvoie une erreur, l'agent corrige son code une fois. Tout s'annule avec Ctrl+Z dans Studio.").color(MUTED).small());
    }

    fn page_catalog(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Catalogue", "Cherche dans le Creator Store et insère en un clic dans Studio.");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.query).desired_width(320.0).hint_text("arbre, voiture, épée…"));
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
                            ui.horizontal(|ui| {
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
            let n = self.bridge.send("insert_asset", json!({ "id": id }));
            self.info(format!("Ordre #{n} envoyé : insérer « {name} » ({id})"));
        }
    }

    fn page_games(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Mes jeux", "Avancement de chaque jeu, et stats Roblox une fois publié.");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_project).desired_width(260.0).hint_text("Nom du nouveau jeu"));
            if secondary_button(ui, "Ajouter").clicked() && !self.new_project.trim().is_empty() {
                self.saved.projects.push(Project::new(self.new_project.trim()));
                self.new_project.clear();
            }
            if secondary_button(ui, "Actualiser les stats").clicked() {
                self.refresh_all_stats();
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Ton ID utilisateur Roblox").color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut self.saved.roblox_user_id).desired_width(140.0).hint_text("dans l'URL de ton profil"));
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
        if let Some(v) = &self.place {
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
        ui.add_space(8.0);

        let mut delete = None;
        let mut refresh = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, p) in self.saved.projects.iter_mut().enumerate() {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(240.0).font(egui::TextStyle::Heading));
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
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("ID Roblox").color(MUTED));
                        ui.add(egui::TextEdit::singleline(&mut p.roblox_id).desired_width(160.0).hint_text("ID de place"));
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
                        Some(Ok(s)) => stats_row(ui, s),
                    }
                    ui.add(egui::TextEdit::singleline(&mut p.notes).desired_width(f32::INFINITY).hint_text("Notes : prochaine chose à faire…"));
                });
                ui.add_space(8.0);
            }
        });
        if let Some(i) = refresh {
            self.refresh_stats(i);
        }
        if let Some(i) = delete {
            self.saved.projects.remove(i);
            // Les stats en vol visent des index décalés : on les relance.
            if self.saved.current >= self.saved.projects.len() {
                self.saved.current = 0;
            }
            self.refresh_all_stats();
        }
    }

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Réglages", "L'IA utilisée par les agents. Toutes ces options sont gratuites.");
        card(ui, |ui| {
            ui.label(RichText::new("Choix rapide").color(MUTED));
            ui.horizontal_wrapped(|ui| {
                for p in &ai::PRESETS {
                    if secondary_button(ui, p.name).on_hover_text(p.help).clicked() {
                        let key = std::mem::take(&mut self.saved.ai.key);
                        self.saved.ai = p.config();
                        // Garde la clé si on reste sur un service qui en demande une.
                        if p.name != "Pollinations" && p.name != "Ollama" {
                            self.saved.ai.key = key;
                        }
                    }
                }
            });
            for p in &ai::PRESETS {
                ui.label(RichText::new(format!("{} : {}", p.name, p.help)).color(MUTED).small());
            }
            ui.add_space(8.0);
            egui::Grid::new("ai").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label(RichText::new("Adresse").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.saved.ai.url).desired_width(520.0));
                ui.end_row();
                ui.label(RichText::new("Modèle").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.saved.ai.model).desired_width(260.0));
                ui.end_row();
                ui.label(RichText::new("Clé API").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.saved.ai.key).password(true).desired_width(360.0).hint_text("vide si pas besoin"));
                ui.end_row();
            });
            ui.add_space(8.0);
            if primary_button(ui, "Tester l'IA").clicked() {
                let (cfg, tx) = (self.saved.ai.clone(), self.tx.clone());
                self.info("Test de l'IA en cours…".into());
                std::thread::spawn(move || {
                    let r = ai::chat(&cfg, &[json!({"role": "user", "content": "Réponds juste : OK, je suis prêt."})]);
                    let _ = tx.send(match r {
                        Ok(t) => Msg::Log(true, format!("IA OK : {}", t.trim())),
                        Err(e) => Msg::Log(false, format!("IA en erreur : {e}")),
                    });
                });
                self.page = Page::Log;
            }
            ui.label(RichText::new("La clé reste sur ce PC (%APPDATA%\\RobloxIA\\donnees.json).").color(MUTED).small());
        });
    }

    fn page_build(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Construire", "Crée une pièce dans la place ouverte.");
        card(ui, |ui| {
            egui::Grid::new("part").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label(RichText::new("Nom").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.part_name).desired_width(240.0));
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
                let id = self.bridge.send(
                    "create_part",
                    json!({
                        "name": self.part_name,
                        "color": self.color,
                        "size": self.size,
                        "position": self.position,
                        "anchored": self.anchored,
                    }),
                );
                self.info(format!("Ordre #{id} envoyé : créer « {} »", self.part_name));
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
            ui.horizontal(|ui| {
                if primary_button(ui, "Exécuter dans Studio").clicked() {
                    let id = self.bridge.send("run_code", json!({ "code": self.code }));
                    self.info(format!("Ordre #{id} envoyé : exécuter le code"));
                }
                if secondary_button(ui, "Ping").clicked() {
                    let id = self.bridge.send("ping", json!({}));
                    self.info(format!("Ordre #{id} envoyé : ping"));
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
    ui.horizontal(|ui| {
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

fn short_host(url: &str) -> &str {
    url.split("//").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

/// %LOCALAPPDATA%\Roblox\Plugins sous Windows.
fn plugins_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| std::path::PathBuf::from(p).join("Roblox").join("Plugins"))
}

fn vec3_edit(ui: &mut egui::Ui, v: &mut [f32; 3]) {
    ui.horizontal(|ui| {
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

        let connected = self.bridge.studio_connected().is_some();
        if connected && !self.was_connected {
            self.ask_place_stats();
        }
        self.was_connected = connected;

        let mut changed = false;
        for r in self.bridge.take_results() {
            if r.id == self.place_order {
                match serde_json::from_str(&r.message) {
                    Ok(v) if r.ok => self.apply_place(v),
                    _ => self.log.push((false, format!("Stats de la place : {}", r.message))),
                }
                continue;
            }
            changed |= r.ok;
            let status = if r.ok { "OK" } else { "ERREUR" };
            self.log.push((r.ok, format!("Ordre #{} : {status} {}", r.id, r.message)));
        }
        while let Ok(m) = self.rx.try_recv() {
            // Un agent a fini une étape : on recompte la place.
            changed |= matches!(m, Msg::StepDone(_) | Msg::PipelineEnd);
            self.handle(m);
        }
        if changed && connected {
            self.ask_place_stats();
        }

        egui::SidePanel::left("nav")
            .exact_width(220.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(14.0, 0.0)))
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::symmetric(32.0, 0.0)))
            .show(ctx, |ui| {
                // Liseré dégradé violet → bleu en haut de la fenêtre.
                let top = ui.max_rect();
                let bar = egui::Rect::from_min_size(egui::pos2(top.left() - 32.0, top.top()), egui::vec2(top.width() + 64.0, 3.0));
                gradient_rect(ui.painter(), bar, VIOLET, BLUE);
                ui.add_space(24.0);
                match self.page {
                    Page::Agents => self.page_agents(ui),
                    Page::Build => self.page_build(ui),
                    Page::Code => self.page_code(ui),
                    Page::Catalog => self.page_catalog(ui),
                    Page::Games => self.page_games(ui),
                    Page::Settings => self.page_settings(ui),
                    Page::Log => self.page_log(ui),
                }
            });

        // Sauvegarde dès qu'un projet ou un réglage change.
        let json = self.saved.to_json();
        if json != self.last_saved {
            Saved::save_json(&json);
            self.last_saved = json;
        }
    }
}
