// Cache la console noire sous Windows en mode release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;

use bridge::Bridge;
use eframe::egui;
use serde_json::json;

/// Le plugin Studio est intégré dans l'exe : un clic l'installe.
const PLUGIN_SOURCE: &str = include_str!("../plugin/RobloxIA.server.lua");
const PLUGIN_FILE: &str = "RobloxIA.lua";

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([720.0, 560.0])
            .with_title("Roblox IA"),
        ..Default::default()
    };
    eframe::run_native("Roblox IA", options, Box::new(|_cc| Ok(Box::new(App::new()))))
}

struct App {
    bridge: Bridge,
    server_error: Option<String>,
    log: Vec<String>,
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
            log.push(format!("Serveur local prêt sur 127.0.0.1:{}", bridge::PORT));
        }
        Self {
            bridge,
            server_error,
            log,
            part_name: "PartIA".into(),
            color: [1.0, 0.2, 0.2],
            size: [8.0, 1.0, 8.0],
            position: [0.0, 5.0, 0.0],
            anchored: true,
            code: "print(\"Bonjour depuis Roblox IA !\")".into(),
        }
    }

    fn install_plugin(&mut self) {
        match plugins_dir() {
            Some(dir) => {
                let path = dir.join(PLUGIN_FILE);
                let res = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, PLUGIN_SOURCE));
                match res {
                    Ok(_) => self.log.push(format!(
                        "Plugin installé : {}. Redémarre Studio s'il était ouvert.",
                        path.display()
                    )),
                    Err(e) => self.log.push(format!("Échec de l'installation du plugin : {e}")),
                }
            }
            None => self.log.push("Dossier des plugins Roblox introuvable (LOCALAPPDATA absent).".into()),
        }
    }
}

/// %LOCALAPPDATA%\Roblox\Plugins sous Windows.
fn plugins_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| std::path::PathBuf::from(p).join("Roblox").join("Plugins"))
}

fn vec3_edit(ui: &mut egui::Ui, label: &str, v: &mut [f32; 3]) {
    ui.horizontal(|ui| {
        ui.label(label);
        for (axis, val) in ["X", "Y", "Z"].iter().zip(v.iter_mut()) {
            ui.label(*axis);
            ui.add(egui::DragValue::new(val).speed(0.5));
        }
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Rafraîchit l'écran régulièrement pour voir les réponses de Studio.
        ctx.request_repaint_after(std::time::Duration::from_millis(300));

        for r in self.bridge.take_results() {
            let status = if r.ok { "OK" } else { "ERREUR" };
            self.log.push(format!("Ordre #{} : {status} {}", r.id, r.message));
        }

        egui::TopBottomPanel::top("status").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if let Some(err) = &self.server_error {
                    ui.colored_label(egui::Color32::RED, err);
                } else {
                    match self.bridge.studio_connected() {
                        Some(place) => ui.colored_label(
                            egui::Color32::from_rgb(60, 180, 75),
                            format!("● Studio connecté : {place}"),
                        ),
                        None => ui.colored_label(
                            egui::Color32::from_rgb(200, 140, 0),
                            "● En attente de Studio (ouvre une place, plugin installé)",
                        ),
                    };
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Installer le plugin Studio").clicked() {
                        self.install_plugin();
                    }
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("log").resizable(true).min_height(120.0).show(ctx, |ui| {
            ui.heading("Journal");
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log {
                    ui.label(line);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Test 1 : créer une pièce");
            ui.horizontal(|ui| {
                ui.label("Nom");
                ui.text_edit_singleline(&mut self.part_name);
                ui.label("Couleur");
                ui.color_edit_button_rgb(&mut self.color);
                ui.checkbox(&mut self.anchored, "Ancrée");
            });
            vec3_edit(ui, "Taille   ", &mut self.size);
            vec3_edit(ui, "Position", &mut self.position);
            if ui.button("Créer la pièce dans Studio").clicked() {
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
                self.log.push(format!("Ordre #{id} envoyé : créer « {} »", self.part_name));
            }

            ui.separator();
            ui.heading("Test 2 : lancer du code Luau");
            ui.add(egui::TextEdit::multiline(&mut self.code).code_editor().desired_rows(5).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.button("Exécuter dans Studio").clicked() {
                    let id = self.bridge.send("run_code", json!({ "code": self.code }));
                    self.log.push(format!("Ordre #{id} envoyé : exécuter le code"));
                }
                if ui.button("Ping").clicked() {
                    let id = self.bridge.send("ping", json!({}));
                    self.log.push(format!("Ordre #{id} envoyé : ping"));
                }
            });
            ui.small("Chaque ordre s'annule avec Ctrl+Z dans Studio.");
        });
    }
}
