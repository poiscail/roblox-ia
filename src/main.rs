// Cache la console noire sous Windows en mode release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod theme;

use bridge::Bridge;
use eframe::egui::{self, Color32, RichText};
use serde_json::json;
use theme::*;

/// Le plugin Studio est intégré dans l'exe : un clic l'installe.
const PLUGIN_SOURCE: &str = include_str!("../plugin/RobloxIA.server.lua");
const PLUGIN_FILE: &str = "RobloxIA.lua";

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1600.0, 1000.0])
            .with_min_inner_size([1100.0, 700.0])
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
    Build,
    Code,
    Log,
}

struct App {
    bridge: Bridge,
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
        Self {
            bridge,
            server_error,
            page: Page::Build,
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
        ui.add_space(28.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Roblox").size(30.0).strong().color(VIOLET));
            ui.label(RichText::new("IA").size(30.0).strong().color(BLUE));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Studio, piloté par l'IA").color(MUTED));
        });
        ui.add_space(32.0);

        for (page, icon, label) in [
            (Page::Build, "⬛", "Construire"),
            (Page::Code, "⌨", "Code Luau"),
            (Page::Log, "☰", "Journal"),
        ] {
            if nav_button(ui, self.page == page, icon, label).clicked() {
                self.page = page;
            }
            ui.add_space(6.0);
        }

        {
            // Pousse la carte d'état en bas du menu.
            ui.add_space((ui.available_height() - 190.0).max(0.0));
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
                if ui.add(egui::Button::new("Installer le plugin Studio").wrap_mode(egui::TextWrapMode::Extend).min_size(egui::vec2(ui.available_width(), 40.0))).clicked() {
                    self.install_plugin();
                }
            });
        }
    }

    fn page_build(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Construire", "Crée une pièce dans la place ouverte.");
        card(ui, |ui| {
            egui::Grid::new("part").num_columns(2).spacing([24.0, 16.0]).show(ui, |ui| {
                ui.label(RichText::new("Nom").color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.part_name).desired_width(320.0));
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

        for r in self.bridge.take_results() {
            let status = if r.ok { "OK" } else { "ERREUR" };
            self.log.push((r.ok, format!("Ordre #{} : {status} {}", r.id, r.message)));
        }

        egui::SidePanel::left("nav")
            .exact_width(300.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(20.0, 0.0)))
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::symmetric(48.0, 0.0)))
            .show(ctx, |ui| {
                // Liseré dégradé violet → bleu en haut de la fenêtre.
                let top = ui.max_rect();
                let bar = egui::Rect::from_min_size(
                    egui::pos2(top.left() - 48.0, top.top()),
                    egui::vec2(top.width() + 96.0, 4.0),
                );
                gradient_rect(ui.painter(), bar, VIOLET, BLUE);
                ui.add_space(40.0);
                match self.page {
                    Page::Build => self.page_build(ui),
                    Page::Code => self.page_code(ui),
                    Page::Log => self.page_log(ui),
                }
            });
    }
}
