//! Les jeux suivis (avancement + ID Roblox) et les réglages, sauvegardés dans
//! %APPDATA%\RobloxIA\donnees.json.

use crate::ai::AiConfig;
use crate::roblox::GameStats;
use serde::{Deserialize, Serialize};

pub const STEPS: [&str; 5] = ["Map", "Interface", "Scripts", "Tests", "Publication"];

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Project {
    pub name: String,
    /// ID de place (dans l'URL du jeu) ou d'univers ; vide tant que le jeu n'est pas publié.
    pub roblox_id: String,
    pub steps: [bool; 5],
    pub notes: String,
    #[serde(skip)]
    pub stats: Option<Result<GameStats, String>>,
    /// Stats avancées (API Analytics) : une série par métrique de roblox::METRICS.
    #[serde(skip)]
    pub analytics: Option<Result<Vec<crate::roblox::Series>, String>>,
    // Mémoire du jeu (page Projet).
    /// Plan du jeu, en texte libre.
    pub plan: String,
    /// Le plan tel que validé par le créateur : le plan est validé tant qu'il n'a pas changé depuis.
    pub plan_validated: String,
    /// Modèle de départ choisi (« Obby », « Tycoon ») ou vide.
    pub template: String,
    /// Dernier arbre de la place lu dans Studio, et sa date.
    pub place_tree: String,
    pub place_tree_date: String,
    pub decisions: Vec<Decision>,
    pub work: Vec<Work>,
    pub chat: Vec<ChatMsg>,
    // Publier et suivre (publier.rs).
    /// Stats publiques notées chaque jour, pour les courbes et les alertes.
    pub history: Vec<crate::publier::Snapshot>,
    /// Icône créée par l'IA (PNG 512×512).
    pub icon_path: String,
    /// Description à coller sur la page du jeu.
    pub description: String,
    /// Images de référence et le style qu'on en a tiré.
    pub references: Vec<crate::references::Reference>,
    /// Derniers réglages proposés par l'agent Équilibrage.
    pub balance: Vec<String>,
    /// Dernières tâches tirées des retours des joueurs (retours.rs).
    pub retours: Vec<String>,
    /// Game Passes et Developer Products proposés par l'agent Monétisation.
    pub offers: Vec<crate::monetisation::Offer>,
    /// Versions enregistrées à part des travaux d'agents (à la main, avant un retour, Sécurité, Performance).
    pub versions: Vec<Version>,
}

/// Une version de la place : une sauvegarde (sauvegarde.rs) et ce qui l'a créée.
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Version {
    /// ID de la sauvegarde (13 chiffres, triable).
    pub id: String,
    pub date: String,
    /// Ce qui a été fait juste après cette version.
    pub label: String,
    /// Ce qui a changé (résumé de Studio).
    pub changes: String,
}

#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Decision {
    pub date: String,
    pub text: String,
}

/// Travail d'un agent : sa tâche, son code et ce que Studio en a dit.
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Work {
    pub agent: String,
    pub task: String,
    /// Résumé renvoyé par Studio, ou l'erreur.
    pub summary: String,
    pub code: String,
    pub applied: bool,
    pub date: String,
    /// Sauvegarde de la place prise juste avant ce travail (vide : pas annulable).
    pub backup: String,
    /// Défait par « Annuler » (ce travail ou un plus ancien).
    pub undone: bool,
}

#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(default)]
pub struct ChatMsg {
    /// « user », « chef » ou « agent ».
    pub role: String,
    /// Nom de l'agent pour role = « agent ».
    pub agent: String,
    pub text: String,
    pub date: String,
}

/// Limites pour que le fichier de données reste léger (il est resérialisé à chaque image).
const MAX_CHAT: usize = 200;
const MAX_WORK: usize = 60;

/// Date et heure UTC « 2026-12-16 21:30 », sans dépendance (algorithme civil de H. Hinnant).
pub fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    fmt_date(secs)
}

fn fmt_date(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let (h, m) = (secs % 86400 / 3600, secs % 3600 / 60);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y}-{mo:02}-{d:02} {h:02}:{m:02} UTC")
}

impl Project {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_string(), ..Default::default() }
    }

    pub fn add_chat(&mut self, role: &str, agent: &str, text: &str) {
        self.chat.push(ChatMsg { role: role.into(), agent: agent.into(), text: text.into(), date: now() });
        let extra = self.chat.len().saturating_sub(MAX_CHAT);
        self.chat.drain(..extra);
    }

    pub fn add_work(&mut self, w: Work) {
        self.work.push(w);
        let extra = self.work.len().saturating_sub(MAX_WORK);
        self.work.drain(..extra);
    }

    /// La place a été remise comme avant la sauvegarde `id` : ce travail et les suivants sont défaits.
    pub fn mark_undone(&mut self, id: &str) {
        for w in self.work.iter_mut().filter(|w| !w.backup.is_empty() && w.backup.as_str() >= id) {
            w.undone = true;
        }
    }

    pub fn add_version(&mut self, id: &str, label: &str, changes: &str) {
        if id.is_empty() {
            return;
        }
        self.versions.push(Version { id: id.into(), date: now(), label: label.into(), changes: changes.into() });
        let extra = self.versions.len().saturating_sub(MAX_WORK);
        self.versions.drain(..extra);
    }

    /// Frise des versions, la plus récente d'abord : travaux d'agents et versions enregistrées à part.
    /// `available` est faux pour celles que la place ne garde plus (seules les sauvegarde::MAX dernières restent).
    pub fn timeline(&self) -> Vec<(Version, bool)> {
        let mut all: Vec<Version> = self
            .work
            .iter()
            .filter(|w| !w.backup.is_empty())
            .map(|w| Version {
                id: w.backup.clone(),
                date: w.date.clone(),
                label: format!("Avant l'agent {} : {}", w.agent, w.task),
                changes: if w.undone { format!("(défait) {}", w.summary) } else { w.summary.clone() },
            })
            .chain(self.versions.iter().cloned())
            .collect();
        all.sort_by(|a, b| b.id.cmp(&a.id));
        all.dedup_by(|a, b| a.id == b.id);
        all.into_iter().enumerate().map(|(i, v)| (v, i < crate::sauvegarde::MAX)).collect()
    }

    pub fn add_decision(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() && !self.decisions.iter().any(|d| d.text == text) {
            self.decisions.push(Decision { date: now(), text: text.into() });
        }
    }

    /// Vrai si le plan existe et n'a pas été modifié depuis sa validation : la construction peut commencer.
    pub fn plan_ok(&self) -> bool {
        !self.plan.trim().is_empty() && self.plan == self.plan_validated
    }

    /// Ce que le chef doit savoir du jeu (l'arbre de la place est ajouté à part, il peut être plus récent).
    pub fn context(&self) -> String {
        let mut s = format!("Jeu : {}\nPlan du jeu{} :\n{}\n", self.name, if self.plan_ok() { " (validé par le créateur)" } else { "" }, if self.plan.trim().is_empty() { "(pas encore de plan)" } else { self.plan.trim() });
        s += &crate::references::context(&self.references);
        if !self.decisions.is_empty() {
            s += "Décisions prises :\n";
            for d in &self.decisions {
                s += &format!("- {}\n", d.text);
            }
        }
        let recent = &self.chat[self.chat.len().saturating_sub(10)..];
        if !recent.is_empty() {
            s += "Conversation récente :\n";
            for m in recent {
                let who = if m.role == "agent" { m.agent.as_str() } else if m.role == "user" { "Créateur" } else { "Chef" };
                // Les longues réponses sont coupées : le chef n'a besoin que du fil.
                s += &format!("{who} : {}\n", m.text.chars().take(400).collect::<String>());
            }
        }
        s
    }

    /// Avancement de 0 à 1.
    pub fn progress(&self) -> f32 {
        self.steps.iter().filter(|s| **s).count() as f32 / STEPS.len() as f32
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Saved {
    #[serde(default)]
    pub ai: AiConfig,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub current: usize,
    /// Bibliothèque perso : morceaux gardés d'un jeu à l'autre (voir bibliotheque.rs).
    #[serde(default)]
    pub library: Vec<crate::bibliotheque::Piece>,
    /// Pour importer ses jeux publiés.
    #[serde(default)]
    pub roblox_user_id: String,
    /// Clé API Open Cloud (permission universe.analytics:read).
    #[serde(default)]
    pub analytics_key: String,
    /// Jeton GitHub (lecture du dépôt privé) pour les mises à jour de l'appli (maj.rs).
    #[serde(default)]
    pub github_token: String,
}

fn path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|p| std::path::PathBuf::from(p).join("RobloxIA").join("donnees.json"))
}

impl Saved {
    pub fn load() -> Self {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok());
        let mut s: Saved = match text.as_deref().map(serde_json::from_str) {
            Some(Ok(s)) => s,
            Some(Err(_)) => {
                // Fichier abîmé : on le garde de côté au lieu de l'écraser (clés et projets dedans).
                if let Some(p) = path() {
                    let _ = std::fs::copy(&p, p.with_extension("json.abime"));
                }
                Saved::default()
            }
            None => Saved::default(),
        };
        if s.projects.is_empty() {
            s.projects.push(Project::new("Mon premier jeu"));
        }
        s
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn save_json(json: &str) {
        if let Some(p) = path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            // Écrit à côté puis remplace : une coupure en plein milieu ne laisse pas un fichier à moitié écrit.
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_roundtrip() {
        let mut p = Project::new("Test");
        p.steps[0] = true;
        p.steps[2] = true;
        assert!((p.progress() - 0.4).abs() < 1e-6);
        let s = Saved { projects: vec![p], ..Default::default() };
        let back: Saved = serde_json::from_str(&s.to_json()).unwrap();
        assert_eq!(back.projects[0].steps, [true, false, true, false, false]);
        // Un ancien fichier sans tous les champs se relit quand même.
        let old: Saved = serde_json::from_str("{}").unwrap();
        assert!(old.projects.is_empty());
        // Un projet sans certains champs (ancienne version) se relit aussi.
        let p: Project = serde_json::from_str(r#"{"name": "Vieux"}"#).unwrap();
        assert_eq!(p.name, "Vieux");
        assert!(p.chat.is_empty() && p.decisions.is_empty());
    }

    #[test]
    fn memory_roundtrip_and_context() {
        let mut p = Project::new("Obby");
        p.plan = "Un obby de 10 niveaux".into();
        p.place_tree = "Workspace (Workspace)".into();
        p.add_decision("Thème : île tropicale");
        p.add_decision("Thème : île tropicale"); // pas de doublon
        p.add_decision("  ");
        p.add_work(Work { agent: "Map".into(), task: "une île".into(), summary: "île créée".into(), code: "return 1".into(), applied: true, date: now(), ..Default::default() });
        p.add_chat("user", "", "Ajoute un chrono");
        p.add_chat("agent", "Scripts", "chrono ajouté");
        let s = Saved { projects: vec![p.clone()], ..Default::default() };
        let back: Saved = serde_json::from_str(&s.to_json()).unwrap();
        let b = &back.projects[0];
        assert_eq!((b.plan.as_str(), b.place_tree.as_str()), ("Un obby de 10 niveaux", "Workspace (Workspace)"));
        assert_eq!(b.decisions.len(), 1);
        assert!(!b.plan_ok());
        let mut v = b.clone();
        v.plan_validated = v.plan.clone();
        assert!(v.plan_ok() && v.context().contains("(validé par le créateur)"));
        v.plan += " de plus";
        assert!(!v.plan_ok(), "modifier le plan annule la validation");
        assert_eq!(b.work, p.work);
        assert_eq!(b.chat, p.chat);
        let c = b.context();
        assert!(c.contains("Un obby de 10 niveaux") && c.contains("- Thème : île tropicale") && c.contains("Scripts : chrono ajouté"), "{c}");
        for _ in 0..MAX_CHAT + 5 {
            p.add_chat("user", "", "x");
        }
        assert_eq!(p.chat.len(), MAX_CHAT);
    }

    #[test]
    fn timeline_merges_work_and_versions() {
        let mut p = Project::new("T");
        p.add_work(Work { agent: "Map".into(), task: "île".into(), backup: "1000000000001".into(), ..Default::default() });
        p.add_work(Work { agent: "UI".into(), ..Default::default() });
        p.add_version("1000000000002", "Agent Sécurité", "2 scripts corrigés");
        p.add_version("", "rien", "");
        let t = p.timeline();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].0.label, "Agent Sécurité");
        assert!(t[1].0.label.contains("Map") && t[1].1);
    }

    #[test]
    fn undo_marks_later_work() {
        let mut p = Project::new("Obby");
        for (agent, backup) in [("Map", "1000000000001"), ("UI", ""), ("Scripts", "1000000000003"), ("Map", "1000000000004")] {
            p.add_work(Work { agent: agent.into(), backup: backup.into(), ..Default::default() });
        }
        p.mark_undone("1000000000003");
        let undone: Vec<bool> = p.work.iter().map(|w| w.undone).collect();
        assert_eq!(undone, [false, false, true, true]);
    }

    #[test]
    fn dates() {
        assert_eq!(fmt_date(0), "1970-01-01 00:00 UTC");
        assert_eq!(fmt_date(1_797_456_600), "2026-12-16 21:30 UTC");
        assert_eq!(fmt_date(951_782_400), "2000-02-29 00:00 UTC");
    }
}
