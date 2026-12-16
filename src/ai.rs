//! Appels aux modèles IA gratuits (Gemini puis Groq), via leur API compatible OpenAI.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

// Modèles gratuits sans date de fin (déc. 2026) ; à changer ici quand ils sont retirés.
const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
pub const GEMINI_MODEL: &str = "gemini-4-hydrogen";
const GROQ_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
pub const GROQ_MODEL: &str = "openai/gpt-oss-120b";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub gemini_key: String,
    pub groq_key: String,
    // Vide = modèle par défaut ; permet de changer de modèle sans recompiler quand un modèle est retiré.
    pub gemini_model: String,
    pub groq_model: String,
    /// Id utilisateur Roblox, pour la page Stats.
    pub roblox_user_id: String,
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("RobloxIA").join("config.json")
}

impl AiConfig {
    pub fn load() -> Self {
        std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Impossible de créer {} : {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("Impossible d'écrire {} : {e}", path.display()))
    }
}

/// Essaie chaque fournisseur configuré dans l'ordre ; le suivant prend le relais si le précédent échoue.
pub fn chat(cfg: &AiConfig, system: &str, user: &str) -> Result<String, String> {
    let pick = |m: &str, d: &'static str| if m.trim().is_empty() { d.to_string() } else { m.trim().to_string() };
    let providers = [
        ("Gemini", GEMINI_URL, pick(&cfg.gemini_model, GEMINI_MODEL), &cfg.gemini_key),
        ("Groq", GROQ_URL, pick(&cfg.groq_model, GROQ_MODEL), &cfg.groq_key),
    ];
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(90)).build();
    let mut errors = Vec::new();
    for (name, url, model, key) in providers {
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let body = json!({
            "model": model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        });
        let resp = agent.post(url).set("Authorization", &format!("Bearer {key}")).send_json(body);
        let err = match resp {
            Ok(r) => match r.into_json::<Value>() {
                Ok(v) => match v["choices"][0]["message"]["content"].as_str() {
                    Some(text) => return Ok(text.to_string()),
                    None => format!("réponse inattendue : {v}"),
                },
                Err(e) => format!("réponse illisible : {e}"),
            },
            // Quota (429) ou panne serveur : un autre fournisseur peut répondre.
            Err(ureq::Error::Status(code, r)) => {
                let detail = r.into_string().unwrap_or_default();
                if code == 429 || code >= 500 {
                    format!("indisponible ({code}) {detail}")
                } else {
                    // Clé invalide ou modèle retiré : on le signale clairement, mais on tente quand même le suivant.
                    format!("erreur {code} (clé invalide ?) {detail}")
                }
            }
            Err(e) => format!("réseau : {e}"),
        };
        errors.push(format!("{name} : {}", err.chars().take(300).collect::<String>()));
    }
    if errors.is_empty() {
        return Err("Aucune clé API : renseigne une clé Gemini ou Groq dans les réglages.".into());
    }
    Err(format!("Tous les fournisseurs IA ont échoué.\n{}", errors.join("\n")))
}

/// Les modèles entourent souvent le JSON de texte ou de ```json ... ``` : on cherche le premier objet ou tableau valide.
pub fn extract_json(text: &str) -> Option<Value> {
    for (i, c) in text.char_indices() {
        if c != '{' && c != '[' {
            continue;
        }
        // Le désérialiseur en flux s'arrête à la fin de la première valeur, peu importe ce qui suit.
        let mut it = serde_json::Deserializer::from_str(&text[i..]).into_iter::<Value>();
        if let Some(Ok(v)) = it.next() {
            return Some(v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extrait_json() {
        let r = "Voici :\n```json\n{\"a\": [1, 2], \"b\": \"x}\"}\n```\nBonne chance !";
        assert_eq!(extract_json(r), Some(json!({"a": [1, 2], "b": "x}"})));
        assert_eq!(extract_json("[1, {\"c\": true}] fin"), Some(json!([1, {"c": true}])));
        // Une accolade parasite avant le vrai JSON ne doit pas tout faire échouer.
        assert_eq!(extract_json("{oups} puis {\"ok\": 1}"), Some(json!({"ok": 1})));
        assert_eq!(extract_json("pas de json"), None);
    }

    #[test]
    fn sans_cle() {
        assert!(chat(&AiConfig::default(), "s", "u").unwrap_err().contains("Aucune clé"));
    }
}
