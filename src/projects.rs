//! Les jeux suivis (avancement + ID Roblox) et les réglages, sauvegardés dans
//! %APPDATA%\RobloxIA\donnees.json.

use crate::ai::AiConfig;
use crate::roblox::GameStats;
use serde::{Deserialize, Serialize};

pub const STEPS: [&str; 5] = ["Map", "Interface", "Scripts", "Tests", "Publication"];

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Project {
    pub name: String,
    /// ID de place (dans l'URL du jeu) ou d'univers ; vide tant que le jeu n'est pas publié.
    pub roblox_id: String,
    pub steps: [bool; 5],
    pub notes: String,
    #[serde(skip)]
    pub stats: Option<Result<GameStats, String>>,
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
}

fn path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|p| std::path::PathBuf::from(p).join("RobloxIA").join("donnees.json"))
}

impl Saved {
    pub fn load() -> Self {
        let mut s: Saved = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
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
            let _ = std::fs::write(p, json);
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
    }
}
