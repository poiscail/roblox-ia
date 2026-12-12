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
}

impl Project {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_string(), ..Default::default() }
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
    /// Pour importer ses jeux publiés.
    #[serde(default)]
    pub roblox_user_id: String,
    /// Clé API Open Cloud (permission universe.analytics:read).
    #[serde(default)]
    pub analytics_key: String,
    /// Jeton secret partagé avec le plugin Studio (voir bridge.rs).
    #[serde(default)]
    pub bridge_token: String,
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
        if s.bridge_token.is_empty() {
            s.bridge_token = crate::bridge::new_token();
        }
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
    }
}
