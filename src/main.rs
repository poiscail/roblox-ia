// Cache la console noire sous Windows en mode release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod ai;
mod bridge;
mod modeles3d;
mod roblox;
mod theme;

use bridge::Bridge;
use eframe::egui::{self, Color32, RichText};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, Sender};
use theme::*;

/// Le plugin Studio est intégré dans l'exe : un clic l'installe.
const PLUGIN_SOURCE: &str = include_str!("../plugin/RobloxIA.server.lua");
const PLUGIN_FILE: &str = "RobloxIA.lua";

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
            Ok(Box::new(App::new()))
        }),
    )
}

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Agents,
    Models,
    Catalog,
    Stats,
    Settings,
    Build,
    Code,
    Log,
}

/// Résultats des tâches lentes (IA, web) lancées dans des threads.
enum Msg {
    Proposals(Result<Vec<Result<agents::Proposal, String>>, String>),
    Assets(Result<Vec<roblox::Asset>, String>),
    Games(Result<Vec<roblox::GameStats>, String>),
    Model(Result<modeles3d::Model, String>),
    Sculta(Result<String, String>),
}

struct App {
    bridge: Bridge,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    cfg: ai::AiConfig,
    busy: bool,
    was_connected: bool,
    stats_id: u64,
    place: Option<Value>,
    request: String,
    proposals: Vec<agents::Proposal>,
    model_request: String,
    model: Option<modeles3d::Model>,
    model_tex: Option<egui::TextureHandle>,
    keyword: String,
    assets: Vec<roblox::Asset>,
    games: Vec<roblox::GameStats>,
    server_error: Option<String>,
    page: Page,
    log: Vec<(bool, String)>,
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
        Self {
            bridge,
            tx,
            rx,
            cfg: ai::AiConfig::load(),
            busy: false,
            was_connected: false,
            stats_id: 0,
            place: None,
            request: "Une petite île tropicale avec un ponton, un menu d'accueil avec un bouton Jouer, et des pièces à ramasser qui donnent des points.".into(),
            proposals: vec![],
            model_request: "Un coffre au trésor en bois avec des renforts dorés.".into(),
            model: None,
            model_tex: None,
            keyword: String::new(),
            assets: vec![],
            games: vec![],
            server_error,
            page: Page::Agents,
            log,
            part_name: "PartIA".into(),
            color: [0.55, 0.36, 0.96],
            size: [8.0, 1.0, 8.0],
            position: [0.0, 5.0, 0.0],
            anchored: true,
            code: "print(\"Bonjour depuis Roblox IA !\")".into(),
        }
    }

    fn info(&mut self, msg: String) {
        self.log.push((true, msg));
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
            (Page::Agents, "★", "Agents IA"),
            (Page::Models, "◆", "Modèles 3D"),
            (Page::Catalog, "⊞", "Catalogue"),
            (Page::Stats, "▲", "Stats"),
            (Page::Build, "⬛", "Construire"),
            (Page::Code, "⌨", "Code Luau"),
            (Page::Log, "☰", "Journal"),
            (Page::Settings, "⚙", "Réglages"),
        ] {
            if nav_button(ui, self.page == page, icon, label).clicked() {
                self.page = page;
            }
            ui.add_space(6.0);
        }

        {
            // Pousse la carte d'état en bas du menu.
            ui.add_space((ui.available_height() - 140.0).max(0.0));
            let (dot, title, detail) = match (&self.server_error, self.bridge.studio_connected()) {
                (Some(err), _) => (Color32::from_rgb(239, 68, 68), "Serveur bloqué".to_string(), err.clone()),
                (None, Some(place)) => (Color32::from_rgb(52, 211, 153), "Studio connecté".to_string(), place),
                (None, None) => (Color32::from_rgb(251, 191, 36), "En attente de Studio".to_string(), "Ouvre une place dans Studio".to_string()),
            };
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::dot(ui, dot);
                    ui.label(RichText::new(title).strong());
                });
                ui.label(RichText::new(detail).color(MUTED).small());
                ui.add_space(8.0);
                if ui.add(egui::Button::new("Installer le plugin").wrap_mode(egui::TextWrapMode::Extend).min_size(egui::vec2(ui.available_width(), 30.0))).clicked() {
                    self.install_plugin();
                }
            });
        }
    }

    /// Lance une tâche lente dans un thread ; son résultat revient par le canal.
    fn spawn(&mut self, f: impl FnOnce() -> Msg + Send + 'static) {
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }

    fn ask_stats(&mut self) {
        self.stats_id = self.bridge.send("stats", json!({}));
    }

    fn place_summary(&self) -> String {
        self.place.as_ref().map(|p| p.to_string()).unwrap_or_else(|| "inconnue (place vide ou Studio non connecté)".into())
    }

    fn apply(&mut self, p: &agents::Proposal) {
        let id = self.bridge.send("run_code", json!({ "code": p.luau }));
        self.info(format!("Ordre #{id} envoyé : agent {} applique « {} »", p.agent, p.summary));
    }

    fn page_agents(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Agents IA", "Décris ton jeu : le chef répartit le travail entre Map, UI et Scripts.");
        card(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.request).desired_rows(4).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = !self.busy && !(self.cfg.gemini_key.trim().is_empty() && self.cfg.groq_key.trim().is_empty());
                if ui.add_enabled_ui(ready, |ui| primary_button(ui, "Lancer les agents")).inner.clicked() {
                    let (cfg, req, place) = (self.cfg.clone(), self.request.clone(), self.place_summary());
                    self.info("Agents lancés…".into());
                    self.spawn(move || Msg::Proposals(agents::run(&cfg, &req, &place)));
                }
                if self.busy {
                    ui.spinner();
                    ui.label(RichText::new("Les agents travaillent…").color(MUTED));
                } else if !ready {
                    ui.label(RichText::new("Ajoute une clé Gemini ou Groq dans Réglages.").color(MUTED));
                }
            });
        });
        ui.add_space(12.0);
        if !self.proposals.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} propositions", self.proposals.len())).strong());
                if secondary_button(ui, "Tout appliquer").clicked() {
                    for p in std::mem::take(&mut self.proposals) {
                        self.apply(&p);
                    }
                }
            });
        }
        let mut done = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, p) in self.proposals.iter().enumerate() {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(p.agent.to_uppercase()).color(VIOLET).strong());
                        ui.label(RichText::new(&p.task).color(MUTED));
                    });
                    ui.label(&p.summary);
                    egui::CollapsingHeader::new("Voir le code").id_salt(i).show(ui, |ui| {
                        ui.label(RichText::new(&p.luau).monospace().small());
                    });
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Appliquer").clicked() {
                            done = Some((i, true));
                        }
                        if secondary_button(ui, "Rejeter").clicked() {
                            done = Some((i, false));
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some((i, apply)) = done {
            let p = self.proposals.remove(i);
            if apply {
                self.apply(&p);
            }
        }
    }

    fn page_models(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Modèles 3D", "Décris un objet : l'IA le modélise avec Sculta, tu l'importes dans Studio.");
        card(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.model_request).desired_rows(3).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = !self.busy && !(self.cfg.gemini_key.trim().is_empty() && self.cfg.groq_key.trim().is_empty());
                if ui.add_enabled_ui(ready, |ui| primary_button(ui, "Créer le modèle")).inner.clicked() {
                    let (cfg, req) = (self.cfg.clone(), self.model_request.clone());
                    self.info("Agent Modèles 3D lancé…".into());
                    self.spawn(move || Msg::Model(modeles3d::generate(&cfg, &req)));
                }
                if ui.add_enabled_ui(!self.busy, |ui| secondary_button(ui, "Installer Sculta")).inner.clicked() {
                    self.info("Installation de Sculta…".into());
                    self.spawn(|| Msg::Sculta(modeles3d::install()));
                }
                if self.busy {
                    ui.spinner();
                } else if !ready {
                    ui.label(RichText::new("Ajoute une clé Gemini ou Groq dans Réglages.").color(MUTED));
                }
            });
        });
        ui.add_space(12.0);
        let Some(m) = &self.model else { return };
        card(ui, |ui| {
            ui.label(RichText::new(&m.name).strong());
            if let Some(tex) = &self.model_tex {
                ui.add(egui::Image::new(tex).max_width(ui.available_width().min(640.0)));
            }
            ui.label(RichText::new("Dans Studio : Fichier > Importer 3D, puis choisis le fichier .glb.").color(MUTED));
            ui.horizontal(|ui| {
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

    fn page_catalog(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Catalogue", "Cherche des modèles gratuits du Creator Store et insère-les dans Studio.");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut self.keyword).hint_text("arbre, voiture, maison…").desired_width(320.0));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (primary_button(ui, "Chercher").clicked() || enter) && !self.busy && !self.keyword.trim().is_empty() {
                    let k = self.keyword.clone();
                    self.spawn(move || Msg::Assets(roblox::search_models(&k)));
                }
                if self.busy {
                    ui.spinner();
                }
            });
        });
        ui.add_space(12.0);
        let mut insert = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for a in &self.assets {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&a.name).strong());
                            ui.label(RichText::new(format!("par {} · id {}", a.creator, a.id)).color(MUTED).small());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if secondary_button(ui, "Insérer dans Studio").clicked() {
                                insert = Some((a.id, a.name.clone()));
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
        });
        if let Some((id, name)) = insert {
            let n = self.bridge.send("insert_asset", json!({ "id": id }));
            self.info(format!("Ordre #{n} envoyé : insérer « {name} »"));
        }
    }

    fn page_stats(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Stats", "Où en est la place ouverte, et les chiffres de tes jeux publiés.");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Place ouverte").strong());
                if secondary_button(ui, "Actualiser").clicked() {
                    self.ask_stats();
                }
            });
            match &self.place {
                None => {
                    ui.label(RichText::new("Connecte Studio pour voir l'avancement.").color(MUTED));
                }
                Some(p) => {
                    let n = |k: &str| p[k].as_u64().unwrap_or(0);
                    ui.label(format!("{} · {} pièces · {} modèles · {} scripts · {} interfaces", p["place"].as_str().unwrap_or("?"), n("parts"), n("models"), n("scripts"), n("guis")));
                    // Repères simples d'avancement : chaque partie du jeu a-t-elle commencé ?
                    ui.horizontal(|ui| {
                        for (label, ok) in [("Map", n("parts") > 10), ("UI", n("guis") > 0), ("Scripts", n("scripts") > 0), ("Publié", n("gameId") > 0)] {
                            theme::dot(ui, if ok { Color32::from_rgb(52, 211, 153) } else { Color32::from_rgb(90, 85, 120) });
                            ui.label(label);
                            ui.add_space(10.0);
                        }
                    });
                }
            }
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mes jeux publiés").strong());
                let can = !self.busy && (!self.cfg.roblox_user_id.trim().is_empty() || self.place.as_ref().is_some_and(|p| p["gameId"].as_u64().unwrap_or(0) > 0));
                if ui.add_enabled_ui(can, |ui| secondary_button(ui, "Actualiser")).inner.clicked() {
                    let user = self.cfg.roblox_user_id.trim().parse::<u64>().ok();
                    let current = self.place.as_ref().and_then(|p| p["gameId"].as_u64()).filter(|g| *g > 0);
                    self.spawn(move || {
                        Msg::Games((|| {
                            let mut ids = match user {
                                Some(u) => roblox::user_games(u)?,
                                None => vec![],
                            };
                            ids.extend(current.filter(|c| !ids.contains(c)));
                            roblox::game_stats(&ids)
                        })())
                    });
                }
                if self.busy {
                    ui.spinner();
                }
            });
            if self.cfg.roblox_user_id.trim().is_empty() {
                ui.label(RichText::new("Mets ton id utilisateur Roblox dans Réglages pour voir tous tes jeux.").color(MUTED));
            }
            egui::Grid::new("games").num_columns(5).striped(true).spacing([24.0, 8.0]).show(ui, |ui| {
                for h in ["Jeu", "Visites", "En jeu", "Favoris", "Mis à jour"] {
                    ui.label(RichText::new(h).color(MUTED));
                }
                ui.end_row();
                for g in &self.games {
                    ui.label(&g.name);
                    ui.label(g.visits.to_string());
                    ui.label(g.playing.to_string());
                    ui.label(g.favorites.to_string());
                    ui.label(g.updated.get(..10).unwrap_or(&g.updated));
                    ui.end_row();
                }
            });
        });
    }

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Réglages", "Clés des IA gratuites et ton compte Roblox. Enregistrés sur ce PC uniquement.");
        card(ui, |ui| {
            egui::Grid::new("cfg").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label(RichText::new("Clé Gemini").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.gemini_key).password(true).desired_width(360.0));
                ui.end_row();
                ui.label(RichText::new("Modèle Gemini").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.gemini_model).hint_text(ai::GEMINI_MODEL).desired_width(360.0));
                ui.end_row();
                ui.label(RichText::new("Clé Groq").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.groq_key).password(true).desired_width(360.0));
                ui.end_row();
                ui.label(RichText::new("Modèle Groq").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.groq_model).hint_text(ai::GROQ_MODEL).desired_width(360.0));
                ui.end_row();
                ui.label(RichText::new("Id utilisateur Roblox").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.roblox_user_id).desired_width(360.0));
                ui.end_row();
            });
            ui.add_space(12.0);
            if primary_button(ui, "Enregistrer").clicked() {
                match self.cfg.save() {
                    Ok(_) => self.info("Réglages enregistrés.".into()),
                    Err(e) => self.log.push((false, e)),
                }
            }
            ui.add_space(8.0);
            ui.hyperlink_to("Créer une clé Gemini gratuite", "https://aistudio.google.com/apikey");
            ui.hyperlink_to("Créer une clé Groq gratuite", "https://console.groq.com/keys");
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
        page_title(ui, "Journal", "Tout ce qui s'est passé entre l'appli et Studio.");
        card(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for (ok, line) in &self.log {
                    let c = if *ok { TEXT } else { Color32::from_rgb(248, 113, 113) };
                    ui.label(RichText::new(line).color(c).monospace());
                }
            });
        });
    }
}

/// %LOCALAPPDATA%\Roblox\Plugins sous Windows.
fn plugins_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| std::path::PathBuf::from(p).join("Roblox").join("Plugins"))
}

/// Charge l'aperçu PNG rendu par Sculta en texture egui.
fn load_png(ctx: &egui::Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("apercu-modele", color, Default::default()))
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
        // Rafraîchit l'écran régulièrement pour voir les réponses de Studio.
        ctx.request_repaint_after(std::time::Duration::from_millis(300));

        let connected = self.bridge.studio_connected().is_some();
        if connected && !self.was_connected {
            self.ask_stats();
        }
        self.was_connected = connected;

        let mut refresh = false;
        for r in self.bridge.take_results() {
            if r.id == self.stats_id {
                if let Ok(v) = serde_json::from_str::<Value>(&r.message) {
                    self.place = Some(v);
                    continue;
                }
            }
            refresh |= r.ok;
            let status = if r.ok { "OK" } else { "ERREUR" };
            self.log.push((r.ok, format!("Ordre #{} : {status} {}", r.id, r.message)));
        }
        if refresh {
            self.ask_stats();
        }

        while let Ok(msg) = self.rx.try_recv() {
            self.busy = false;
            match msg {
                Msg::Proposals(Ok(list)) => {
                    for p in list {
                        match p {
                            Ok(p) => self.proposals.push(p),
                            Err(e) => self.log.push((false, e)),
                        }
                    }
                    self.info(format!("{} propositions prêtes à valider.", self.proposals.len()));
                }
                Msg::Assets(Ok(a)) => {
                    self.info(format!("{} modèles trouvés.", a.len()));
                    self.assets = a;
                }
                Msg::Games(Ok(g)) => self.games = g,
                Msg::Model(Ok(m)) => {
                    self.info(format!("Modèle 3D prêt : {}", m.glb.display()));
                    self.model_tex = load_png(ctx, &m.png);
                    self.model = Some(m);
                }
                Msg::Sculta(Ok(t)) => self.info(t),
                Msg::Proposals(Err(e)) | Msg::Assets(Err(e)) | Msg::Games(Err(e)) | Msg::Model(Err(e)) | Msg::Sculta(Err(e)) => {
                    self.log.push((false, e));
                    self.page = Page::Log;
                }
            }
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
                let bar = egui::Rect::from_min_size(
                    egui::pos2(top.left() - 32.0, top.top()),
                    egui::vec2(top.width() + 64.0, 3.0),
                );
                gradient_rect(ui.painter(), bar, VIOLET, BLUE);
                ui.add_space(24.0);
                match self.page {
                    Page::Agents => self.page_agents(ui),
                    Page::Models => self.page_models(ui),
                    Page::Catalog => self.page_catalog(ui),
                    Page::Stats => self.page_stats(ui),
                    Page::Settings => self.page_settings(ui),
                    Page::Build => self.page_build(ui),
                    Page::Code => self.page_code(ui),
                    Page::Log => self.page_log(ui),
                }
            });
    }
}
