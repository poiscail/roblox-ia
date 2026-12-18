//! Lot 6 « Publier et suivre » : liste « prêt à publier » vérifiée dans Studio,
//! icône et description écrites par l'IA, historique des stats avec courbes et alertes.

use crate::mcp::Mcp;
use crate::projects::Project;
use crate::roblox::{fmt_num, GameStats};
use crate::theme::*;
use crate::{Msg, GREEN, RED, YELLOW};
use eframe::egui::{self, RichText};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;

/// Les stats publiques d'un jeu un jour donné (une ligne par jour, la dernière lecture gagne).
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Snapshot {
    /// AAAA-MM-JJ
    pub date: String,
    pub visits: u64,
    pub playing: u64,
    pub favorites: u64,
}

/// Un an d'historique au plus.
const MAX_HISTORY: usize = 365;

/// Range les stats du jour dans l'historique (remplace la ligne du jour si elle existe).
pub fn record(history: &mut Vec<Snapshot>, s: &GameStats, today: &str) {
    let snap = Snapshot { date: today.to_string(), visits: s.visits, playing: s.playing, favorites: s.favorites };
    match history.last_mut() {
        Some(last) if last.date == today => *last = snap,
        _ => history.push(snap),
    }
    let extra = history.len().saturating_sub(MAX_HISTORY);
    history.drain(..extra);
}

/// Visites gagnées entre deux lectures : (date, visites).
pub fn daily_visits(history: &[Snapshot]) -> Vec<(String, u64)> {
    history.windows(2).map(|w| (w[1].date.clone(), w[1].visits.saturating_sub(w[0].visits))).collect()
}

/// Alertes simples : chute des visites, baisse des favoris, plus personne en ligne.
pub fn alerts(history: &[Snapshot]) -> Vec<String> {
    let mut out = vec![];
    let daily = daily_visits(history);
    if let Some(((_, last), before)) = daily.split_last() {
        let before = &before[before.len().saturating_sub(7)..];
        if before.len() >= 2 {
            let avg = before.iter().map(|d| d.1).sum::<u64>() as f64 / before.len() as f64;
            if avg >= 10.0 && (*last as f64) < avg * 0.5 {
                out.push(format!("Visites en chute : {} à la dernière lecture contre {} en moyenne avant.", fmt_num(*last), fmt_num(avg as u64)));
            }
        }
    }
    if let [.., a, b] = history {
        if b.favorites < a.favorites {
            out.push(format!("Favoris en baisse : de {} à {}.", fmt_num(a.favorites), fmt_num(b.favorites)));
        }
        let peak = history.iter().rev().take(7).map(|s| s.playing).max().unwrap_or(0);
        if b.playing == 0 && peak >= 5 {
            out.push(format!("Plus personne en ligne (jusqu'à {} cette semaine).", fmt_num(peak)));
        }
    }
    out
}

/// Alerte sur les joueurs par jour de l'API Analytics : le dernier jour sous la moitié de la moyenne.
pub fn dau_alert(dau: &crate::roblox::Series) -> Option<String> {
    let ((day, last), before) = dau.split_last()?;
    if before.len() < 3 {
        return None;
    }
    let avg = before.iter().map(|p| p.1).sum::<f64>() / before.len() as f64;
    (avg >= 5.0 && *last < avg * 0.5).then(|| format!("Joueurs par jour en chute le {day} : {} contre {} en moyenne.", fmt_num(*last as u64), fmt_num(avg as u64)))
}

// ---------- Vérification de la place dans Studio ----------

/// Compte les erreurs de la console, les points d'apparition et les interfaces mal adaptées au mobile.
pub const CHECK_LUAU: &str = r#"local HttpService = game:GetService("HttpService")
local errors, last = 0, ""
for _, m in game:GetService("LogService"):GetLogHistory() do
	if m.messageType == Enum.MessageType.MessageError then
		errors += 1
		last = m.message
	end
end
local spawns = 0
for _, d in workspace:GetDescendants() do
	if d:IsA("SpawnLocation") then
		spawns += 1
	end
end
local fixed, tiny = 0, 0
for _, d in game:GetService("StarterGui"):GetDescendants() do
	if d:IsA("GuiObject") then
		local s = d.Size
		if (s.X.Scale == 0 and s.X.Offset > 400) or (s.Y.Scale == 0 and s.Y.Offset > 300) then
			fixed += 1
		end
		if d:IsA("GuiButton") and s.X.Scale == 0 and s.Y.Scale == 0 and (s.X.Offset < 40 or s.Y.Offset < 40) then
			tiny += 1
		end
	end
end
return HttpService:JSONEncode({ errors = errors, lastError = string.sub(last, 1, 200), spawns = spawns, fixedGuis = fixed, tinyButtons = tiny })"#;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct PlaceCheck {
    pub errors: u64,
    pub last_error: String,
    pub spawns: u64,
    pub fixed_guis: u64,
    pub tiny_buttons: u64,
}

pub fn parse_check(text: &str) -> Result<PlaceCheck, String> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).map_err(|_| format!("réponse inattendue de Studio : {}", text.chars().take(200).collect::<String>()))?;
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    Ok(PlaceCheck { errors: n("errors"), last_error: v["lastError"].as_str().unwrap_or("").into(), spawns: n("spawns"), fixed_guis: n("fixedGuis"), tiny_buttons: n("tinyButtons") })
}

/// Lance du Luau dans Studio par le MCP officiel.
fn run_luau(mcp: &Option<Mcp>, code: &str) -> Result<String, String> {
    mcp.as_ref().map_or(Err("Studio n'est pas connecté".into()), |m| m.run_luau(code))
}

/// Une ligne de la liste : (ce qu'on vérifie, Some(ok) ou None si on ne sait pas encore, conseil).
pub type Item = (&'static str, Option<bool>, String);

pub fn checklist(p: &Project, place: Option<&PlaceCheck>, has_icon: bool) -> Vec<Item> {
    let stats = p.stats.as_ref().and_then(|s| s.as_ref().ok());
    let description = !p.description.trim().is_empty() || stats.is_some_and(|s| !s.description.trim().is_empty());
    let built = p.steps[0] && p.steps[1] && p.steps[2];
    let mut items: Vec<Item> = vec![
        ("Plan du jeu écrit", Some(!p.plan.trim().is_empty()), "Écris ou valide le plan sur la page Projet.".into()),
        ("Map, interface et scripts faits", Some(built), "Coche les étapes dans Mes jeux, ou laisse les agents finir.".into()),
        ("Test de jeu passé", Some(p.steps[3]), "Lance un test (agent Testeur ou F5 dans Studio), puis coche « Tests ».".into()),
    ];
    match place {
        None => {
            for what in ["0 erreur dans la console", "Point d'apparition", "Interface adaptée au mobile"] {
                items.push((what, None, "Clique sur « Vérifier dans Studio ».".into()));
            }
        }
        Some(c) => {
            let err = if c.errors == 0 { String::new() } else { format!("{} erreur(s), la dernière : {}", c.errors, c.last_error) };
            items.push(("0 erreur dans la console", Some(c.errors == 0), err));
            items.push(("Point d'apparition", Some(c.spawns > 0), "Ajoute une SpawnLocation dans Workspace.".into()));
            let mobile = c.fixed_guis == 0 && c.tiny_buttons == 0;
            let why = format!("{} cadre(s) trop large(s) en pixels, {} bouton(s) de moins de 40 px : utilise Scale plutôt qu'Offset.", c.fixed_guis, c.tiny_buttons);
            items.push(("Interface adaptée au mobile", Some(mobile), if mobile { String::new() } else { why }));
        }
    }
    items.push(("Icône du jeu", Some(has_icon || stats.is_some_and(|s| s.icon.is_some())), "Crée-la avec l'IA ci-dessous.".into()));
    items.push(("Description", Some(description), "Écris-la ou demande-la à l'IA ci-dessous.".into()));
    items
}

// ---------- Icône et description par l'IA ----------

/// Consigne pour l'image, tirée du nom et du plan du jeu.
pub fn icon_prompt(p: &Project) -> String {
    let plan: String = p.plan.split_whitespace().take(60).collect::<Vec<_>>().join(" ");
    format!("Roblox game icon, square, bright colors, bold, no text, 3D cartoon style. Game: {}. {}", p.name, plan)
}

pub fn icons_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("RobloxIA").join("icones"))
}

/// Nom de fichier sans caractère interdit sous Windows.
pub fn file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() { "jeu".into() } else { s }
}

/// Image gratuite et sans clé de Pollinations (512×512, la taille des icônes Roblox), enregistrée en PNG.
pub fn make_icon(prompt: &str, seed: u32, out: &std::path::Path) -> Result<(), String> {
    let url = format!("https://image.pollinations.ai/prompt/{}?width=512&height=512&seed={seed}", crate::roblox::url_encode(prompt));
    let resp = ureq::get(&url).timeout(std::time::Duration::from_secs(120)).call().map_err(|e| match e {
        ureq::Error::Status(402 | 429, _) => "Pollinations limite les images gratuites : attends une minute et réessaie".to_string(),
        e => e.to_string(),
    })?;
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("image illisible : {e}"))?;
    std::fs::create_dir_all(out.parent().ok_or("dossier invalide")?).map_err(|e| e.to_string())?;
    img.resize_exact(512, 512, image::imageops::FilterType::Lanczos3).save(out).map_err(|e| e.to_string())
}

pub fn description_prompt(p: &Project) -> String {
    format!(
        "Écris la description Roblox de ce jeu, en français puis en anglais, 600 caractères maximum en tout, \
         sans emoji, avec une phrase d'accroche et les commandes principales. Réponds juste avec la description.\n\
         Jeu : {}\nPlan :\n{}",
        p.name,
        if p.plan.trim().is_empty() { "(pas de plan, invente à partir du nom)" } else { p.plan.trim() }
    )
}

// ---------- État et page « Publier » ----------

pub enum Event {
    Check(Result<PlaceCheck, String>),
    /// (nom du jeu, chemin du PNG)
    Icon(String, Result<PathBuf, String>),
    Description(String, Result<String, String>),
    /// Images et vidéo de l'agent Thumbnails.
    Shots(Result<crate::thumbnails::Shots, String>),
}

#[derive(Default)]
pub struct State {
    check: Option<Result<PlaceCheck, String>>,
    checking: bool,
    icon_busy: bool,
    desc_busy: bool,
    seed: u32,
    /// Icône affichée : (chemin, texture).
    tex: Option<(PathBuf, egui::TextureHandle)>,
    shots_busy: bool,
    shots: Option<Result<crate::thumbnails::Shots, String>>,
    shots_tex: Vec<egui::TextureHandle>,
}

impl crate::App {
    pub(crate) fn handle_publish(&mut self, e: Event) {
        match e {
            Event::Check(r) => {
                self.publish.checking = false;
                self.publish.check = Some(r);
            }
            Event::Icon(name, r) => {
                self.publish.icon_busy = false;
                match r {
                    Ok(path) => {
                        self.info(format!("Icône créée : {}", path.display()));
                        if let Some(p) = self.saved.projects.iter_mut().find(|p| p.name == name) {
                            p.icon_path = path.display().to_string();
                        }
                        self.publish.tex = None;
                    }
                    Err(e) => self.log.push((false, format!("Icône IA : {e}"))),
                }
            }
            Event::Shots(r) => {
                self.publish.shots_busy = false;
                self.publish.shots_tex.clear();
                if let Err(e) = &r {
                    self.log.push((false, format!("Thumbnails : {e}")));
                }
                self.publish.shots = Some(r);
            }
            Event::Description(name, r) => {
                self.publish.desc_busy = false;
                match r {
                    Ok(d) => {
                        if let Some(p) = self.saved.projects.iter_mut().find(|p| p.name == name) {
                            p.description = d.trim().to_string();
                        }
                    }
                    Err(e) => self.log.push((false, format!("Description IA : {e}"))),
                }
            }
        }
    }

    fn check_place(&mut self) {
        self.publish.checking = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mcp = if crate::mcp::bat_path().is_some() { crate::connect_studio(&tx) } else { None };
            let r = run_luau(&mcp, CHECK_LUAU).and_then(|t| parse_check(&t));
            let _ = tx.send(Msg::Publish(Event::Check(r)));
        });
    }

    pub(crate) fn page_publish(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Publier", "La liste « prêt à publier » du jeu actif, son icône et sa description.");
        let i = self.saved.current;
        let Some(p) = self.saved.projects.get(i) else {
            ui.label("Aucun jeu : ajoute-en un dans Mes jeux.");
            return;
        };
        let icon = std::path::Path::new(&p.icon_path);
        let has_icon = !p.icon_path.is_empty() && icon.exists();
        let place = self.publish.check.as_ref().and_then(|c| c.as_ref().ok());
        let items = checklist(p, place, has_icon);
        let ready = items.iter().filter(|it| it.1 == Some(true)).count();
        let name = p.name.clone();
        let mut check = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("« {name} » : {ready} / {} prêts", items.len())).strong().size(16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.publish.checking { "Vérification…" } else { "Vérifier dans Studio" };
                        if ui.add_enabled(!self.publish.checking, egui::Button::new(label)).clicked() {
                            check = true;
                        }
                    });
                });
                if let Some(Err(e)) = &self.publish.check {
                    ui.label(RichText::new(format!("Vérification : {e}")).color(RED).small());
                }
                ui.add_space(6.0);
                for (what, ok, hint) in &items {
                    ui.horizontal_wrapped(|ui| {
                        let (mark, color) = match ok {
                            Some(true) => ("✔", GREEN),
                            Some(false) => ("✖", RED),
                            None => ("?", YELLOW),
                        };
                        ui.label(RichText::new(mark).color(color).strong());
                        ui.label(*what);
                        if *ok != Some(true) && !hint.is_empty() {
                            ui.label(RichText::new(hint).color(MUTED).small());
                        }
                    });
                }
                if ready == items.len() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Tout est prêt : publie depuis Studio (Fichier > Publier sur Roblox).").color(GREEN));
                }
            });
            ui.add_space(8.0);
            self.icon_card(ui, i);
            ui.add_space(8.0);
            self.shots_card(ui, i);
            ui.add_space(8.0);
            self.description_card(ui, i);
        });
        if check {
            self.check_place();
        }
    }

    fn icon_card(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(p) = self.saved.projects.get(i) else { return };
        let path = PathBuf::from(&p.icon_path);
        let mut make = false;
        card(ui, |ui| {
            ui.label(RichText::new("Icône").strong().size(16.0));
            ui.label(RichText::new("Image gratuite de Pollinations (sans clé, petit logo Pollinations dans un coin), faite d'après le nom et le plan du jeu.").color(MUTED).small());
            ui.add_space(6.0);
            if !p.icon_path.is_empty() && path.exists() {
                if self.publish.tex.as_ref().map(|t| &t.0) != Some(&path) {
                    self.publish.tex = crate::load_png(ui.ctx(), &path).map(|t| (path.clone(), t));
                }
                if let Some((_, t)) = &self.publish.tex {
                    ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(160.0, 160.0)).rounding(12.0));
                }
                ui.label(RichText::new(path.display().to_string()).color(MUTED).small());
            }
            ui.horizontal_wrapped(|ui| {
                let label = if self.publish.icon_busy { "Création…" } else if p.icon_path.is_empty() { "Créer l'icône" } else { "Une autre" };
                if ui.add_enabled(!self.publish.icon_busy, egui::Button::new(label)).clicked() {
                    make = true;
                }
                if let Some(dir) = icons_dir().filter(|d| d.exists()) {
                    if ui.small_button("Ouvrir le dossier").clicked() {
                        let _ = std::process::Command::new("explorer").arg(dir).spawn();
                    }
                }
                ui.hyperlink_to("Envoyer sur Roblox (Creator Hub)", "https://create.roblox.com/dashboard/creations");
            });
        });
        if make {
            self.publish.icon_busy = true;
            self.publish.seed += 1;
            let seed = self.publish.seed.wrapping_add(projects_seed(p) as u32);
            let (name, prompt, tx) = (p.name.clone(), icon_prompt(p), self.tx.clone());
            let out = icons_dir().unwrap_or_else(std::env::temp_dir).join(format!("{}.png", file_name(&name)));
            std::thread::spawn(move || {
                let r = make_icon(&prompt, seed, &out).map(|_| out);
                let _ = tx.send(Msg::Publish(Event::Icon(name, r)));
            });
        }
    }

    fn shots_card(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(name) = self.saved.projects.get(i).map(|p| p.name.clone()) else { return };
        let dir = crate::thumbnails::dir_for(&name);
        let mut make = false;
        card(ui, |ui| {
            ui.label(RichText::new("Images et vidéo du jeu").strong().size(16.0));
            ui.label(RichText::new("L'agent Thumbnails place la caméra de Studio autour de Map_IA, fait 4 images 1920×1080 pour la page du jeu, puis une vidéo qui tourne autour de la map (si ffmpeg est installé). Laisse la fenêtre de Studio visible.").color(MUTED).small());
            ui.add_space(6.0);
            if let Some(Ok(shots)) = &self.publish.shots {
                if self.publish.shots_tex.is_empty() {
                    self.publish.shots_tex = shots.images.iter().filter_map(|p| crate::load_png(ui.ctx(), p)).collect();
                }
                ui.horizontal_wrapped(|ui| {
                    for t in &self.publish.shots_tex {
                        ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(192.0, 108.0)).rounding(8.0));
                    }
                });
                match &shots.trailer {
                    Ok(v) => ui.label(RichText::new(format!("Vidéo : {}", v.display())).color(GREEN).small()),
                    Err(e) => ui.label(RichText::new(format!("Pas de vidéo : {e}")).color(YELLOW).small()),
                };
            }
            if let Some(Err(e)) = &self.publish.shots {
                ui.label(RichText::new(e).color(RED).small());
            }
            ui.horizontal_wrapped(|ui| {
                let label = if self.publish.shots_busy { "Captures…" } else { "Faire les images" };
                if ui.add_enabled(!self.publish.shots_busy, egui::Button::new(label)).clicked() {
                    make = true;
                }
                if dir.exists() && ui.small_button("Ouvrir le dossier").clicked() {
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
                ui.hyperlink_to("Envoyer sur Roblox (Creator Hub)", "https://create.roblox.com/dashboard/creations");
            });
        });
        if make {
            self.publish.shots_busy = true;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let r = match crate::connect_studio(&tx) {
                    Some(mcp) => crate::thumbnails::run(&mcp, &dir, &tx),
                    None => Err("Studio injoignable : ouvre ta place dans Studio".into()),
                };
                let _ = tx.send(Msg::Publish(Event::Shots(r)));
            });
        }
    }

    fn description_card(&mut self, ui: &mut egui::Ui, i: usize) {
        let busy = self.publish.desc_busy;
        let mut write = false;
        let Some(p) = self.saved.projects.get_mut(i) else { return };
        card(ui, |ui| {
            ui.label(RichText::new("Description").strong().size(16.0));
            ui.add(egui::TextEdit::multiline(&mut p.description).desired_rows(5).desired_width(f32::INFINITY).hint_text("Ce que les joueurs liront sur la page du jeu."));
            ui.horizontal_wrapped(|ui| {
                let label = if busy { "Écriture…" } else { "Écrire avec l'IA" };
                if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                    write = true;
                }
                if ui.small_button("Copier").clicked() {
                    ui.ctx().copy_text(p.description.clone());
                }
            });
        });
        if write {
            self.publish.desc_busy = true;
            let (name, prompt, cfg, tx) = (p.name.clone(), description_prompt(p), self.saved.ai.clone(), self.tx.clone());
            std::thread::spawn(move || {
                let r = crate::ai::chat(&cfg, &[json!({"role": "user", "content": prompt})]);
                let _ = tx.send(Msg::Publish(Event::Description(name, r)));
            });
        }
    }
}

/// Graine différente par jeu, pour que deux jeux n'aient pas la même image.
fn projects_seed(p: &Project) -> u64 {
    p.name.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64))
}

/// Courbe des visites gagnées par jour et alertes, sous les stats d'un jeu (page Mes jeux).
pub fn history_view(ui: &mut egui::Ui, i: usize, history: &[Snapshot], dau: Option<&crate::roblox::Series>) {
    let mut alerts = alerts(history);
    alerts.extend(dau.and_then(dau_alert));
    for a in &alerts {
        ui.label(RichText::new(format!("⚠ {a}")).color(YELLOW));
    }
    let daily = daily_visits(history);
    if daily.len() < 2 {
        ui.label(RichText::new("Courbe des visites : l'appli note les stats à chaque ouverture, la courbe apparaît après quelques jours.").color(MUTED).small());
        return;
    }
    let points: egui_plot::PlotPoints = daily.iter().enumerate().map(|(x, d)| [x as f64, d.1 as f64]).collect();
    let dates: Vec<String> = daily.iter().map(|d| d.0.clone()).collect();
    egui_plot::Plot::new(("visites", i))
        .height(120.0)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .x_axis_formatter(move |m, _| dates.get(m.value.round() as usize).and_then(|d| d.get(5..)).map(str::to_string).unwrap_or_default())
        .show(ui, |plot| plot.line(egui_plot::Line::new(points).color(VIOLET).name("Visites par jour")));
}

/// Tableau pour comparer ses jeux publiés.
pub fn compare_view(ui: &mut egui::Ui, projects: &[Project]) {
    let rows: Vec<(&Project, &GameStats)> = projects.iter().filter_map(|p| Some((p, p.stats.as_ref()?.as_ref().ok()?))).collect();
    if rows.len() < 2 {
        return;
    }
    card(ui, |ui| {
        ui.label(RichText::new("Comparer mes jeux").strong());
        egui::Grid::new("comparer").striped(true).spacing([24.0, 4.0]).show(ui, |ui| {
            for h in ["Jeu", "Visites", "Visites / jour", "En ligne", "Favoris", "J'aime"] {
                ui.label(RichText::new(h).color(MUTED).small());
            }
            ui.end_row();
            for (p, s) in rows {
                ui.label(&p.name);
                ui.label(fmt_num(s.visits));
                ui.label(daily_visits(&p.history).last().map(|d| fmt_num(d.1)).unwrap_or("—".into()));
                ui.label(fmt_num(s.playing));
                ui.label(fmt_num(s.favorites));
                ui.label(s.like_percent().map(|v| format!("{v} %")).unwrap_or("—".into()));
                ui.end_row();
            }
        });
    });
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(date: &str, visits: u64, playing: u64, favorites: u64) -> Snapshot {
        Snapshot { date: date.into(), visits, playing, favorites }
    }

    #[test]
    fn history_and_alerts() {
        let mut h = vec![];
        let s = GameStats { visits: 100, playing: 3, favorites: 10, ..Default::default() };
        record(&mut h, &s, "2026-12-01");
        record(&mut h, &GameStats { visits: 150, ..s.clone() }, "2026-12-01");
        assert_eq!(h, vec![snap("2026-12-01", 150, 3, 10)]);

        let h = vec![
            snap("2026-12-01", 0, 5, 10),
            snap("2026-12-02", 100, 6, 11),
            snap("2026-12-03", 200, 7, 12),
            snap("2026-12-04", 300, 8, 13),
            snap("2026-12-05", 310, 0, 12),
        ];
        assert_eq!(daily_visits(&h).last(), Some(&("2026-12-05".to_string(), 10)));
        let a = alerts(&h);
        assert_eq!(a.len(), 3, "{a:?}");
        assert!(a[0].starts_with("Visites en chute"));
        // Jeu stable : pas d'alerte.
        assert!(alerts(&h[..4]).is_empty());
        assert!(alerts(&[]).is_empty());

        let dau: crate::roblox::Series = [100.0, 110.0, 90.0, 20.0].iter().enumerate().map(|(i, v)| (format!("j{i}"), *v)).collect();
        assert!(dau_alert(&dau).is_some());
        assert!(dau_alert(&dau[..3].to_vec()).is_none());
    }

    #[test]
    fn checklist_and_place_check() {
        let c = parse_check(r#"{"errors":2,"lastError":"boom","spawns":1,"fixedGuis":0,"tinyButtons":3}"#).unwrap();
        assert_eq!((c.errors, c.spawns, c.tiny_buttons, c.last_error.as_str()), (2, 1, 3, "boom"));
        assert!(parse_check("code exécuté").is_err());

        let mut p = Project::new("Obby / Lave");
        let unknown = checklist(&p, None, false);
        assert_eq!(unknown.iter().filter(|i| i.1.is_none()).count(), 3);
        p.plan = "10 niveaux".into();
        p.steps = [true; 5];
        p.description = "Saute !".into();
        let ok = PlaceCheck { spawns: 1, ..Default::default() };
        assert!(checklist(&p, Some(&ok), true).iter().all(|i| i.1 == Some(true)));
        let bad = checklist(&p, Some(&c), true);
        assert_eq!(bad.iter().filter(|i| i.1 == Some(false)).count(), 2);

        assert_eq!(file_name("Obby / Lave"), "Obby___Lave");
        assert!(icon_prompt(&p).contains("Obby / Lave") && icon_prompt(&p).contains("10 niveaux"));
        assert!(description_prompt(&p).contains("10 niveaux"));
    }

    #[test]
    fn check_script_is_valid_luau() {
        crate::ai::check_syntax(CHECK_LUAU).unwrap();
    }

    /// En vrai sur internet : `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn live_icon() {
        let out = std::env::temp_dir().join("robloxia-icone.png");
        make_icon("Roblox game icon, tropical island obby", 1, &out).unwrap();
        assert_eq!(image::image_dimensions(&out).unwrap(), (512, 512));
    }
}
